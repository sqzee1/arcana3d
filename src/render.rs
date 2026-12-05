//! Renderizador wgpu: desenha a cena numa textura fora da tela (com MSAA e
//! profundidade próprios) que o egui mostra como imagem.

use crate::texture::Image;
use bytemuck::{Pod, Zeroable};
use eframe::egui;
use eframe::egui_wgpu::RenderState;
use eframe::wgpu;
use eframe::wgpu::util::DeviceExt;
use glam::Mat4;

const SAMPLES: u32 = 4;
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct MeshVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub tint: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct OverlayVertex {
    pub pos: [f32; 3],
    /// Deslocamento em pixels de tela (para pontos e linhas grossas).
    pub off: [f32; 2],
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    vp: [[f32; 4]; 4],
    light: [f32; 4],
    params: [f32; 4],
}

#[derive(Default)]
pub struct Scene {
    pub vp: Mat4,
    pub mesh: Vec<MeshVertex>,
    pub lines: Vec<OverlayVertex>,
    pub tris: Vec<OverlayVertex>,
    pub lighting: bool,
    pub cull: bool,
    pub bg: [f64; 3],
}

const SHADER: &str = r#"
struct U {
    vp: mat4x4<f32>,
    light: vec4<f32>,
    params: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct MOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) @interpolate(perspective, centroid) uv: vec2<f32>,
    @location(2) tint: vec4<f32>,
};

@vertex
fn vs_mesh(@location(0) pos: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) uv: vec2<f32>, @location(3) tint: vec4<f32>) -> MOut {
    var o: MOut;
    o.clip = u.vp * vec4<f32>(pos, 1.0);
    o.normal = normal;
    o.uv = uv;
    o.tint = tint;
    return o;
}

@fragment
fn fs_mesh(i: MOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let t = textureSampleLevel(tex, samp, i.uv, 0.0);
    if (t.a < 0.5) { discard; }
    if (u.params.z > 0.5 && !front) { discard; }
    var n = normalize(i.normal);
    if (!front) { n = -n; }
    var c = t.rgb;
    if (u.light.w > 0.5) {
        let d = dot(n, normalize(u.light.xyz));
        c = c * (0.74 + 0.26 * d);
    }
    if (!front) { c = c * vec3<f32>(0.5, 0.55, 0.72); }
    c = mix(c, i.tint.rgb, i.tint.a);
    return vec4<f32>(c, 1.0);
}

struct OOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_overlay(@location(0) pos: vec3<f32>, @location(1) off: vec2<f32>, @location(2) color: vec4<f32>) -> OOut {
    var o: OOut;
    var c = u.vp * vec4<f32>(pos, 1.0);
    c.x = c.x + off.x * 2.0 / u.params.x * c.w;
    c.y = c.y - off.y * 2.0 / u.params.y * c.w;
    o.clip = c;
    o.color = color;
    return o;
}

@fragment
fn fs_overlay(i: OOut) -> @location(0) vec4<f32> {
    return i.color;
}
"#;

struct Target {
    size: (u32, u32),
    resolve_view: wgpu::TextureView,
    msaa_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
}

pub struct Renderer {
    mesh_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    tri_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniform_buf: wgpu::Buffer,
    sampler: wgpu::Sampler,
    atlas: wgpu::Texture,
    atlas_size: (u32, u32),
    bind_group: wgpu::BindGroup,
    target: Option<Target>,
    pub viewport_tex: Option<egui::TextureId>,
    pub atlas_tex: egui::TextureId,
}

