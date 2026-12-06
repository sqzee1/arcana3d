//! Execução das ferramentas MCP dentro do app (sempre na thread da interface).

use crate::app::App;
use crate::csg::BoolOp;
use crate::doc::{shade, uv_rect, Document, SelMode};
use crate::mcp::{Job, ToolOut};
use crate::mesh::{Face, Mesh};
use crate::primitives::{self, Prim};
use crate::texture::Rgba;
use eframe::egui;
use glam::{EulerRot, Quat, Vec3};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

type R<T> = Result<T, String>;

/// Captura de tela pedida por uma IA, esperando o quadro ser desenhado.
pub struct PendingShot {
    pub job: Job,
    pub wait: u32,
    pub restore_wire: Option<bool>,
    /// Seleção escondida durante a captura (contorno e gizmo não aparecem na foto).
    pub restore_sel: (crate::doc::Selection, Option<usize>),
}

const SIDES: [(&str, Vec3); 6] = [
    ("top", Vec3::Y),
    ("bottom", Vec3::NEG_Y),
    ("right", Vec3::X),
    ("left", Vec3::NEG_X),
    ("front", Vec3::Z),
    ("back", Vec3::NEG_Z),
];

fn side_name(n: Vec3) -> &'static str {
    SIDES.iter().max_by(|a, b| a.1.dot(n).partial_cmp(&b.1.dot(n)).unwrap()).map(|s| s.0).unwrap_or("top")
}

fn parse_color(v: &Value) -> R<Rgba> {
    let s = v.as_str().ok_or("cor precisa ser texto, ex.: \"#c0392b\"")?.trim().trim_start_matches('#');
    let s = if s.len() == 3 { s.chars().flat_map(|c| [c, c]).collect::<String>() } else { s.to_string() };
    if s.len() != 6 && s.len() != 8 {
        return Err(format!("cor inválida: {v}"));
    }
    let h = u32::from_str_radix(&s[..6], 16).map_err(|_| format!("cor inválida: {v}"))?;
    let a = if s.len() == 8 { u8::from_str_radix(&s[6..], 16).map_err(|_| format!("cor inválida: {v}"))? } else { 255 };
    Ok([(h >> 16) as u8, (h >> 8) as u8, h as u8, a])
}

fn vec3(args: &Value, key: &str) -> R<Option<Vec3>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(a)) if a.len() == 3 => {
            let f = |i: usize| a[i].as_f64().map(|x| x as f32).ok_or(format!("{key} precisa de 3 números"));
            Ok(Some(Vec3::new(f(0)?, f(1)?, f(2)?)))
        }
        Some(Value::Number(n)) => Ok(Some(Vec3::splat(n.as_f64().unwrap_or(1.0) as f32))),
        _ => Err(format!("{key} precisa de 3 números [x, y, z]")),
    }
}

fn num(args: &Value, key: &str, default: f32) -> f32 {
    args.get(key).and_then(|v| v.as_f64()).map_or(default, |v| v as f32)
}

fn bounds(m: &Mesh) -> (Vec3, Vec3) {
    m.bounds().unwrap_or((Vec3::ZERO, Vec3::ZERO))
}

fn fmt3(v: Vec3) -> String {
    format!("[{:.3}, {:.3}, {:.3}]", v.x, v.y, v.z)
}

impl App {
    fn obj(&self, v: Option<&Value>) -> R<usize> {
        let v = v.ok_or("faltou o objeto (nome ou índice)")?;
        if let Some(i) = v.as_u64() {
            return if (i as usize) < self.doc.objects.len() { Ok(i as usize) } else { Err(format!("não existe objeto de índice {i}")) };
        }
        let name = v.as_str().ok_or("objeto precisa ser nome ou índice")?;
        self.doc
            .objects
            .iter()
            .position(|o| o.name == name)
            .or_else(|| self.doc.objects.iter().position(|o| o.name.eq_ignore_ascii_case(name)))
            .ok_or_else(|| format!("não achei o objeto \"{name}\" — use get_scene para ver os nomes"))
    }

