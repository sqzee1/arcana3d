//! Documento: objetos, textura (atlas), seleção e histórico de desfazer.

use crate::mesh::{edge_key, face_basis, Hit, Mesh};
use crate::texture::{Image, Occupancy, Rgba};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Object {
    pub name: String,
    pub mesh: Mesh,
    #[serde(default = "yes")]
    pub visible: bool,
}

fn yes() -> bool {
    true
}

#[derive(Clone)]
pub struct Document {
    pub objects: Vec<Object>,
    pub tex: Arc<Image>,
    /// Pixels de textura por unidade do mundo.
    pub ppu: u32,
    pub palette: Vec<Rgba>,
    pub color_counter: usize,
}

pub const BASE_COLORS: [Rgba; 8] = [
    [186, 192, 204, 255],
    [112, 176, 124, 255],
    [104, 152, 208, 255],
    [208, 108, 108, 255],
    [176, 132, 204, 255],
    [220, 200, 110, 255],
    [110, 190, 190, 255],
    [222, 164, 92, 255],
];

pub fn default_palette() -> Vec<Rgba> {
    const HEX: [u32; 40] = [
        0x000000, 0x1b1b29, 0x2f3148, 0x4c5270, 0x7a84a0, 0xaab3c7, 0xdfe4ec, 0xffffff, 0x3b1725, 0x73172d, 0xb4202a, 0xdf3e23, 0xfa6a0a,
        0xf9a31b, 0xffd541, 0xfffc9e, 0x14342b, 0x1a5c3a, 0x24823a, 0x59c135, 0x9cdb43, 0xd6f264, 0x0e2a47, 0x143f7a, 0x1d6fd1, 0x20a6e8,
        0x5bd6f5, 0xb8f1ff, 0x2a1a4a, 0x52268c, 0x8a3fc4, 0xc56be0, 0xf2a6e8, 0x3f2314, 0x6b3a1c, 0x9c5a2c, 0xc98a4b, 0xe8b987, 0xf5dcc0,
        0x8a5a6a,
    ];
    HEX.iter().map(|h| [(h >> 16) as u8, (h >> 8) as u8, *h as u8, 255]).collect()
}

impl Default for Document {
    fn default() -> Self {
        Document { objects: Vec::new(), tex: Arc::new(Image::new(64, 64, [0; 4])), ppu: 16, palette: default_palette(), color_counter: 0 }
    }
}

fn shade(c: Rgba, n: Vec3) -> Rgba {
    let l = n.dot(Vec3::new(0.3, 0.85, 0.45).normalize());
    let k = 0.84 + 0.16 * l;
    [(c[0] as f32 * k).min(255.0) as u8, (c[1] as f32 * k).min(255.0) as u8, (c[2] as f32 * k).min(255.0) as u8, c[3]]
}

impl Document {
    pub fn tex_mut(&mut self) -> &mut Image {
        Arc::make_mut(&mut self.tex)
    }

    pub fn next_color(&mut self) -> Rgba {
        let c = BASE_COLORS[self.color_counter % BASE_COLORS.len()];
        self.color_counter += 1;
        c
    }

    pub fn unique_name(&self, base: &str) -> String {
        if !self.objects.iter().any(|o| o.name == base) {
            return base.to_string();
        }
        let mut i = 2;
        loop {
            let n = format!("{base} {i}");
            if !self.objects.iter().any(|o| o.name == n) {
                return n;
            }
            i += 1;
        }
    }

    /// Ocupação do atlas, ignorando as faces listadas em `skip`.
    fn occupancy(&self, skip: &BTreeSet<(usize, usize)>) -> Occupancy {
        let mut occ = Occupancy::new(self.tex.w, self.tex.h);
        for (oi, o) in self.objects.iter().enumerate() {
            for (fi, f) in o.mesh.faces.iter().enumerate() {
                if skip.contains(&(oi, fi)) || !f.has_uv() {
                    continue;
                }
                let (lo, hi) = f.uv_bounds();
                let x0 = (lo.x + 0.01).floor() as i32;
                let y0 = (lo.y + 0.01).floor() as i32;
                let x1 = (hi.x - 0.01).ceil() as i32;
                let y1 = (hi.y - 0.01).ceil() as i32;
                occ.mark(x0, y0, (x1 - x0).max(1), (y1 - y0).max(1));
            }
        }
        occ
    }

