//! Save/open projects and export to OBJ and binary glTF (.glb).

use crate::doc::{default_palette, Document, Object};
use crate::mesh::{Face, Mesh};
use crate::texture::{Image, Rgba};
use base64::Engine;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;

#[derive(Serialize, Deserialize)]
struct ProjectFile {
    format: String,
    version: u32,
    ppu: u32,
    #[serde(default)]
    palette: Vec<Rgba>,
    #[serde(default)]
    color_counter: usize,
    #[serde(default)]
    allocs: Vec<(i32, i32, i32, i32)>,
    objects: Vec<Object>,
    texture_png: String,
}

pub fn save_project(doc: &Document, path: &Path) -> Result<(), String> {
    let png = doc.tex.to_png()?;
    let file = ProjectFile {
        format: "arcana3d".into(),
        version: 1,
        ppu: doc.ppu,
        palette: doc.palette.clone(),
        color_counter: doc.color_counter,
        allocs: doc.allocs.clone(),
        objects: doc.objects.clone(),
        texture_png: base64::engine::general_purpose::STANDARD.encode(png),
    };
    let json = serde_json::to_string(&file).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

pub fn load_project(path: &Path) -> Result<Document, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let file: ProjectFile = serde_json::from_str(&text).map_err(|e| trf!("invalid file: {e}", "arquivo inválido: {e}"))?;
    let png = base64::engine::general_purpose::STANDARD.decode(file.texture_png).map_err(|e| e.to_string())?;
    let tex = Image::from_png(&png)?;
    for o in &file.objects {
        for f in &o.mesh.faces {
            if f.v.len() < 3 || f.uv.len() != f.v.len() || f.v.iter().any(|i| *i as usize >= o.mesh.verts.len()) {
                return Err(tr!("corrupted file: invalid face", "arquivo corrompido: face inválida").into());
            }
        }
    }
    Ok(Document {
        objects: file.objects,
        tex: Arc::new(tex),
        ppu: file.ppu.clamp(1, 256),
        palette: if file.palette.is_empty() { default_palette() } else { file.palette },
        color_counter: file.color_counter,
        allocs: file.allocs,
    })
}

/// Exports OBJ + MTL + PNG side by side.
pub fn export_obj(doc: &Document, path: &Path) -> Result<(), String> {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(tr!("model", "modelo")).to_string();
    let tex_name = format!("{stem}.png");
    let mtl_name = format!("{stem}.mtl");
    let (tw, th) = (doc.tex.w as f32, doc.tex.h as f32);
    let mut s = String::new();
    s.push_str(&format!("# Arcana 3D\nmtllib {mtl_name}\n"));
    let (mut vo, mut to, mut no) = (1usize, 1usize, 1usize);
    for o in doc.objects.iter().filter(|o| o.visible) {
        s.push_str(&format!("o {}\nusemtl material\n", o.name.replace(' ', "_")));
        for v in &o.mesh.verts {
            s.push_str(&format!("v {} {} {}\n", v.x, v.y, v.z));
        }
        let mut tcount = 0;
        for (fi, f) in o.mesh.faces.iter().enumerate() {
            for uv in &f.uv {
                s.push_str(&format!("vt {} {}\n", uv.x / tw, 1.0 - uv.y / th));
            }
            let n = o.mesh.face_normal(fi);
            s.push_str(&format!("vn {} {} {}\n", n.x, n.y, n.z));
        }
        for (fi, f) in o.mesh.faces.iter().enumerate() {
            s.push('f');
            for (k, vi) in f.v.iter().enumerate() {
                s.push_str(&format!(" {}/{}/{}", vo + *vi as usize, to + tcount + k, no + fi));
            }
            s.push('\n');
            tcount += f.v.len();
        }
        vo += o.mesh.verts.len();
        to += tcount;
        no += o.mesh.faces.len();
    }
    std::fs::write(path, s).map_err(|e| e.to_string())?;
    let mtl = format!("newmtl material\nKa 1 1 1\nKd 1 1 1\nKs 0 0 0\nd 1\nillum 1\nmap_Kd {tex_name}\nmap_d {tex_name}\n");
    std::fs::write(path.with_file_name(mtl_name), mtl).map_err(|e| e.to_string())?;
    std::fs::write(path.with_file_name(tex_name), doc.tex.to_png()?).map_err(|e| e.to_string())
}