    fn face_sel(&self, oi: usize, v: Option<&Value>) -> R<Vec<usize>> {
        let mesh = &self.doc.objects[oi].mesh;
        let n = mesh.faces.len();
        let mut out = BTreeSet::new();
        let mut add = |v: &Value| -> R<()> {
            if let Some(i) = v.as_u64() {
                if (i as usize) >= n {
                    return Err(format!("o objeto tem só {n} faces (índice {i})"));
                }
                out.insert(i as usize);
                return Ok(());
            }
            let s = v.as_str().ok_or("faces: use lados, índices ou \"all\"")?.to_ascii_lowercase();
            if s == "all" {
                out.extend(0..n);
                return Ok(());
            }
            let dir = SIDES.iter().find(|x| x.0 == s).map(|x| x.1).ok_or_else(|| format!("lado desconhecido \"{s}\" (use top, bottom, left, right, front, back, all)"))?;
            out.extend((0..n).filter(|f| mesh.face_normal(*f).dot(dir) > 0.7));
            Ok(())
        };
        match v {
            None | Some(Value::Null) => out.extend(0..n),
            Some(Value::Array(list)) => {
                for x in list {
                    add(x)?;
                }
            }
            Some(x) => add(x)?,
        }
        if out.is_empty() {
            return Err("nenhuma face corresponde a essa escolha".into());
        }
        Ok(out.into_iter().collect())
    }

    fn select_faces(&mut self, oi: usize, faces: &[usize]) {
        self.sel.clear();
        self.sel_mode = SelMode::Face;
        self.sel.faces.extend(faces.iter().map(|f| (oi, *f)));
    }

    fn select_objects(&mut self, list: &[usize]) {
        self.sel.clear();
        self.sel_mode = SelMode::Object;
        self.sel.objects.extend(list.iter().copied());
        self.primary = list.first().copied();
    }

    fn paint_face_color(&mut self, oi: usize, faces: &[usize], color: Rgba, shading: bool) {
        for &f in faces {
            let mesh = &self.doc.objects[oi].mesh;
            let n = mesh.face_normal(f);
            let face = mesh.faces[f].clone();
            let c = if shading { shade(color, n) } else { color };
            let r = uv_rect(&face.uv);
            // Faces retangulares enchem o retângulo todo; as outras, só o contorno.
            let tex = self.doc.tex_mut();
            if face.v.len() == 4 {
                tex.fill_rect(r.0, r.1, r.2 - r.0, r.3 - r.1, c);
            } else {
                tex.fill_polygon(&face.uv, c);
            }
        }
        self.tex_dirty = true;
    }

    fn object_summary(&self, oi: usize) -> Value {
        let o = &self.doc.objects[oi];
        let (lo, hi) = bounds(&o.mesh);
        json!({
            "index": oi, "name": o.name, "visible": o.visible,
            "faces": o.mesh.faces.len(), "vertices": o.mesh.verts.len(),
            "min": [lo.x, lo.y, lo.z], "max": [hi.x, hi.y, hi.z]
        })
    }

    /// Aplica uma função aos vértices de um objeto mantendo o tamanho do pixel.
    fn deform_object(&mut self, oi: usize, f: impl Fn(Vec3) -> Vec3) {
        let mut per = BTreeMap::new();
        per.insert(oi, (0..self.doc.objects[oi].mesh.verts.len() as u32).collect::<BTreeSet<u32>>());
        let locks = if self.lock_texel { self.doc.lock_faces(&per) } else { Vec::new() };
        for v in &mut self.doc.objects[oi].mesh.verts {
            *v = f(*v);
        }
        if !locks.is_empty() {
            self.doc.apply_locks(&locks);
            self.doc.finalize_locks(&locks);
        }
        self.tex_dirty = true;
    }

    /// Ponto de entrada: atende os pedidos que chegaram pelo servidor MCP.
    pub fn poll_mcp(&mut self) {
        let Some(server) = &self.mcp else { return };
        let jobs: Vec<Job> = server.jobs.try_iter().collect();
        for job in jobs {
            if job.tool == "screenshot" {
                match self.prepare_screenshot(&job.args) {
                    Ok((restore_wire, restore_sel)) => {
                        if let Some(old) = self.pending_shot.take() {
                            let _ = old.job.reply.send(ToolOut::err("substituído por outra captura"));
                        }
                        self.pending_shot = Some(PendingShot { job, wait: 3, restore_wire, restore_sel });
                    }
                    Err(e) => {
                        let _ = job.reply.send(ToolOut::err(e));
                    }
                }
                continue;
            }
            let out = match self.run_tool(&job.tool, &job.args) {
                Ok(text) => ToolOut::ok(text),
                Err(e) => ToolOut::err(e),
            };
            self.sel.sanitize(&self.doc);
            let _ = job.reply.send(out);
        }
    }