    /// Dá a cada face um retângulo próprio no atlas, com densidade de pixel uniforme,
    /// e pinta esse retângulo com uma cor base. Cresce a textura se faltar espaço.
    pub fn auto_uv(&mut self, faces: &[(usize, usize)], color: Rgba) {
        let skip: BTreeSet<(usize, usize)> = faces.iter().copied().collect();
        let mut occ = self.occupancy(&skip);
        let ppu = self.ppu as f32;
        for &(oi, fi) in faces {
            let Some(obj) = self.objects.get(oi) else { continue };
            if fi >= obj.mesh.faces.len() {
                continue;
            }
            let n = obj.mesh.face_normal(fi);
            let (u, v) = face_basis(n);
            let pts: Vec<Vec2> = obj.mesh.faces[fi].v.iter().map(|&i| Vec2::new(obj.mesh.verts[i as usize].dot(u), obj.mesh.verts[i as usize].dot(v))).collect();
            let mut lo = Vec2::splat(f32::MAX);
            let mut hi = Vec2::splat(f32::MIN);
            for p in &pts {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
            let mut scale = ppu;
            let ext = (hi - lo).max_element() * scale;
            if ext > 256.0 {
                scale *= 256.0 / ext;
            }
            let w = (((hi.x - lo.x) * scale - 0.01).ceil() as i32).max(1) as u32;
            let h = (((hi.y - lo.y) * scale - 0.01).ceil() as i32).max(1) as u32;
            let (x, y) = loop {
                if let Some(p) = occ.find(w, h) {
                    break p;
                }
                let (mut nw, mut nh) = (occ.w, occ.h);
                if nw <= nh && nw < 4096 {
                    nw *= 2;
                } else if nh < 4096 {
                    nh *= 2;
                } else {
                    break (0, 0);
                }
                occ.grow(nw, nh);
            };
            occ.mark(x as i32, y as i32, w as i32, h as i32);
            if occ.w != self.tex.w || occ.h != self.tex.h {
                self.tex_mut().resize_canvas(occ.w, occ.h);
            }
            self.tex_mut().fill_rect(x as i32, y as i32, w as i32, h as i32, shade(color, n));
            let face = &mut self.objects[oi].mesh.faces[fi];
            for (k, p) in pts.iter().enumerate() {
                face.uv[k] = Vec2::new(x as f32 + (p.x - lo.x) * scale, y as f32 + (hi.y - p.y) * scale);
            }
        }
    }

    pub fn add_object(&mut self, name: &str, mesh: Mesh) -> usize {
        let name = self.unique_name(name);
        self.objects.push(Object { name, mesh, visible: true });
        let oi = self.objects.len() - 1;
        let faces: Vec<(usize, usize)> =
            self.objects[oi].mesh.faces.iter().enumerate().filter(|(_, f)| !f.has_uv()).map(|(fi, _)| (oi, fi)).collect();
        if !faces.is_empty() {
            let c = self.next_color();
            self.auto_uv(&faces, c);
        }
        oi
    }

    pub fn raycast(&self, ro: Vec3, rd: Vec3, cull: bool) -> Option<(usize, Hit)> {
        let mut best: Option<(usize, Hit)> = None;
        for (oi, o) in self.objects.iter().enumerate() {
            if !o.visible {
                continue;
            }
            if let Some(h) = o.mesh.raycast(ro, rd, cull) {
                if best.map_or(true, |b| h.t < b.1.t) {
                    best = Some((oi, h));
                }
            }
        }
        best
    }

    pub fn counts(&self) -> (usize, usize, usize) {
        let mut v = 0;
        let mut f = 0;
        let mut t = 0;
        for o in &self.objects {
            v += o.mesh.verts.len();
            f += o.mesh.faces.len();
            t += o.mesh.faces.iter().map(|f| f.v.len().saturating_sub(2)).sum::<usize>();
        }
        (v, f, t)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelMode {
    Object,
    Face,
    Edge,
    Vertex,
}

#[derive(Clone, Default)]
pub struct Selection {
    pub objects: BTreeSet<usize>,
    pub faces: BTreeSet<(usize, usize)>,
    pub edges: BTreeSet<(usize, u32, u32)>,
    pub verts: BTreeSet<(usize, u32)>,
}

impl Selection {
    pub fn clear(&mut self) {
        *self = Selection::default();
    }

    pub fn is_empty(&self, mode: SelMode) -> bool {
        match mode {
            SelMode::Object => self.objects.is_empty(),
            SelMode::Face => self.faces.is_empty(),
            SelMode::Edge => self.edges.is_empty(),
            SelMode::Vertex => self.verts.is_empty(),
        }
    }

    /// Descarta índices que não existem mais.
    pub fn sanitize(&mut self, doc: &Document) {
        let n = doc.objects.len();
        self.objects.retain(|o| *o < n);
        self.faces.retain(|(o, f)| *o < n && *f < doc.objects[*o].mesh.faces.len());
        self.verts.retain(|(o, v)| *o < n && (*v as usize) < doc.objects[*o].mesh.verts.len());
        self.edges.retain(|(o, a, b)| *o < n && (*a as usize) < doc.objects[*o].mesh.verts.len() && (*b as usize) < doc.objects[*o].mesh.verts.len());
    }

    /// Vértices afetados pela seleção atual, por objeto.
    pub fn verts_by_obj(&self, doc: &Document, mode: SelMode) -> BTreeMap<usize, BTreeSet<u32>> {
        let mut out: BTreeMap<usize, BTreeSet<u32>> = BTreeMap::new();
        match mode {
            SelMode::Object => {
                for &o in &self.objects {
                    out.entry(o).or_default().extend(0..doc.objects[o].mesh.verts.len() as u32);
                }
            }
            SelMode::Face => {
                for &(o, f) in &self.faces {
                    out.entry(o).or_default().extend(doc.objects[o].mesh.faces[f].v.iter().copied());
                }
            }
            SelMode::Edge => {
                for &(o, a, b) in &self.edges {
                    out.entry(o).or_default().extend([a, b]);
                }
            }
            SelMode::Vertex => {
                for &(o, v) in &self.verts {
                    out.entry(o).or_default().insert(v);
                }
            }
        }
        out
    }

    /// Faces cobertas pela seleção atual, por objeto.
    pub fn faces_by_obj(&self, doc: &Document, mode: SelMode) -> BTreeMap<usize, Vec<usize>> {
        let mut out: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        match mode {
            SelMode::Object => {
                for &o in &self.objects {
                    out.insert(o, (0..doc.objects[o].mesh.faces.len()).collect());
                }
            }
            SelMode::Face => {
                for &(o, f) in &self.faces {
                    out.entry(o).or_default().push(f);
                }
            }
            SelMode::Vertex => {
                for (o, vs) in self.verts_by_obj(doc, mode) {
                    let list: Vec<usize> =
                        doc.objects[o].mesh.faces.iter().enumerate().filter(|(_, f)| f.v.iter().all(|v| vs.contains(v))).map(|(i, _)| i).collect();
                    if !list.is_empty() {
                        out.insert(o, list);
                    }
                }
            }
            SelMode::Edge => {
                let mut per: BTreeMap<usize, BTreeSet<(u32, u32)>> = BTreeMap::new();
                for &(o, a, b) in &self.edges {
                    per.entry(o).or_default().insert(edge_key(a, b));
                }
                for (o, es) in per {
                    let list: Vec<usize> = doc.objects[o]
                        .mesh
                        .faces
                        .iter()
                        .enumerate()
                        .filter(|(_, f)| (0..f.v.len()).all(|i| es.contains(&edge_key(f.v[i], f.v[(i + 1) % f.v.len()]))))
                        .map(|(i, _)| i)
                        .collect();
                    if !list.is_empty() {
                        out.insert(o, list);
                    }
                }
            }
        }
        out
    }

    pub fn face_list(&self, doc: &Document, mode: SelMode) -> Vec<(usize, usize)> {
        self.faces_by_obj(doc, mode).into_iter().flat_map(|(o, fs)| fs.into_iter().map(move |f| (o, f))).collect()
    }
}

#[derive(Default)]
pub struct History {
    undo: Vec<Document>,
    redo: Vec<Document>,
}

impl History {
    pub fn push(&mut self, doc: &Document) {
        self.undo.push(doc.clone());
        if self.undo.len() > 120 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    pub fn undo(&mut self, doc: &mut Document) -> bool {
        match self.undo.pop() {
            Some(d) => {
                self.redo.push(std::mem::replace(doc, d));
                true
            }
            None => false,
        }
    }
    pub fn redo(&mut self, doc: &mut Document) -> bool {
        match self.redo.pop() {
            Some(d) => {
                self.undo.push(std::mem::replace(doc, d));
                true
            }
            None => false,
        }
    }
    /// Descarta o último ponto de desfazer (quando a ação não mudou nada).
    pub fn discard_last(&mut self) {
        self.undo.pop();
    }
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}