/// Imports geometry from an OBJ. UVs are converted to pixels of the current atlas.
pub fn import_obj(path: &Path, tex_w: u32, tex_h: u32) -> Result<Vec<(String, Mesh)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut verts: Vec<Vec3> = Vec::new();
    let mut uvs: Vec<Vec2> = Vec::new();
    let mut groups: Vec<(String, Vec<(Vec<usize>, Vec<Option<usize>>)>)> = Vec::new();
    let num = |t: Option<&str>| t.and_then(|x| x.parse::<f32>().ok()).unwrap_or(0.0);
    for line in text.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("v") => verts.push(Vec3::new(num(it.next()), num(it.next()), num(it.next()))),
            Some("vt") => uvs.push(Vec2::new(num(it.next()), num(it.next()))),
            Some("o") | Some("g") => groups.push((it.next().unwrap_or(tr!("object", "objeto")).to_string(), Vec::new())),
            Some("f") => {
                let mut vi = Vec::new();
                let mut ti = Vec::new();
                for tok in it {
                    let mut parts = tok.split('/');
                    let resolve = |s: Option<&str>, len: usize| -> Option<usize> {
                        let i: i64 = s?.parse().ok()?;
                        let idx = if i < 0 { len as i64 + i } else { i - 1 };
                        (idx >= 0 && (idx as usize) < len).then_some(idx as usize)
                    };
                    let Some(v) = resolve(parts.next(), verts.len()) else { continue };
                    vi.push(v);
                    ti.push(resolve(parts.next(), uvs.len()));
                }
                if vi.len() >= 3 {
                    if groups.is_empty() {
                        groups.push((tr!("object", "objeto").into(), Vec::new()));
                    }
                    groups.last_mut().unwrap().1.push((vi, ti));
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for (name, faces) in groups {
        if faces.is_empty() {
            continue;
        }
        let mut m = Mesh::default();
        let mut map = std::collections::HashMap::new();
        for (vi, ti) in faces {
            let mut f = Face::new(Vec::new());
            for (v, t) in vi.iter().zip(&ti) {
                let idx = *map.entry(*v).or_insert_with(|| {
                    m.verts.push(verts[*v]);
                    m.verts.len() as u32 - 1
                });
                f.v.push(idx);
                f.uv.push(match t {
                    Some(t) => Vec2::new(uvs[*t].x * tex_w as f32, (1.0 - uvs[*t].y) * tex_h as f32),
                    None => Vec2::ZERO,
                });
            }
            m.faces.push(f);
        }
        m.cleanup_faces();
        out.push((name.replace('_', " "), m));
    }
    if out.is_empty() {
        return Err(tr!("no faces found in the OBJ", "nenhuma face encontrada no OBJ").into());
    }
    Ok(out)
}

/// Exports a .glb with the texture embedded, "nearest" filtering and alpha cutout.
pub fn export_glb(doc: &Document, path: &Path) -> Result<(), String> {
    use serde_json::json;
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut meshes = Vec::new();
    let mut nodes = Vec::new();
    let (tw, th) = (doc.tex.w as f32, doc.tex.h as f32);
    let mut push_view = |bin: &mut Vec<u8>, data: &[u8], target: Option<u32>| -> usize {
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let mut v = json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": data.len()});
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        bin.extend_from_slice(data);
        views.push(v);
        views.len() - 1
    };
    for o in doc.objects.iter().filter(|o| o.visible && !o.mesh.faces.is_empty()) {
        let (mut pos, mut nor, mut uv, mut idx): (Vec<f32>, Vec<f32>, Vec<f32>, Vec<u32>) = (vec![], vec![], vec![], vec![]);
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for (fi, f) in o.mesh.faces.iter().enumerate() {
            let n = o.mesh.face_normal(fi);
            let base = (pos.len() / 3) as u32;
            for (k, vi) in f.v.iter().enumerate() {
                let p = o.mesh.verts[*vi as usize];
                lo = lo.min(p);
                hi = hi.max(p);
                pos.extend([p.x, p.y, p.z]);
                nor.extend([n.x, n.y, n.z]);
                uv.extend([f.uv[k].x / tw, f.uv[k].y / th]);
            }
            for k in 1..f.v.len() as u32 - 1 {
                idx.extend([base, base + k, base + k + 1]);
            }
        }
        let count = pos.len() / 3;
        let vp = push_view(&mut bin, bytemuck::cast_slice(&pos), Some(34962));
        let vn = push_view(&mut bin, bytemuck::cast_slice(&nor), Some(34962));
        let vt = push_view(&mut bin, bytemuck::cast_slice(&uv), Some(34962));
        let vi = push_view(&mut bin, bytemuck::cast_slice(&idx), Some(34963));
        let a = accessors.len();
        accessors.push(json!({"bufferView": vp, "componentType": 5126, "count": count, "type": "VEC3", "min": [lo.x, lo.y, lo.z], "max": [hi.x, hi.y, hi.z]}));
        accessors.push(json!({"bufferView": vn, "componentType": 5126, "count": count, "type": "VEC3"}));
        accessors.push(json!({"bufferView": vt, "componentType": 5126, "count": count, "type": "VEC2"}));
        accessors.push(json!({"bufferView": vi, "componentType": 5125, "count": idx.len(), "type": "SCALAR"}));
        meshes.push(json!({"name": o.name, "primitives": [{"attributes": {"POSITION": a, "NORMAL": a + 1, "TEXCOORD_0": a + 2}, "indices": a + 3, "material": 0}]}));
        nodes.push(json!({"name": o.name, "mesh": meshes.len() - 1}));
    }
    if nodes.is_empty() {
        return Err(tr!("there are no visible objects to export", "não há objetos visíveis para exportar").into());
    }
    let png = doc.tex.to_png()?;
    let img_view = push_view(&mut bin, &png, None);
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let gltf = json!({
        "asset": {"version": "2.0", "generator": "Arcana 3D"},
        "scene": 0,
        "scenes": [{"nodes": (0..nodes.len()).collect::<Vec<_>>()}],
        "nodes": nodes,
        "meshes": meshes,
        "materials": [{
            "name": "material",
            "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicFactor": 0.0, "roughnessFactor": 1.0},
            "alphaMode": "MASK", "alphaCutoff": 0.5, "doubleSided": true
        }],
        "textures": [{"sampler": 0, "source": 0}],
        "samplers": [{"magFilter": 9728, "minFilter": 9728, "wrapS": 33071, "wrapT": 33071}],
        "images": [{"bufferView": img_view, "mimeType": "image/png"}],
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{"byteLength": bin.len()}]
    });
    let mut js = serde_json::to_vec(&gltf).map_err(|e| e.to_string())?;
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let total = 12 + 8 + js.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    std::fs::write(path, out).map_err(|e| e.to_string())
}