    fn prepare_screenshot(&mut self, args: &Value) -> R<(Option<bool>, (crate::doc::Selection, Option<usize>))> {
        let saved = (self.sel.clone(), self.primary);
        let view = args.get("view").and_then(|v| v.as_str()).unwrap_or("iso");
        let (yaw, pitch) = match view {
            "current" => (self.cam.yaw, self.cam.pitch),
            "front" => (0.0, 0.0),
            "back" => (std::f32::consts::PI, 0.0),
            "right" => (std::f32::consts::FRAC_PI_2, 0.0),
            "left" => (-std::f32::consts::FRAC_PI_2, 0.0),
            "top" => (0.0, 1.5699),
            "bottom" => (0.0, -1.5699),
            _ => (0.65, 0.45),
        };
        self.cam.yaw = args.get("yaw").and_then(|v| v.as_f64()).map_or(yaw, |d| (d as f32).to_radians());
        self.cam.pitch = args.get("pitch").and_then(|v| v.as_f64()).map_or(pitch, |d| (d as f32).to_radians().clamp(-1.5699, 1.5699));
        if args.get("frame").and_then(|v| v.as_bool()).unwrap_or(view != "current") {
            self.sel.clear();
            if let Some(o) = args.get("object") {
                let oi = self.obj(Some(o))?;
                self.select_objects(&[oi]);
            }
            self.frame_view();
            self.sel.clear();
        }
        if let Some(d) = args.get("distance").and_then(|v| v.as_f64()) {
            self.cam.dist = (d as f32).clamp(0.2, 400.0);
        }
        let mut restore = None;
        if let Some(w) = args.get("wireframe").and_then(|v| v.as_bool()) {
            restore = Some(self.show_wire);
            self.show_wire = w;
        }
        self.sel.clear();
        self.primary = None;
        Ok((restore, saved))
    }