fn make_atlas(device: &wgpu::Device, w: u32, h: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("atlas"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: COLOR_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn make_bind_group(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, buf: &wgpu::Buffer, view: &wgpu::TextureView, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("cena"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}

impl Renderer {
    pub fn new(rs: &RenderState) -> Renderer {
        let device = &rs.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("jacare"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cena"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("cena"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let mesh_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x4];
        let overlay_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4];
        let multisample = wgpu::MultisampleState { count: SAMPLES, mask: !0, alpha_to_coverage_enabled: false };
        let mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("malha"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_mesh"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<MeshVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &mesh_attrs,
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_mesh"),
                targets: &[Some(wgpu::ColorTargetState { format: COLOR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            }),
            multisample,
            multiview: None,
            cache: None,
        });
        let overlay = |topology: wgpu::PrimitiveTopology, label: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_overlay"),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<OverlayVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &overlay_attrs,
                    }],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_overlay"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR_FORMAT,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState { topology, cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: false,
                    depth_compare: wgpu::CompareFunction::LessEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample,
                multiview: None,
                cache: None,
            })
        };
        let line_pipeline = overlay(wgpu::PrimitiveTopology::LineList, "linhas");
        let tri_pipeline = overlay(wgpu::PrimitiveTopology::TriangleList, "pontos");
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nearest"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let atlas = make_atlas(device, 1, 1);
        let view = atlas.create_view(&Default::default());
        let bind_group = make_bind_group(device, &layout, &uniform_buf, &view, &sampler);
        let atlas_tex = rs.renderer.write().register_native_texture(device, &view, wgpu::FilterMode::Nearest);
        Renderer {
            mesh_pipeline,
            line_pipeline,
            tri_pipeline,
            layout,
            uniform_buf,
            sampler,
            atlas,
            atlas_size: (1, 1),
            bind_group,
            target: None,
            viewport_tex: None,
            atlas_tex,
        }
    }

    pub fn upload_atlas(&mut self, rs: &RenderState, img: &Image) {
        if self.atlas_size != (img.w, img.h) {
            self.atlas = make_atlas(&rs.device, img.w, img.h);
            self.atlas_size = (img.w, img.h);
            let view = self.atlas.create_view(&Default::default());
            self.bind_group = make_bind_group(&rs.device, &self.layout, &self.uniform_buf, &view, &self.sampler);
            rs.renderer.write().update_egui_texture_from_wgpu_texture(&rs.device, &view, wgpu::FilterMode::Nearest, self.atlas_tex);
        }
        rs.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.atlas, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &img.px,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * img.w), rows_per_image: Some(img.h) },
            wgpu::Extent3d { width: img.w, height: img.h, depth_or_array_layers: 1 },
        );
    }

    fn ensure_target(&mut self, rs: &RenderState, size: (u32, u32)) {
        if self.target.as_ref().map_or(false, |t| t.size == size) {
            return;
        }
        let device = &rs.device;
        let extent = wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 };
        let tex = |label, format, samples, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let resolve = tex("vista", COLOR_FORMAT, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
        let msaa = tex("vista msaa", COLOR_FORMAT, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let depth = tex("profundidade", DEPTH_FORMAT, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let resolve_view = resolve.create_view(&Default::default());
        let mut r = rs.renderer.write();
        match self.viewport_tex {
            Some(id) => r.update_egui_texture_from_wgpu_texture(device, &resolve_view, wgpu::FilterMode::Linear, id),
            None => self.viewport_tex = Some(r.register_native_texture(device, &resolve_view, wgpu::FilterMode::Linear)),
        }
        self.target =
            Some(Target { size, resolve_view, msaa_view: msaa.create_view(&Default::default()), depth_view: depth.create_view(&Default::default()) });
    }

    pub fn render(&mut self, rs: &RenderState, size: (u32, u32), scene: &Scene) {
        let size = (size.0.clamp(1, 8192), size.1.clamp(1, 8192));
        self.ensure_target(rs, size);
        let device = &rs.device;
        let uniforms = Uniforms {
            vp: scene.vp.to_cols_array_2d(),
            light: [0.35, 0.85, 0.5, if scene.lighting { 1.0 } else { 0.0 }],
            params: [size.0 as f32, size.1 as f32, if scene.cull { 1.0 } else { 0.0 }, 0.0],
        };
        rs.queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uniforms));
        let buffer = |data: &[u8]| {
            (!data.is_empty()).then(|| device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: data, usage: wgpu::BufferUsages::VERTEX }))
        };
        let mesh_buf = buffer(bytemuck::cast_slice(&scene.mesh));
        let line_buf = buffer(bytemuck::cast_slice(&scene.lines));
        let tri_buf = buffer(bytemuck::cast_slice(&scene.tris));
        let target = self.target.as_ref().unwrap();
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("cena") });
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cena"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.msaa_view,
                    resolve_target: Some(&target.resolve_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: scene.bg[0], g: scene.bg[1], b: scene.bg[2], a: 1.0 }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            if let Some(b) = &mesh_buf {
                pass.set_pipeline(&self.mesh_pipeline);
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..scene.mesh.len() as u32, 0..1);
            }
            if let Some(b) = &line_buf {
                pass.set_pipeline(&self.line_pipeline);
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..scene.lines.len() as u32, 0..1);
            }
            if let Some(b) = &tri_buf {
                pass.set_pipeline(&self.tri_pipeline);
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..scene.tris.len() as u32, 0..1);
            }
        }
        rs.queue.submit(Some(enc.finish()));
    }
}
