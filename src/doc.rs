//! Documento: objetos, textura (atlas), seleção e histórico de desfazer.

use crate::mesh::{edge_key, face_basis, fit_linear, Hit, Mesh};
use crate::texture::{dist_to_poly, point_in_poly, Image, Occupancy, Rgba};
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
    /// Retângulos do atlas que o programa reservou sozinho para faces. Só eles
    /// podem ser limpos quando ficam sem uso — arte pintada à mão nunca é tocada.
    pub allocs: Vec<PxRect>,
}

/// Retângulo em pixels: (x0, y0, x1, y1), com x1/y1 exclusivos.
pub type PxRect = (i32, i32, i32, i32);

/// Menor retângulo de pixels que cobre uma lista de UVs.
pub fn uv_rect(uv: &[Vec2]) -> PxRect {
    let mut lo = Vec2::splat(f32::MAX);
    let mut hi = Vec2::splat(f32::MIN);
    for u in uv {
        lo = lo.min(*u);
        hi = hi.max(*u);
    }
    let x0 = (lo.x + 0.01).floor() as i32;
    let y0 = (lo.y + 0.01).floor() as i32;
    (x0, y0, ((hi.x - 0.01).ceil() as i32).max(x0 + 1), ((hi.y - 0.01).ceil() as i32).max(y0 + 1))
}

fn poly_normal(pts: &[Vec3]) -> Vec3 {
    let mut n = Vec3::ZERO;
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        n += Vec3::new((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y));
    }
    n.normalize_or_zero()
}

/// Estado de uma face antes de ser esticada, para manter o tamanho do pixel.
#[derive(Clone)]
pub struct FaceLock {
    pub obj: usize,
    pub face: usize,
    pts: Vec<Vec3>,
    uv: Vec<Vec2>,
    n: Vec3,
}

/// Coordenadas 2D dos cantos: numa base fixa do mundo (`world`) ou numa base
/// presa à própria face (origem no canto 0, eixo x ao longo da primeira aresta).
fn frame_coords(pts: &[Vec3], n: Vec3, world: bool) -> Option<Vec<Vec2>> {
    let (o, x, y) = if world {
        let (u, v) = face_basis(n);
        (Vec3::ZERO, u, v)
    } else {
        let x = (pts[1] - pts[0]).normalize_or_zero();
        if x == Vec3::ZERO {
            return None;
        }
        (pts[0], x, n.cross(x))
    };
    Some(pts.iter().map(|p| Vec2::new((*p - o).dot(x), (*p - o).dot(y))).collect())
}

/// UV nova de uma face travada depois que os cantos foram para `cur`.
/// None = a face só andou/girou (ou degenerou): mantém a UV antiga.
fn lock_uv(l: &FaceLock, cur: &[Vec3]) -> Option<Vec<Vec2>> {
    let n = cur.len();
    let mut rigid = true;
    for i in 0..n {
        for j in i + 1..n {
            if ((cur[i] - cur[j]).length() - (l.pts[i] - l.pts[j]).length()).abs() > 1e-4 {
                rigid = false;
            }
        }
    }
    if rigid {
        return None;
    }
    let nn = poly_normal(cur);
    if nn == Vec3::ZERO {
        return None;
    }
    let world = nn.dot(l.n) > 0.9999;
    let a = frame_coords(&l.pts, l.n, world)?;
    let b = frame_coords(cur, if world { l.n } else { nn }, world)?;
    let (c0, c1) = fit_linear(&a, &l.uv)?;
    let raw: Vec<Vec2> = b.iter().map(|p| c0 * p.x + c1 * p.y).collect();
    // Âncora: um canto que não se mexeu mantém sua UV; se todos se mexeram,
    // o canto superior esquerdo da área de textura fica onde estava.
    let shift = match (0..n).find(|&i| (cur[i] - l.pts[i]).length() < 1e-6) {
        Some(i) => l.uv[i] - raw[i],
        None => {
            let lo_old = l.uv.iter().fold(Vec2::splat(f32::MAX), |m, u| m.min(*u));
            let lo_new = raw.iter().fold(Vec2::splat(f32::MAX), |m, u| m.min(*u));
            lo_old - lo_new
        }
    };
    Some(raw.iter().map(|r| *r + shift).collect())
}