    pub fn run_tool(&mut self, tool: &str, a: &Value) -> R<String> {
        match tool {
            "get_scene" => {
                let objs: Vec<Value> = (0..self.doc.objects.len()).map(|i| self.object_summary(i)).collect();
                Ok(json!({
                    "objects": objs,
                    "texture": {"width": self.doc.tex.w, "height": self.doc.tex.h},
                    "pixels_per_unit": self.doc.ppu,
                    "lock_texel": self.lock_texel,
                    "axes": "Y para cima; front = +Z, right = +X"
                })
                .to_string())
            }
            "new_scene" => {
                self.push_undo();
                let ppu = self.doc.ppu;
                let palette = self.doc.palette.clone();
                self.doc = Document { ppu, palette, ..Document::default() };
                self.sel.clear();
                self.primary = None;
                self.tex_dirty = true;
                Ok("Cena vazia criada.".into())
            }
            "add_shape" => {
                let shape = a.get("shape").and_then(|v| v.as_str()).ok_or("faltou shape")?.to_ascii_lowercase();
                let p = match shape.as_str() {
                    "cube" | "box" | "cubo" => Prim::Cube,
                    "plane" | "plano" => Prim::Plane,
                    "wedge" | "ramp" | "rampa" => Prim::Wedge,
                    "pyramid" | "piramide" | "pirâmide" => Prim::Pyramid,
                    "cylinder" | "cilindro" => Prim::Cylinder,
                    "cone" => Prim::Cone,
                    "sphere" | "esfera" => Prim::Sphere,
                    "torus" | "toro" => Prim::Torus,
                    "stairs" | "escada" => Prim::Stairs,
                    _ => return Err(format!("forma desconhecida \"{shape}\"")),
                };
                let size = vec3(a, "size")?.unwrap_or(Vec3::ONE).max(Vec3::splat(0.01));
                let sides = a.get("sides").and_then(|v| v.as_u64()).unwrap_or(8) as u32;
                let mut m = primitives::build(p, size, sides);
                if let Some(r) = vec3(a, "rotation")? {
                    let q = Quat::from_euler(EulerRot::XYZ, r.x.to_radians(), r.y.to_radians(), r.z.to_radians());
                    for v in &mut m.verts {
                        *v = q * *v;
                    }
                }
                let (lo, hi) = bounds(&m);
                let center = (lo + hi) * 0.5;
                let target = vec3(a, "position")?.unwrap_or(Vec3::new(0.0, (hi.y - lo.y) * 0.5, 0.0));
                for v in &mut m.verts {
                    *v += target - center;
                }
                let color = a.get("color").map(parse_color).transpose()?;
                self.push_undo();
                let name = a.get("name").and_then(|v| v.as_str()).unwrap_or(p.label()).to_string();
                let oi = self.doc.add_object(&name, m);
                if let Some(c) = color {
                    let all: Vec<usize> = (0..self.doc.objects[oi].mesh.faces.len()).collect();
                    self.paint_face_color(oi, &all, c, true);
                }
                self.select_objects(&[oi]);
                self.tex_dirty = true;
                Ok(format!("Criado: {}", self.object_summary(oi)))
            }
            "create_mesh" => {
                let verts: Vec<Vec3> = a
                    .get("vertices")
                    .and_then(|v| v.as_array())
                    .ok_or("faltou vertices")?
                    .iter()
                    .map(|p| vec3(&json!({ "p": p }), "p").and_then(|x| x.ok_or_else(|| "vértice inválido".to_string())))
                    .collect::<R<_>>()?;
                let mut mesh = Mesh { verts, faces: Vec::new() };
                for f in a.get("faces").and_then(|v| v.as_array()).ok_or("faltou faces")? {
                    let idx: Vec<u32> = f.as_array().ok_or("cada face é uma lista de índices")?.iter().map(|i| i.as_u64().map(|x| x as u32).ok_or("índice inválido")).collect::<Result<_, _>>()?;
                    if idx.len() < 3 || idx.iter().any(|i| *i as usize >= mesh.verts.len()) {
                        return Err(format!("face inválida: {f}"));
                    }
                    mesh.faces.push(Face::new(idx));
                }
                if mesh.faces.is_empty() {
                    return Err("a malha precisa de pelo menos uma face".into());
                }
                let mut note = String::new();
                if mesh.is_solid() && mesh.volume() < 0.0 {
                    let all: Vec<usize> = (0..mesh.faces.len()).collect();
                    mesh.flip(&all);
                    note = " (as faces estavam viradas para dentro e foram invertidas)".into();
                }
                let color = a.get("color").map(parse_color).transpose()?;
                self.push_undo();
                let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("Malha").to_string();
                let oi = self.doc.add_object(&name, mesh);
                if let Some(c) = color {
                    let all: Vec<usize> = (0..self.doc.objects[oi].mesh.faces.len()).collect();
                    self.paint_face_color(oi, &all, c, true);
                }
                self.select_objects(&[oi]);
                self.tex_dirty = true;
                Ok(format!("Criado{note}: {}", self.object_summary(oi)))
            }
            "transform" => {
                let oi = self.obj(a.get("object"))?;
                let mv = vec3(a, "move")?;
                let rot = vec3(a, "rotate")?;
                let sc = vec3(a, "scale")?;
                let pos = vec3(a, "position")?;
                if mv.is_none() && rot.is_none() && sc.is_none() && pos.is_none() {
                    return Err("diga move, rotate, scale ou position".into());
                }
                self.push_undo();
                let (lo, hi) = bounds(&self.doc.objects[oi].mesh);
                let c = (lo + hi) * 0.5;
                let q = rot.map(|r| Quat::from_euler(EulerRot::XYZ, r.x.to_radians(), r.y.to_radians(), r.z.to_radians())).unwrap_or(Quat::IDENTITY);
                let s = sc.unwrap_or(Vec3::ONE);
                let t = pos.map(|p| p - c).unwrap_or(Vec3::ZERO) + mv.unwrap_or(Vec3::ZERO);
                self.deform_object(oi, move |p| c + q * ((p - c) * s) + t);
                if s.x * s.y * s.z < 0.0 {
                    let all: Vec<usize> = (0..self.doc.objects[oi].mesh.faces.len()).collect();
                    self.doc.objects[oi].mesh.flip(&all);
                }
                Ok(format!("Transformado: {}", self.object_summary(oi)))
            }
            "extrude" => {
                let oi = self.obj(a.get("object"))?;
                let faces = self.face_sel(oi, a.get("faces"))?;
                self.select_faces(oi, &faces);
                let (d0, s0) = (self.extrude_dist, self.extrude_scale);
                self.extrude_dist = num(a, "distance", 0.5);
                self.extrude_scale = num(a, "scale", 1.0).max(0.0);
                self.extrude();
                self.extrude_dist = d0;
                self.extrude_scale = s0;
                let tops: Vec<usize> = self.sel.faces.iter().filter(|(o, _)| *o == oi).map(|(_, f)| *f).collect();
                Ok(format!("Extrudido. Faces da ponta: {tops:?}. Objeto agora: {}", self.object_summary(oi)))
            }
            "mesh_op" => {
                let oi = self.obj(a.get("object"))?;
                let op = a.get("op").and_then(|v| v.as_str()).ok_or("faltou op")?;
                if op == "optimize" {
                    self.select_objects(&[oi]);
                    self.optimize_selected();
                    return Ok(self.status.clone());
                }
                let faces = self.face_sel(oi, a.get("faces"))?;
                self.select_faces(oi, &faces);
                match op {
                    "inset" => {
                        let old = self.inset_amount;
                        self.inset_amount = num(a, "amount", 0.25).clamp(0.05, 0.95);
                        self.inset();
                        self.inset_amount = old;
                    }
                    "subdivide" => self.subdivide(),
                    "triangulate" => self.triangulate(),
                    "flip" => self.flip_normals(),
                    "delete" => self.delete_selected(),
                    "auto_uv" => self.auto_uv_selected(),
                    _ => return Err(format!("op desconhecida \"{op}\"")),
                }
                let oi = oi.min(self.doc.objects.len().saturating_sub(1));
                let info = if self.doc.objects.is_empty() { "a cena ficou vazia".into() } else { self.object_summary(oi).to_string() };
                Ok(format!("{} — {info}", self.status))
            }
            "boolean" => {
                let x = self.obj(a.get("a"))?;
                let y = self.obj(a.get("b"))?;
                if x == y {
                    return Err("a e b precisam ser objetos diferentes".into());
                }
                let op = match a.get("op").and_then(|v| v.as_str()).unwrap_or("") {
                    "union" => BoolOp::Union,
                    "subtract" => BoolOp::Subtract,
                    "intersect" => BoolOp::Intersect,
                    o => return Err(format!("op desconhecida \"{o}\"")),
                };
                self.select_objects(&[x, y]);
                self.boolean(op);
                Ok(self.status.clone())
            }
            "join" => {
                let list: Vec<usize> = a.get("objects").and_then(|v| v.as_array()).ok_or("faltou objects")?.iter().map(|v| self.obj(Some(v))).collect::<R<_>>()?;
                let uniq: BTreeSet<usize> = list.iter().copied().collect();
                if uniq.len() < 2 {
                    return Err("diga pelo menos 2 objetos diferentes".into());
                }
                self.select_objects(&list);
                self.join_objects();
                Ok(self.status.clone())
            }
            "mirror_copy" => {
                let oi = self.obj(a.get("object"))?;
                let axis = match a.get("axis").and_then(|v| v.as_str()).unwrap_or("x") {
                    "x" | "X" => 0,
                    "y" | "Y" => 1,
                    _ => 2,
                };
                self.select_objects(&[oi]);
                self.mirror_copy(axis);
                Ok(self.status.clone())
            }
            "object_op" => {
                let oi = self.obj(a.get("object"))?;
                let op = a.get("op").and_then(|v| v.as_str()).ok_or("faltou op")?;
                self.push_undo();
                match op {
                    "duplicate" => {
                        let mut copy = self.doc.objects[oi].clone();
                        copy.name = self.doc.unique_name(a.get("name").and_then(|v| v.as_str()).unwrap_or(&copy.name));
                        if let Some(d) = vec3(a, "move")? {
                            copy.mesh.verts.iter_mut().for_each(|v| *v += d);
                        }
                        self.doc.objects.push(copy);
                        let ni = self.doc.objects.len() - 1;
                        self.select_objects(&[ni]);
                        Ok(format!("Cópia criada (usa a mesma pintura): {}", self.object_summary(ni)))
                    }
                    "delete" => {
                        let name = self.doc.objects.remove(oi).name;
                        self.sel.clear();
                        self.gc_pending = true;
                        Ok(format!("\"{name}\" apagado"))
                    }
                    "rename" => {
                        let name = a.get("name").and_then(|v| v.as_str()).ok_or("faltou name")?;
                        let name = self.doc.unique_name(name);
                        self.doc.objects[oi].name = name.clone();
                        Ok(format!("Renomeado para \"{name}\""))
                    }
                    "show" | "hide" => {
                        self.doc.objects[oi].visible = op == "show";
                        Ok(format!("\"{}\" {}", self.doc.objects[oi].name, if op == "show" { "visível" } else { "oculto" }))
                    }
                    _ => Err(format!("op desconhecida \"{op}\"")),
                }
            }
            "face_info" => {
                let oi = self.obj(a.get("object"))?;
                let m = &self.doc.objects[oi].mesh;
                let list: Vec<Value> = (0..m.faces.len())
                    .map(|f| {
                        let n = m.face_normal(f);
                        let c = m.face_center(f);
                        let r = uv_rect(&m.faces[f].uv);
                        json!({"index": f, "side": side_name(n), "normal": [n.x, n.y, n.z], "center": [c.x, c.y, c.z], "corners": m.faces[f].v.len(), "pixels": [r.2 - r.0, r.3 - r.1]})
                    })
                    .collect();
                Ok(json!({"object": self.doc.objects[oi].name, "faces": list, "note": "pixels = largura x altura da área de textura da face; linha 0 de paint_pixels é o topo da face vista de fora (em faces de cima/baixo, o topo aponta para trás, -Z)."}).to_string())
            }
            "paint_faces" => {
                let oi = self.obj(a.get("object"))?;
                let faces = self.face_sel(oi, a.get("faces"))?;
                let color = parse_color(a.get("color").ok_or("faltou color")?)?;
                let shading = a.get("shading").and_then(|v| v.as_bool()).unwrap_or(true);
                self.push_undo();
                self.paint_face_color(oi, &faces, color, shading);
                Ok(format!("{} faces de \"{}\" pintadas", faces.len(), self.doc.objects[oi].name))
            }
            "paint_pixels" => {
                let oi = self.obj(a.get("object"))?;
                let faces = self.face_sel(oi, a.get("faces"))?;
                let rows: Vec<Vec<char>> = a.get("rows").and_then(|v| v.as_array()).ok_or("faltou rows")?.iter().map(|r| r.as_str().unwrap_or("").chars().collect()).collect();
                let mut pal: BTreeMap<char, Rgba> = BTreeMap::new();
                for (k, v) in a.get("palette").and_then(|v| v.as_object()).ok_or("faltou palette")? {
                    let ch = k.chars().next().ok_or("chave vazia na palette")?;
                    pal.insert(ch, if v.is_null() { [0; 4] } else { parse_color(v)? });
                }
                let (ox, oy) = (a.get("x").and_then(|v| v.as_i64()).unwrap_or(0) as i32, a.get("y").and_then(|v| v.as_i64()).unwrap_or(0) as i32);
                let fit = a.get("fit").and_then(|v| v.as_bool()).unwrap_or(false);
                let gh = rows.len() as i32;
                let gw = rows.iter().map(|r| r.len()).max().unwrap_or(0) as i32;
                if gw == 0 || gh == 0 {
                    return Err("rows está vazio".into());
                }
                self.push_undo();
                let mut count = 0;
                for &f in &faces {
                    let r = uv_rect(&self.doc.objects[oi].mesh.faces[f].uv);
                    let (fw, fh) = (r.2 - r.0, r.3 - r.1);
                    let tex = self.doc.tex_mut();
                    if fit {
                        for py in 0..fh {
                            for px in 0..fw {
                                let gy = (py * gh / fh) as usize;
                                let gx = (px * gw / fw) as usize;
                                if let Some(c) = rows[gy].get(gx).and_then(|ch| pal.get(ch)) {
                                    tex.set(r.0 + px, r.1 + py, *c);
                                    count += 1;
                                }
                            }
                        }
                    } else {
                        for (gy, row) in rows.iter().enumerate() {
                            for (gx, ch) in row.iter().enumerate() {
                                let (px, py) = (ox + gx as i32, oy + gy as i32);
                                if px < 0 || py < 0 || px >= fw || py >= fh {
                                    continue;
                                }
                                if let Some(c) = pal.get(ch) {
                                    tex.set(r.0 + px, r.1 + py, *c);
                                    count += 1;
                                }
                            }
                        }
                    }
                }
                self.tex_dirty = true;
                Ok(format!("{count} pixels pintados em {} face(s)", faces.len()))
            }
            "settings" => {
                if let Some(p) = a.get("ppu").and_then(|v| v.as_u64()) {
                    self.doc.ppu = (p as u32).clamp(1, 128);
                }
                if let Some(l) = a.get("lock_texel").and_then(|v| v.as_bool()) {
                    self.lock_texel = l;
                }
                Ok(format!("pixels por unidade = {}, manter tamanho do pixel = {}", self.doc.ppu, self.lock_texel))
            }
            "history" => {
                match a.get("op").and_then(|v| v.as_str()) {
                    Some("redo") => self.redo(),
                    _ => self.undo(),
                }
                Ok(self.status.clone())
            }
            "file" => {
                let path = std::path::PathBuf::from(a.get("path").and_then(|v| v.as_str()).ok_or("faltou path")?);
                match a.get("op").and_then(|v| v.as_str()).unwrap_or("") {
                    "save" => {
                        crate::io::save_project(&self.doc, &path)?;
                        self.modified = false;
                        self.path = Some(path.clone());
                        Ok(format!("Salvo em {}", path.display()))
                    }
                    "open" => {
                        let doc = crate::io::load_project(&path)?;
                        self.push_undo();
                        self.doc = doc;
                        self.sel.clear();
                        self.tex_dirty = true;
                        self.path = Some(path.clone());
                        self.frame_view();
                        Ok(format!("Aberto {} — {} objetos", path.display(), self.doc.objects.len()))
                    }
                    "export" => {
                        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                        match ext.as_str() {
                            "glb" => crate::io::export_glb(&self.doc, &path)?,
                            "obj" => crate::io::export_obj(&self.doc, &path)?,
                            _ => return Err("use um caminho terminando em .obj ou .glb".into()),
                        }
                        Ok(format!("Exportado para {}", path.display()))
                    }
                    o => Err(format!("op desconhecida \"{o}\"")),
                }
            }
            _ => Err(format!("ferramenta desconhecida \"{tool}\"")),
        }
        .map(|s| {
            let _ = fmt3;
            s
        })
    }
}

impl App {
    /// Captura pedida pela IA: espera alguns quadros, tira a foto e recorta o viewport.
    /// Devolve true se consumiu o evento de captura deste quadro.
    pub fn handle_mcp_shot(&mut self, ctx: &egui::Context) -> bool {
        let Some(p) = &mut self.pending_shot else { return false };
        ctx.request_repaint();
        if p.wait > 0 {
            p.wait -= 1;
            if p.wait == 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new("mcp")));
            }
            return false;
        }
        let image = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        let Some(img) = image else { return false };
        let p = self.pending_shot.take().unwrap();
        (self.sel, self.primary) = p.restore_sel;
        self.sel.sanitize(&self.doc);
        if let Some(w) = p.restore_wire {
            self.show_wire = w;
        }
        let ppp = ctx.pixels_per_point();
        let (iw, ih) = (img.width() as i32, img.height() as i32);
        let r = if self.viewport_rect.is_positive() { self.viewport_rect } else { egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(iw as f32 / ppp, ih as f32 / ppp)) };
        let x0 = ((r.min.x * ppp).round() as i32).clamp(0, iw - 1);
        let y0 = ((r.min.y * ppp).round() as i32).clamp(0, ih - 1);
        let x1 = ((r.max.x * ppp).round() as i32).clamp(x0 + 1, iw);
        let y1 = ((r.max.y * ppp).round() as i32).clamp(y0 + 1, ih);
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for y in y0..y1 {
            for x in x0..x1 {
                let c = img.pixels[(y * iw + x) as usize];
                px.extend_from_slice(&[c.r(), c.g(), c.b(), 255]);
            }
        }
        let out = match (crate::texture::Image { w, h, px }).to_png() {
            Ok(png) => ToolOut { text: format!("Captura do viewport ({w}x{h})."), image_png: Some(png), error: false },
            Err(e) => ToolOut::err(e),
        };
        let _ = p.job.reply.send(out);
        true
    }
}