/// Cor mais comum (não transparente) de uma região da textura.
fn dominant_color(img: &Image, r: PxRect) -> Rgba {
    let mut count: std::collections::HashMap<Rgba, u32> = std::collections::HashMap::new();
    for y in r.1..r.3 {
        for x in r.0..r.2 {
            let c = img.get(x, y);
            if c[3] != 0 {
                *count.entry(c).or_default() += 1;
            }
        }
    }
    count.into_iter().max_by_key(|(c, n)| (*n, *c)).map_or([0; 4], |(c, _)| c)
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
        Document { objects: Vec::new(), tex: Arc::new(Image::new(64, 64, [0; 4])), ppu: 16, palette: default_palette(), color_counter: 0, allocs: Vec::new() }
    }
}

pub fn shade(c: Rgba, n: Vec3) -> Rgba {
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

    /// Área do atlas usada por faces, ignorando as listadas em `skip`.
    fn face_occupancy(&self, skip: &BTreeSet<(usize, usize)>) -> Occupancy {
        let mut occ = Occupancy::new(self.tex.w, self.tex.h);
        for (oi, o) in self.objects.iter().enumerate() {
            for (fi, f) in o.mesh.faces.iter().enumerate() {
                if skip.contains(&(oi, fi)) || !f.has_uv() {
                    continue;
                }
                let r = uv_rect(&f.uv);
                occ.mark(r.0, r.1, r.2 - r.0, r.3 - r.1);
            }
        }
        occ
    }

    /// Ocupação para reservar espaço novo: além das faces, todo pixel já pintado
    /// conta como ocupado, para nunca sobrescrever arte (tiles, desenhos soltos).
    fn occupancy(&self, skip: &BTreeSet<(usize, usize)>) -> Occupancy {
        let mut occ = self.face_occupancy(skip);
        occ.mark_opaque(&self.tex);
        occ
    }

    /// Reserva um retângulo livre de w×h, crescendo a textura se precisar.
    fn alloc(&mut self, occ: &mut Occupancy, w: u32, h: u32) -> Option<(u32, u32)> {
        let pos = loop {
            if let Some(p) = occ.find(w, h) {
                break Some(p);
            }
            let (mut nw, mut nh) = (occ.w, occ.h);
            if nw <= nh && nw < 4096 {
                nw *= 2;
            } else if nh < 4096 {
                nh *= 2;
            } else {
                break None;
            }
            occ.grow(nw, nh);
        };
        if occ.w != self.tex.w || occ.h != self.tex.h {
            self.tex_mut().resize_canvas(occ.w, occ.h);
        }
        if let Some((x, y)) = pos {
            occ.mark(x as i32, y as i32, w as i32, h as i32);
            self.allocs.push((x as i32, y as i32, (x + w) as i32, (y + h) as i32));
        }
        pos
    }

    /// Limpa os retângulos reservados que nenhuma face usa mais (objetos apagados,
    /// faces fundidas, UVs refeitas), devolvendo o espaço ao atlas.
    pub fn gc_allocs(&mut self) -> bool {
        if self.allocs.is_empty() {
            return false;
        }
        let occ = self.face_occupancy(&BTreeSet::new());
        let used = |r: &PxRect| (r.1..r.3).any(|y| (r.0..r.2).any(|x| x >= 0 && y >= 0 && x < occ.w as i32 && y < occ.h as i32 && occ.get(x, y)));
        let free: Vec<PxRect> = self.allocs.iter().filter(|r| !used(r)).copied().collect();
        if free.is_empty() {
            return false;
        }
        self.allocs.retain(|r| used(r));
        let mut changed = false;
        for r in free {
            let dirty = (r.1..r.3).any(|y| (r.0..r.2).any(|x| self.tex.get(x, y)[3] != 0));
            if dirty {
                self.tex_mut().fill_rect(r.0, r.1, r.2 - r.0, r.3 - r.1, [0; 4]);
                changed = true;
            }
        }
        changed
    }

    /// Apaga todo pixel que não está sob nenhuma face. Devolve quantos apagou.
    pub fn clear_unused_pixels(&mut self) -> usize {
        let occ = self.face_occupancy(&BTreeSet::new());
        let (w, h) = (self.tex.w as i32, self.tex.h as i32);
        let mut list = Vec::new();
        for y in 0..h {
            for x in 0..w {
                if !occ.get(x, y) && self.tex.get(x, y)[3] != 0 {
                    list.push((x, y));
                }
            }
        }
        if !list.is_empty() {
            let tex = self.tex_mut();
            for (x, y) in &list {
                tex.set(*x, *y, [0; 4]);
            }
        }
        self.allocs.clear();
        list.len()
    }

    /// Dá a cada face um retângulo próprio no atlas, com densidade de pixel uniforme,
    /// e pinta esse retângulo com uma cor base. Cresce a textura se faltar espaço.
    pub fn auto_uv(&mut self, faces: &[(usize, usize)], color: Rgba) {
        // As faces que já tinham UV largam o espaço antigo antes de ganhar o novo.
        let mut had_uv = false;
        for &(oi, fi) in faces {
            if let Some(f) = self.objects.get_mut(oi).and_then(|o| o.mesh.faces.get_mut(fi)) {
                had_uv |= f.has_uv();
                f.uv.iter_mut().for_each(|u| *u = Vec2::ZERO);
            }
        }
        if had_uv {
            self.gc_allocs();
        }
        let mut occ = self.occupancy(&BTreeSet::new());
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
            // Só reduz a densidade em faces enormes (mais de 64 unidades a 16 px).
            if ext > 1024.0 {
                scale *= 1024.0 / ext;
            }
            let w = (((hi.x - lo.x) * scale - 0.01).ceil() as i32).max(1) as u32;
            let h = (((hi.y - lo.y) * scale - 0.01).ceil() as i32).max(1) as u32;
            let (x, y) = self.alloc(&mut occ, w, h).unwrap_or((0, 0));
            self.tex_mut().fill_rect(x as i32, y as i32, w as i32, h as i32, shade(color, n));
            let face = &mut self.objects[oi].mesh.faces[fi];
            for (k, p) in pts.iter().enumerate() {
                face.uv[k] = Vec2::new(x as f32 + (p.x - lo.x) * scale, y as f32 + (hi.y - p.y) * scale);
            }
        }
    }

    // ------------------------------------------------------------ trava de densidade

    /// Guarda o estado das faces que tocam os vértices que vão se mexer.
    pub fn lock_faces(&self, verts: &BTreeMap<usize, BTreeSet<u32>>) -> Vec<FaceLock> {
        let mut out = Vec::new();
        for (&oi, vs) in verts {
            let Some(o) = self.objects.get(oi) else { continue };
            for (fi, f) in o.mesh.faces.iter().enumerate() {
                if f.has_uv() && f.v.iter().any(|v| vs.contains(v)) {
                    let pts: Vec<Vec3> = f.v.iter().map(|v| o.mesh.verts[*v as usize]).collect();
                    let n = poly_normal(&pts);
                    if n != Vec3::ZERO {
                        out.push(FaceLock { obj: oi, face: fi, pts, uv: f.uv.clone(), n });
                    }
                }
            }
        }
        out
    }

    /// Recalcula a UV das faces travadas para a posição atual dos vértices, de
    /// forma que cada pixel da textura continue do mesmo tamanho no modelo.
    pub fn apply_locks(&mut self, locks: &[FaceLock]) {
        for l in locks {
            let Some(mesh) = self.objects.get(l.obj).map(|o| &o.mesh) else { continue };
            let Some(f) = mesh.faces.get(l.face) else { continue };
            if f.v.len() != l.pts.len() {
                continue;
            }
            let cur: Vec<Vec3> = f.v.iter().map(|v| mesh.verts[*v as usize]).collect();
            let uv = lock_uv(l, &cur).unwrap_or_else(|| l.uv.clone());
            self.objects[l.obj].mesh.faces[l.face].uv = uv;
        }
    }

    /// Dá pixels de verdade para a área nova das faces que cresceram: expande o
    /// retângulo no lugar se houver espaço, senão muda a face para um retângulo
    /// novo levando a pintura junto. A área nova recebe a cor predominante da face.
    /// Devolve true se a textura mudou.
    pub fn finalize_locks(&mut self, locks: &[FaceLock]) -> bool {
        let mut pending: Vec<(usize, PxRect, PxRect)> = Vec::new();
        for (k, l) in locks.iter().enumerate() {
            let Some(f) = self.objects.get(l.obj).and_then(|o| o.mesh.faces.get(l.face)) else { continue };
            if f.uv.len() != l.uv.len() || f.uv == l.uv {
                continue;
            }
            let (new, old) = (uv_rect(&f.uv), uv_rect(&l.uv));
            if new.0 >= old.0 && new.1 >= old.1 && new.2 <= old.2 && new.3 <= old.3 {
                continue;
            }
            pending.push((k, new, old));
        }
        if pending.is_empty() {
            return false;
        }
        let snapshot = self.tex.clone();
        let mut occ = self.occupancy(&BTreeSet::new());
        for (_, _, old) in &pending {
            occ.mark(old.0, old.1, old.2 - old.0, old.3 - old.1);
        }
        let mut changed = false;
        for (k, new, old) in pending {
            let l = &locks[k];
            let (w, h) = (new.2 - new.0, new.3 - new.1);
            let fill = dominant_color(&snapshot, old);
            let in_old = |x: i32, y: i32| x >= old.0 && y >= old.1 && x < old.2 && y < old.3;
            if w > 1024 || h > 1024 {
                self.objects[l.obj].mesh.faces[l.face].uv = l.uv.clone();
                continue;
            }
            let fits = new.0 >= 0
                && new.1 >= 0
                && new.2 <= occ.w as i32
                && new.3 <= occ.h as i32
                && (new.1..new.3).all(|y| (new.0..new.2).all(|x| in_old(x, y) || !occ.get(x, y)));
            if fits {
                occ.mark(new.0, new.1, w, h);
                let tex = self.tex_mut();
                for y in new.1..new.3 {
                    for x in new.0..new.2 {
                        if !in_old(x, y) {
                            tex.set(x, y, fill);
                        }
                    }
                }
                match self.allocs.iter_mut().find(|r| **r == old) {
                    Some(r) => *r = new,
                    None => self.allocs.push(new),
                }
                changed = true;
                continue;
            }
            match self.alloc(&mut occ, w as u32, h as u32) {
                Some((ax, ay)) => {
                    let (ax, ay) = (ax as i32, ay as i32);
                    let tex = self.tex_mut();
                    for dy in 0..h {
                        for dx in 0..w {
                            let (sx, sy) = (new.0 + dx, new.1 + dy);
                            let c = if in_old(sx, sy) { snapshot.get(sx, sy) } else { fill };
                            tex.set(ax + dx, ay + dy, c);
                        }
                    }
                    let d = Vec2::new((ax - new.0) as f32, (ay - new.1) as f32);
                    for uv in &mut self.objects[l.obj].mesh.faces[l.face].uv {
                        *uv += d;
                    }
                    changed = true;
                }
                None => self.objects[l.obj].mesh.faces[l.face].uv = l.uv.clone(),
            }
        }
        changed
    }

    // ------------------------------------------------------------ otimização de malha

    /// Reduz o número de faces de um objeto sem mudar a forma nem a pintura:
    /// funde faces vizinhas no mesmo plano. Quando as duas usam pedaços diferentes
    /// da textura, a pintura é copiada para um retângulo novo que cobre a face unida.
    /// Devolve quantas faces foram eliminadas.
    pub fn optimize_object(&mut self, oi: usize, bake: bool) -> usize {
        let Some(obj) = self.objects.get_mut(oi) else { return 0 };
        let before = obj.mesh.faces.len();
        obj.mesh.merge_coplanar();
        if !bake {
            return before - self.objects[oi].mesh.faces.len();
        }
        struct Src {
            pts: Vec<Vec3>,
            uv: Vec<Vec2>,
        }
        let mesh = &mut self.objects[oi].mesh;
        let sources: Vec<Src> =
            mesh.faces.iter().map(|f| Src { pts: f.v.iter().map(|v| mesh.verts[*v as usize]).collect(), uv: f.uv.clone() }).collect();
        let groups = mesh.merge_groups(false);
        let merged: Vec<usize> = (0..groups.len()).filter(|g| groups[*g].len() > 1).collect();
        if merged.is_empty() {
            return before - self.objects[oi].mesh.faces.len();
        }
        let snapshot = self.tex.clone();
        for &fi in &merged {
            self.objects[oi].mesh.faces[fi].uv.iter_mut().for_each(|u| *u = Vec2::ZERO);
        }
        self.gc_allocs();
        let mut occ = self.occupancy(&BTreeSet::new());
        let ppu = self.ppu as f32;
        for &fi in &merged {
            let mesh = &self.objects[oi].mesh;
            let n = mesh.face_normal(fi);
            let (u, v) = face_basis(n);
            let proj = |p: Vec3| Vec2::new(p.dot(u), p.dot(v));
            let pts: Vec<Vec2> = mesh.faces[fi].v.iter().map(|&i| proj(mesh.verts[i as usize])).collect();
            let lo = pts.iter().fold(Vec2::splat(f32::MAX), |m, p| m.min(*p));
            let hi = pts.iter().fold(Vec2::splat(f32::MIN), |m, p| m.max(*p));
            let mut scale = ppu;
            let ext = (hi - lo).max_element() * scale;
            if ext > 1024.0 {
                scale *= 1024.0 / ext;
            }
            let w = (((hi.x - lo.x) * scale - 0.01).ceil() as i32).max(1);
            let h = (((hi.y - lo.y) * scale - 0.01).ceil() as i32).max(1);
            // Cada face de origem: contorno 2D no plano e o mapa afim plano -> textura.
            struct Map {
                poly: Vec<Vec2>,
                lm: Vec2,
                um: Vec2,
                c0: Vec2,
                c1: Vec2,
                rect: PxRect,
            }
            let maps: Vec<Map> = groups[fi]
                .iter()
                .filter_map(|&si| {
                    let s = &sources[si];
                    let poly: Vec<Vec2> = s.pts.iter().map(|p| proj(*p)).collect();
                    let (c0, c1) = fit_linear(&poly, &s.uv)?;
                    let k = poly.len() as f32;
                    Some(Map { lm: poly.iter().copied().sum::<Vec2>() / k, um: s.uv.iter().copied().sum::<Vec2>() / k, c0, c1, rect: uv_rect(&s.uv), poly })
                })
                .collect();
            let (x, y) = self.alloc(&mut occ, w as u32, h as u32).unwrap_or((0, 0));
            let (x, y) = (x as i32, y as i32);
            let fallback = shade(BASE_COLORS[0], n);
            let tex = self.tex_mut();
            for py in 0..h {
                for px in 0..w {
                    let p = Vec2::new(lo.x + (px as f32 + 0.5) / scale, hi.y - (py as f32 + 0.5) / scale);
                    let best = maps.iter().min_by(|a, b| {
                        let da = if point_in_poly(p, &a.poly) { 0.0 } else { dist_to_poly(p, &a.poly) };
                        let db = if point_in_poly(p, &b.poly) { 0.0 } else { dist_to_poly(p, &b.poly) };
                        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                    });
                    let c = match best {
                        Some(m) => {
                            let t = m.um + m.c0 * (p.x - m.lm.x) + m.c1 * (p.y - m.lm.y);
                            let sx = (t.x.floor() as i32).clamp(m.rect.0, m.rect.2 - 1);
                            let sy = (t.y.floor() as i32).clamp(m.rect.1, m.rect.3 - 1);
                            snapshot.get(sx, sy)
                        }
                        None => fallback,
                    };
                    tex.set(x + px, y + py, c);
                }
            }
            let face = &mut self.objects[oi].mesh.faces[fi];
            for (k, p) in pts.iter().enumerate() {
                face.uv[k] = Vec2::new(x as f32 + (p.x - lo.x) * scale, y as f32 + (hi.y - p.y) * scale);
            }
        }
        before - self.objects[oi].mesh.faces.len()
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
