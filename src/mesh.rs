//! Malha poligonal (triângulos, quads e n-gons convexos) com UV por canto.
//! As UVs ficam em pixels da textura, assim redimensionar o atlas não quebra nada.

use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Face {
    pub v: Vec<u32>,
    pub uv: Vec<Vec2>,
}

impl Face {
    pub fn new(v: Vec<u32>) -> Self {
        let n = v.len();
        Face { v, uv: vec![Vec2::ZERO; n] }
    }
    pub fn uv_bounds(&self) -> (Vec2, Vec2) {
        let mut lo = Vec2::splat(f32::MAX);
        let mut hi = Vec2::splat(f32::MIN);
        for u in &self.uv {
            lo = lo.min(*u);
            hi = hi.max(*u);
        }
        (lo, hi)
    }
    pub fn has_uv(&self) -> bool {
        let (lo, hi) = self.uv_bounds();
        (hi - lo).max_element() > 1e-4
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Mesh {
    pub verts: Vec<Vec3>,
    pub faces: Vec<Face>,
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub t: f32,
    pub face: usize,
    /// Índice do triângulo no leque da face (cantos 0, tri, tri+1).
    pub tri: usize,
    pub uv: Vec2,
    pub pos: Vec3,
}

pub fn edge_key(a: u32, b: u32) -> (u32, u32) {
    if a < b {
        (a, b)
    } else {
        (b, a)
    }
}

/// Base (u, v) de uma face a partir da normal: u aponta para a direita de quem
/// olha a face de frente, v aponta para "cima".
pub fn face_basis(n: Vec3) -> (Vec3, Vec3) {
    let up = if n.y.abs() > 0.9 {
        if n.y > 0.0 {
            Vec3::NEG_Z
        } else {
            Vec3::Z
        }
    } else {
        Vec3::Y
    };
    let u = up.cross(n).normalize_or_zero();
    let v = n.cross(u).normalize_or_zero();
    (u, v)
}

/// Ajuste linear (mínimos quadrados) de pontos 2D locais para UV, em torno das médias.
/// Devolve as duas colunas da matriz: uv ≈ média_uv + c0·dx + c1·dy.
pub fn fit_linear(loc: &[Vec2], uv: &[Vec2]) -> Option<(Vec2, Vec2)> {
    let n = loc.len().min(uv.len());
    if n < 3 {
        return None;
    }
    let lm = loc[..n].iter().copied().sum::<Vec2>() / n as f32;
    let um = uv[..n].iter().copied().sum::<Vec2>() / n as f32;
    let (mut sxx, mut sxy, mut syy) = (0.0f32, 0.0f32, 0.0f32);
    let (mut bx, mut by) = (Vec2::ZERO, Vec2::ZERO);
    for i in 0..n {
        let d = loc[i] - lm;
        let e = uv[i] - um;
        sxx += d.x * d.x;
        sxy += d.x * d.y;
        syy += d.y * d.y;
        bx += e * d.x;
        by += e * d.y;
    }
    let det = sxx * syy - sxy * sxy;
    if det.abs() < 1e-9 * (sxx * syy).max(1e-12) || det.abs() < 1e-12 {
        return None;
    }
    let c0 = (bx * syy - by * sxy) / det;
    let c1 = (by * sxx - bx * sxy) / det;
    Some((c0, c1))
}

impl Mesh {
    pub fn face_normal(&self, f: usize) -> Vec3 {
        let face = &self.faces[f];
        let n = face.v.len();
        let mut acc = Vec3::ZERO;
        for i in 0..n {
            let a = self.verts[face.v[i] as usize];
            let b = self.verts[face.v[(i + 1) % n] as usize];
            acc += Vec3::new(
                (a.y - b.y) * (a.z + b.z),
                (a.z - b.z) * (a.x + b.x),
                (a.x - b.x) * (a.y + b.y),
            );
        }
        acc.normalize_or_zero()
    }

    pub fn face_center(&self, f: usize) -> Vec3 {
        let face = &self.faces[f];
        let mut c = Vec3::ZERO;
        for &i in &face.v {
            c += self.verts[i as usize];
        }
        c / face.v.len().max(1) as f32
    }

    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        if self.verts.is_empty() {
            return None;
        }
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for v in &self.verts {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        Some((lo, hi))
    }

    pub fn raycast(&self, ro: Vec3, rd: Vec3, cull_back: bool) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        for (fi, face) in self.faces.iter().enumerate() {
            let n = face.v.len();
            if n < 3 {
                continue;
            }
            let p0 = self.verts[face.v[0] as usize];
            for i in 1..n - 1 {
                let p1 = self.verts[face.v[i] as usize];
                let p2 = self.verts[face.v[i + 1] as usize];
                let e1 = p1 - p0;
                let e2 = p2 - p0;
                let pv = rd.cross(e2);
                let det = e1.dot(pv);
                if det.abs() < 1e-9 || (cull_back && det < 0.0) {
                    continue;
                }
                let inv = 1.0 / det;
                let tv = ro - p0;
                let u = tv.dot(pv) * inv;
                if !(-1e-5..=1.0 + 1e-5).contains(&u) {
                    continue;
                }
                let qv = tv.cross(e1);
                let v = rd.dot(qv) * inv;
                if v < -1e-5 || u + v > 1.0 + 1e-5 {
                    continue;
                }
                let t = e2.dot(qv) * inv;
                if t <= 1e-5 {
                    continue;
                }
                if best.map_or(true, |b| t < b.t) {
                    let uv = face.uv[0] * (1.0 - u - v) + face.uv[i] * u + face.uv[i + 1] * v;
                    best = Some(Hit { t, face: fi, tri: i, uv, pos: ro + rd * t });
                }
            }
        }
        best
    }

    pub fn edges(&self) -> Vec<(u32, u32)> {
        let mut set = HashSet::new();
        let mut out = Vec::new();
        for face in &self.faces {
            let n = face.v.len();
            for i in 0..n {
                let k = edge_key(face.v[i], face.v[(i + 1) % n]);
                if set.insert(k) {
                    out.push(k);
                }
            }
        }
        out
    }

    /// Junta outra malha nesta. Retorna (offset de vértices, offset de faces).
    pub fn append(&mut self, other: &Mesh) -> (u32, usize) {
        let vo = self.verts.len() as u32;
        let fo = self.faces.len();
        self.verts.extend_from_slice(&other.verts);
        for f in &other.faces {
            self.faces.push(Face { v: f.v.iter().map(|i| i + vo).collect(), uv: f.uv.clone() });
        }
        (vo, fo)
    }

    /// Remove vértices sem uso.
    pub fn compact(&mut self) {
        let mut used = vec![false; self.verts.len()];
        for f in &self.faces {
            for &i in &f.v {
                used[i as usize] = true;
            }
        }
        let mut remap = vec![u32::MAX; self.verts.len()];
        let mut nv = Vec::with_capacity(self.verts.len());
        for (i, u) in used.iter().enumerate() {
            if *u {
                remap[i] = nv.len() as u32;
                nv.push(self.verts[i]);
            }
        }
        for f in &mut self.faces {
            for i in &mut f.v {
                *i = remap[*i as usize];
            }
        }
        self.verts = nv;
    }

    /// Remove cantos repetidos e faces degeneradas.
    pub fn cleanup_faces(&mut self) {
        for f in &mut self.faces {
            let mut i = 0;
            while f.v.len() >= 2 && i < f.v.len() {
                let j = (i + 1) % f.v.len();
                if f.v[i] == f.v[j] {
                    f.v.remove(j);
                    f.uv.remove(j);
                    if j == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        }
        self.faces.retain(|f| {
            let uniq: HashSet<u32> = f.v.iter().copied().collect();
            uniq.len() >= 3 && uniq.len() == f.v.len()
        });
    }

    /// Solda vértices mais próximos que `eps`. Retorna quantos foram fundidos.
    pub fn weld(&mut self, eps: f32, only: Option<&HashSet<u32>>) -> usize {
        let eps = eps.max(1e-7);
        let inv = 1.0 / eps;
        let mut grid: HashMap<(i32, i32, i32), Vec<u32>> = HashMap::new();
        let mut remap: Vec<u32> = (0..self.verts.len() as u32).collect();
        let mut merged = 0;
        for i in 0..self.verts.len() {
            if let Some(set) = only {
                if !set.contains(&(i as u32)) {
                    continue;
                }
            }
            let p = self.verts[i];
            let k = ((p.x * inv).floor() as i32, (p.y * inv).floor() as i32, (p.z * inv).floor() as i32);
            let mut found = None;
            'search: for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(list) = grid.get(&(k.0 + dx, k.1 + dy, k.2 + dz)) {
                            for &r in list {
                                if self.verts[r as usize].distance(p) <= eps {
                                    found = Some(r);
                                    break 'search;
                                }
                            }
                        }
                    }
                }
            }
            match found {
                Some(r) => {
                    remap[i] = r;
                    merged += 1;
                }
                None => grid.entry(k).or_default().push(i as u32),
            }
        }
        if merged > 0 {
            for f in &mut self.faces {
                for i in &mut f.v {
                    *i = remap[*i as usize];
                }
            }
            self.cleanup_faces();
            self.compact();
        }
        merged
    }

    /// Remove pares de faces coincidentes (mesmos vértices), típicas do interior
    /// de duas peças encostadas. Retorna quantas faces saíram.
    pub fn remove_internal_faces(&mut self) -> usize {
        let mut groups: HashMap<Vec<u32>, Vec<usize>> = HashMap::new();
        for (i, f) in self.faces.iter().enumerate() {
            let mut k = f.v.clone();
            k.sort_unstable();
            groups.entry(k).or_default().push(i);
        }
        let mut kill: HashSet<usize> = HashSet::new();
        for g in groups.values() {
            if g.len() >= 2 {
                kill.extend(g.iter().copied());
            }
        }
        let n = kill.len();
        if n > 0 {
            let mut i = 0;
            self.faces.retain(|_| {
                let keep = !kill.contains(&i);
                i += 1;
                keep
            });
            self.compact();
        }
        n
    }

    pub fn merge_verts(&mut self, set: &[u32], at: Vec3) {
        if set.len() < 2 {
            return;
        }
        let target = set[0];
        self.verts[target as usize] = at;
        let s: HashSet<u32> = set.iter().copied().collect();
        for f in &mut self.faces {
            for i in &mut f.v {
                if s.contains(i) {
                    *i = target;
                }
            }
        }
        self.cleanup_faces();
        self.compact();
    }

    /// Extruda um grupo de faces. Retorna (faces do topo, faces laterais novas).
    pub fn extrude(&mut self, faces: &[usize], offset: Vec3) -> (Vec<usize>, Vec<usize>) {
        let fset: HashSet<usize> = faces.iter().copied().filter(|f| *f < self.faces.len()).collect();
        let mut directed: HashSet<(u32, u32)> = HashSet::new();
        for &fi in &fset {
            let f = &self.faces[fi];
            let n = f.v.len();
            for i in 0..n {
                directed.insert((f.v[i], f.v[(i + 1) % n]));
            }
        }
        let mut dup: HashMap<u32, u32> = HashMap::new();
        let mut order: Vec<usize> = fset.iter().copied().collect();
        order.sort_unstable();
        for &fi in &order {
            for k in 0..self.faces[fi].v.len() {
                let vi = self.faces[fi].v[k];
                if !dup.contains_key(&vi) {
                    let ni = self.verts.len() as u32;
                    self.verts.push(self.verts[vi as usize] + offset);
                    dup.insert(vi, ni);
                }
            }
        }
        let mut sides = Vec::new();
        let mut boundary: Vec<(u32, u32)> = directed.iter().copied().filter(|(a, b)| !directed.contains(&(*b, *a))).collect();
        boundary.sort_unstable();
        for (a, b) in boundary {
            sides.push(self.faces.len());
            self.faces.push(Face::new(vec![a, b, dup[&b], dup[&a]]));
        }
        for &fi in &order {
            for i in &mut self.faces[fi].v {
                *i = dup[&*i];
            }
        }
        (order, sides)
    }

    /// Extruda arestas soltas (de borda) continuando a superfície vizinha.
    /// Retorna (faces novas, arestas novas na ponta).
    pub fn extrude_edges(&mut self, edges: &[(u32, u32)], dist: f32) -> (Vec<usize>, Vec<(u32, u32)>) {
        let mut directed: HashMap<(u32, u32), usize> = HashMap::new();
        for (fi, f) in self.faces.iter().enumerate() {
            let n = f.v.len();
            for i in 0..n {
                directed.insert((f.v[i], f.v[(i + 1) % n]), fi);
            }
        }
        let mut list: Vec<(u32, u32, Vec3)> = Vec::new();
        let mut push: HashMap<u32, Vec3> = HashMap::new();
        for &(a, b) in edges {
            if a as usize >= self.verts.len() || b as usize >= self.verts.len() || a == b {
                continue;
            }
            // (x -> y) no sentido em que a face vizinha percorre a aresta.
            let (x, y, face) = match (directed.get(&(a, b)), directed.get(&(b, a))) {
                (Some(f), _) => (a, b, Some(*f)),
                (None, Some(f)) => (b, a, Some(*f)),
                _ => (a, b, None),
            };
            let (px, py) = (self.verts[x as usize], self.verts[y as usize]);
            let dir = match face {
                Some(f) => {
                    let e = (py - px).normalize_or_zero();
                    let d = (px + py) * 0.5 - self.face_center(f);
                    (d - e * d.dot(e)).normalize_or_zero()
                }
                None => Vec3::Y,
            };
            *push.entry(x).or_insert(Vec3::ZERO) += dir;
            *push.entry(y).or_insert(Vec3::ZERO) += dir;
            list.push((x, y, dir));
        }
        let mut dup: HashMap<u32, u32> = HashMap::new();
        let mut keys: Vec<u32> = push.keys().copied().collect();
        keys.sort_unstable();
        for v in keys {
            let d = push[&v].normalize_or_zero();
            dup.insert(v, self.verts.len() as u32);
            self.verts.push(self.verts[v as usize] + d * dist);
        }
        let mut faces = Vec::new();
        let mut tips = Vec::new();
        for (x, y, _) in list {
            faces.push(self.faces.len());
            self.faces.push(Face::new(vec![y, x, dup[&x], dup[&y]]));
            tips.push(edge_key(dup[&x], dup[&y]));
        }
        (faces, tips)
    }

    /// Inset individual por face. As faces novas reaproveitam a mesma região de textura.
    pub fn inset(&mut self, faces: &[usize], t: f32) -> Vec<usize> {
        let mut created = Vec::new();
        for &fi in faces {
            if fi >= self.faces.len() {
                continue;
            }
            let face = self.faces[fi].clone();
            let n = face.v.len();
            let c = self.face_center(fi);
            let uvc = face.uv.iter().copied().sum::<Vec2>() / n as f32;
            let base = self.verts.len() as u32;
            let mut inner_uv = Vec::with_capacity(n);
            for i in 0..n {
                let p = self.verts[face.v[i] as usize];
                self.verts.push(p.lerp(c, t));
                inner_uv.push(face.uv[i].lerp(uvc, t));
            }
            for i in 0..n {
                let j = (i + 1) % n;
                created.push(self.faces.len());
                self.faces.push(Face {
                    v: vec![face.v[i], face.v[j], base + j as u32, base + i as u32],
                    uv: vec![face.uv[i], face.uv[j], inner_uv[j], inner_uv[i]],
                });
            }
            self.faces[fi].v = (0..n as u32).map(|i| base + i).collect();
            self.faces[fi].uv = inner_uv;
        }
        created
    }

    /// Insere um vértice no meio de cada aresta dada, em todas as faces que a usam.
    pub fn split_edges(&mut self, edges: &[(u32, u32)]) -> Vec<u32> {
        let mut mids: HashMap<(u32, u32), u32> = HashMap::new();
        for &(a, b) in edges {
            let k = edge_key(a, b);
            if a as usize >= self.verts.len() || b as usize >= self.verts.len() || mids.contains_key(&k) {
                continue;
            }
            let m = self.verts.len() as u32;
            self.verts.push((self.verts[a as usize] + self.verts[b as usize]) * 0.5);
            mids.insert(k, m);
        }
        self.insert_mids(&mids, None);
        let mut out: Vec<u32> = mids.values().copied().collect();
        out.sort_unstable();
        out
    }

    fn insert_mids(&mut self, mids: &HashMap<(u32, u32), u32>, skip: Option<&HashSet<usize>>) {
        for (fi, f) in self.faces.iter_mut().enumerate() {
            if skip.map_or(false, |s| s.contains(&fi)) {
                continue;
            }
            let mut i = 0;
            while i < f.v.len() {
                let j = (i + 1) % f.v.len();
                if let Some(&m) = mids.get(&edge_key(f.v[i], f.v[j])) {
                    let uv = (f.uv[i] + f.uv[j]) * 0.5;
                    f.v.insert(i + 1, m);
                    f.uv.insert(i + 1, uv);
                    i += 2;
                } else {
                    i += 1;
                }
            }
        }
    }

    /// Subdivide faces em quads a partir do centro. Mantém a malha fechada
    /// inserindo os pontos médios também nas faces vizinhas.
    pub fn subdivide(&mut self, faces: &[usize]) -> Vec<usize> {
        let fset: HashSet<usize> = faces.iter().copied().filter(|f| *f < self.faces.len()).collect();
        let mut order: Vec<usize> = fset.iter().copied().collect();
        order.sort_unstable();
        let mut mids: HashMap<(u32, u32), u32> = HashMap::new();
        for &fi in &order {
            let n = self.faces[fi].v.len();
            for i in 0..n {
                let a = self.faces[fi].v[i];
                let b = self.faces[fi].v[(i + 1) % n];
                let k = edge_key(a, b);
                if !mids.contains_key(&k) {
                    let m = self.verts.len() as u32;
                    self.verts.push((self.verts[a as usize] + self.verts[b as usize]) * 0.5);
                    mids.insert(k, m);
                }
            }
        }
        let mut result = Vec::new();
        for &fi in &order {
            let face = self.faces[fi].clone();
            let n = face.v.len();
            let c = self.verts.len() as u32;
            self.verts.push(self.face_center(fi));
            let uvc = face.uv.iter().copied().sum::<Vec2>() / n as f32;
            for i in 0..n {
                let prev = (i + n - 1) % n;
                let next = (i + 1) % n;
                let m_next = mids[&edge_key(face.v[i], face.v[next])];
                let m_prev = mids[&edge_key(face.v[prev], face.v[i])];
                let nf = Face {
                    v: vec![face.v[i], m_next, c, m_prev],
                    uv: vec![face.uv[i], (face.uv[i] + face.uv[next]) * 0.5, uvc, (face.uv[prev] + face.uv[i]) * 0.5],
                };
                if i == 0 {
                    self.faces[fi] = nf;
                    result.push(fi);
                } else {
                    result.push(self.faces.len());
                    self.faces.push(nf);
                }
            }
        }
        let skip: HashSet<usize> = result.iter().copied().collect();
        self.insert_mids(&mids, Some(&skip));
        result
    }

    pub fn flip(&mut self, faces: &[usize]) {
        for &fi in faces {
            if let Some(f) = self.faces.get_mut(fi) {
                f.v.reverse();
                f.uv.reverse();
            }
        }
    }

    pub fn triangulate(&mut self, faces: &[usize]) -> Vec<usize> {
        let mut out = Vec::new();
        for &fi in faces {
            if fi >= self.faces.len() {
                continue;
            }
            let face = self.faces[fi].clone();
            let n = face.v.len();
            out.push(fi);
            if n <= 3 {
                continue;
            }
            self.faces[fi] = Face { v: vec![face.v[0], face.v[1], face.v[2]], uv: vec![face.uv[0], face.uv[1], face.uv[2]] };
            for i in 2..n - 1 {
                out.push(self.faces.len());
                self.faces.push(Face {
                    v: vec![face.v[0], face.v[i], face.v[i + 1]],
                    uv: vec![face.uv[0], face.uv[i], face.uv[i + 1]],
                });
            }
        }
        out
    }

    pub fn delete_faces(&mut self, faces: &HashSet<usize>) {
        let mut i = 0;
        self.faces.retain(|_| {
            let keep = !faces.contains(&i);
            i += 1;
            keep
        });
        self.compact();
    }

    pub fn delete_verts(&mut self, verts: &HashSet<u32>) {
        self.faces.retain(|f| !f.v.iter().any(|v| verts.contains(v)));
        self.compact();
    }

    pub fn delete_edges(&mut self, edges: &HashSet<(u32, u32)>) {
        self.faces.retain(|f| {
            let n = f.v.len();
            !(0..n).any(|i| edges.contains(&edge_key(f.v[i], f.v[(i + 1) % n])))
        });
        self.compact();
    }

    /// Corta uma face ligando dois vértices dela. Retorna true se cortou.
    pub fn connect_verts(&mut self, a: u32, b: u32) -> bool {
        for fi in 0..self.faces.len() {
            let f = &self.faces[fi];
            let n = f.v.len();
            let (Some(ia), Some(ib)) = (f.v.iter().position(|x| *x == a), f.v.iter().position(|x| *x == b)) else {
                continue;
            };
            let d = (ia as i32 - ib as i32).unsigned_abs() as usize;
            if d < 2 || d > n - 2 {
                continue;
            }
            let f = f.clone();
            let walk = |from: usize, to: usize| -> Face {
                let mut v = Vec::new();
                let mut uv = Vec::new();
                let mut i = from;
                loop {
                    v.push(f.v[i]);
                    uv.push(f.uv[i]);
                    if i == to {
                        break;
                    }
                    i = (i + 1) % n;
                }
                Face { v, uv }
            };
            let f1 = walk(ia, ib);
            let f2 = walk(ib, ia);
            self.faces[fi] = f1;
            self.faces.push(f2);
            return true;
        }
        false
    }

    /// Cria uma face a partir de vértices soltos (ordena em volta do centro).
    pub fn make_face(&mut self, verts: &[u32]) -> Option<usize> {
        let mut vs: Vec<u32> = verts.to_vec();
        vs.sort_unstable();
        vs.dedup();
        if vs.len() < 3 {
            return None;
        }
        let pts: Vec<Vec3> = vs.iter().map(|i| self.verts[*i as usize]).collect();
        let c = pts.iter().copied().sum::<Vec3>() / pts.len() as f32;
        let mut n = Vec3::ZERO;
        for i in 0..pts.len() {
            for j in i + 1..pts.len() {
                let cr = (pts[i] - c).cross(pts[j] - c);
                if cr.length_squared() > n.length_squared() {
                    n = cr;
                }
            }
        }
        let n = n.normalize_or_zero();
        if n == Vec3::ZERO {
            return None;
        }
        let ax = (pts[0] - c).reject_from(n).normalize_or_zero();
        let ay = n.cross(ax);
        let mut order: Vec<(f32, u32)> = vs.iter().zip(&pts).map(|(i, p)| ((*p - c).dot(ay).atan2((*p - c).dot(ax)), *i)).collect();
        order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        let mut loopv: Vec<u32> = order.iter().map(|o| o.1).collect();
        // Orientação: arestas compartilhadas devem correr em sentido oposto ao do vizinho.
        let mut directed: HashSet<(u32, u32)> = HashSet::new();
        for f in &self.faces {
            let k = f.v.len();
            for i in 0..k {
                directed.insert((f.v[i], f.v[(i + 1) % k]));
            }
        }
        let k = loopv.len();
        let (mut same, mut opp) = (0, 0);
        for i in 0..k {
            let e = (loopv[i], loopv[(i + 1) % k]);
            if directed.contains(&e) {
                same += 1;
            }
            if directed.contains(&(e.1, e.0)) {
                opp += 1;
            }
        }
        let flip = if same != opp {
            same > opp
        } else if let Some((lo, hi)) = self.bounds() {
            n.dot(c - (lo + hi) * 0.5) < 0.0
        } else {
            false
        };
        if flip {
            loopv.reverse();
        }
        self.faces.push(Face::new(loopv));
        Some(self.faces.len() - 1)
    }

    /// Ponto 3D da face que corresponde a uma posição na textura (em pixels).
    pub fn uv_to_pos(&self, fi: usize, uv: Vec2) -> Option<Vec3> {
        let f = self.faces.get(fi)?;
        let mut best: Option<(f32, Vec3)> = None;
        for k in 1..f.v.len().saturating_sub(1) {
            let (e1, e2) = (f.uv[k] - f.uv[0], f.uv[k + 1] - f.uv[0]);
            let det = e1.x * e2.y - e1.y * e2.x;
            if det.abs() < 1e-8 {
                continue;
            }
            let d = uv - f.uv[0];
            let s = (d.x * e2.y - d.y * e2.x) / det;
            let t = (e1.x * d.y - e1.y * d.x) / det;
            // Quanto o ponto está fora do triângulo (0 = dentro).
            let out = (-s).max(-t).max(s + t - 1.0).max(0.0);
            let (p0, p1, p2) = (self.verts[f.v[0] as usize], self.verts[f.v[k] as usize], self.verts[f.v[k + 1] as usize]);
            let pos = p0 + (p1 - p0) * s + (p2 - p0) * t;
            if best.map_or(true, |b| out < b.0) {
                best = Some((out, pos));
            }
        }
        best.filter(|b| b.0 < 0.05).map(|b| b.1)
    }

    /// É um sólido fechado? Aceita junções em T (comuns depois de booleanas):
    /// toda aresta sem par exato precisa ter outra aresta oposta, colinear, por cima.
    pub fn is_solid(&self) -> bool {
        let mut directed: HashSet<(u32, u32)> = HashSet::new();
        for f in &self.faces {
            let n = f.v.len();
            for i in 0..n {
                directed.insert((f.v[i], f.v[(i + 1) % n]));
            }
        }
        if directed.is_empty() || self.volume() <= 1e-6 {
            return false;
        }
        let open: Vec<(Vec3, Vec3)> =
            directed.iter().filter(|(a, b)| !directed.contains(&(*b, *a))).map(|(a, b)| (self.verts[*a as usize], self.verts[*b as usize])).collect();
        open.iter().all(|&(a, b)| {
            let d = b - a;
            let len = d.length();
            if len < 1e-9 {
                return true;
            }
            let dir = d / len;
            open.iter().any(|&(c, e)| {
                let od = (e - c).normalize_or_zero();
                if od.dot(dir) > -0.999 {
                    return false;
                }
                let off = |p: Vec3| ((p - a) - dir * (p - a).dot(dir)).length();
                if off(c) > 1e-3 || off(e) > 1e-3 {
                    return false;
                }
                let (t0, t1) = ((c - a).dot(dir), (e - a).dot(dir));
                t0.max(t1) > 1e-4 && t0.min(t1) < len - 1e-4
            })
        })
    }

    /// Tenta fundir a face `fj` na face `fi` pela aresta `i` de `fi` (e pelas arestas
    /// vizinhas que as duas também compartilham). Só funde se forem coplanares, o
    /// resultado for convexo e, com `check_uv`, a textura continuar igual.
    fn try_merge(&self, fi: usize, i: usize, fj: usize, uses: &[u32], check_uv: bool) -> Option<Face> {
        let (f, g) = (&self.faces[fi], &self.faces[fj]);
        let (n, m) = (f.v.len(), g.v.len());
        let (a, b) = (f.v[i], f.v[(i + 1) % n]);
        let j = (0..m).find(|&j| g.v[j] == b && g.v[(j + 1) % m] == a)?;
        // A emenda pode ter vários segmentos seguidos: estende para os dois lados.
        let max_len = n.min(m).checked_sub(2).filter(|l| *l >= 1)?;
        let (mut fwd, mut back) = (0usize, 0usize);
        while 1 + fwd + back < max_len && f.v[(i + 2 + fwd) % n] == g.v[(j + m - 1 - fwd) % m] {
            fwd += 1;
        }
        while 1 + fwd + back < max_len && f.v[(i + n - 1 - back) % n] == g.v[(j + 2 + back) % m] {
            back += 1;
        }
        let len = 1 + fwd + back;
        let s = (i + n - back) % n; // início da emenda em f
        let e = (i + 1 + fwd) % n; // fim da emenda em f
        let gs = (j + 1 + back) % m; // onde o início da emenda aparece em g
        let chain: Vec<u32> = (0..=len).map(|k| f.v[(s + k) % n]).collect();
        // Vértices do meio da emenda somem: só pode se ninguém mais precisar deles.
        if chain[1..len].iter().any(|v| uses[*v as usize] != 2) {
            return None;
        }
        if g.v.iter().any(|x| !chain.contains(x) && f.v.contains(x)) {
            return None;
        }
        let nf = self.face_normal(fi);
        if nf.dot(self.face_normal(fj)) < 1.0 - 1e-5 {
            return None;
        }
        let pa = self.verts[a as usize];
        if g.v.iter().any(|&x| (self.verts[x as usize] - pa).dot(nf).abs() > 1e-4) {
            return None;
        }
        if check_uv {
            if (0..=len).any(|k| (f.uv[(s + k) % n] - g.uv[(gs + m - k) % m]).length() > 0.02) {
                return None;
            }
            // As duas faces precisam usar o mesmo mapeamento (afim) de textura.
            let x = (self.verts[b as usize] - pa).normalize_or_zero();
            let y = nf.cross(x);
            let local = |v: u32| {
                let d = self.verts[v as usize] - pa;
                Vec2::new(d.dot(x), d.dot(y))
            };
            let loc: Vec<Vec2> = f.v.iter().map(|v| local(*v)).collect();
            let (c0, c1) = fit_linear(&loc, &f.uv)?;
            let lm = loc.iter().copied().sum::<Vec2>() / n as f32;
            let um = f.uv.iter().copied().sum::<Vec2>() / n as f32;
            let map = |l: Vec2| um + c0 * (l.x - lm.x) + c1 * (l.y - lm.y);
            if f.v.iter().zip(&f.uv).chain(g.v.iter().zip(&g.uv)).any(|(v, uv)| (map(local(*v)) - *uv).length() > 0.05) {
                return None;
            }
        }
        let total = n + m - 2 * len;
        let mut v = Vec::with_capacity(total);
        let mut uv = Vec::with_capacity(total);
        for t in 0..=(n - len) {
            let k = (e + t) % n;
            v.push(f.v[k]);
            uv.push(f.uv[k]);
        }
        for t in 1..(m - len) {
            let k = (gs + t) % m;
            v.push(g.v[k]);
            uv.push(g.uv[k]);
        }
        let (end_a, end_b) = (chain[0], chain[len]);
        let len = v.len();
        let mut out = Face { v: Vec::with_capacity(len), uv: Vec::with_capacity(len) };
        for k in 0..len {
            let prev = self.verts[v[(k + len - 1) % len] as usize];
            let cur = self.verts[v[k] as usize];
            let next = self.verts[v[(k + 1) % len] as usize];
            let (e0, e1) = (cur - prev, next - cur);
            let c = e0.cross(e1).dot(nf);
            let tol = 1e-5 * (e0.length() * e1.length()).max(1e-9);
            if c < -tol {
                return None;
            }
            if c <= tol {
                if e0.dot(e1) < 0.0 {
                    return None;
                }
                // Vértice no meio de uma reta: sai, a não ser que outra face precise dele.
                let own = if v[k] == end_a || v[k] == end_b { 2 } else { 1 };
                if uses[v[k] as usize] <= own {
                    continue;
                }
            }
            out.v.push(v[k]);
            out.uv.push(uv[k]);
        }
        (out.v.len() >= 3).then_some(out)
    }

    /// Remove vértices que ficaram no meio de uma reta em todas as faces que os usam
    /// (sem mudar forma nem textura). `skip_uv[face]` dispensa a checagem de textura.
    fn dissolve_collinear(&mut self, skip_uv: &[bool]) -> usize {
        let mut by_vert: Vec<Vec<usize>> = vec![Vec::new(); self.verts.len()];
        for (fi, f) in self.faces.iter().enumerate() {
            for v in &f.v {
                by_vert[*v as usize].push(fi);
            }
        }
        let mut removed = 0;
        for v in 0..self.verts.len() as u32 {
            let fs = &by_vert[v as usize];
            if fs.is_empty() {
                continue;
            }
            let ok = fs.iter().all(|&fi| {
                let f = &self.faces[fi];
                let n = f.v.len();
                if n <= 3 || f.v.iter().filter(|x| **x == v).count() != 1 {
                    return false;
                }
                let k = f.v.iter().position(|x| *x == v).unwrap();
                let (kp, kn) = ((k + n - 1) % n, (k + 1) % n);
                let (e0, e1) = (self.verts[v as usize] - self.verts[f.v[kp] as usize], self.verts[f.v[kn] as usize] - self.verts[v as usize]);
                let (l0, l1) = (e0.length(), e1.length());
                if l0 * l1 < 1e-12 || e0.dot(e1) <= 0.0 || e0.cross(e1).length() > 1e-5 * l0 * l1 {
                    return false;
                }
                skip_uv.get(fi).copied().unwrap_or(false) || (f.uv[kp].lerp(f.uv[kn], l0 / (l0 + l1)) - f.uv[k]).length() < 0.03
            });
            if ok {
                for &fi in fs {
                    let f = &mut self.faces[fi];
                    if let Some(k) = f.v.iter().position(|x| *x == v) {
                        f.v.remove(k);
                        f.uv.remove(k);
                    }
                }
                removed += 1;
            }
        }
        removed
    }

    /// Funde faces vizinhas coplanares que compartilham a mesma textura contínua.
    /// Retorna quantas faces foram eliminadas.
    pub fn merge_coplanar(&mut self) -> usize {
        let before = self.faces.len();
        self.merge_groups(true);
        before - self.faces.len()
    }

    /// Funde faces vizinhas coplanares cujo contorno unido continua convexo.
    /// Com `check_uv`, só funde quando a textura é contínua entre as duas; sem ele,
    /// funde pela geometria e quem chama precisa refazer a UV das faces fundidas.
    /// Devolve, para cada face resultante, os índices das faces originais que a formaram.
    pub fn merge_groups(&mut self, check_uv: bool) -> Vec<Vec<usize>> {
        let mut groups: Vec<Vec<usize>> = (0..self.faces.len()).map(|i| vec![i]).collect();
        let mut merged = false;
        loop {
            let mut uses = vec![0u32; self.verts.len()];
            let mut directed: HashMap<(u32, u32), usize> = HashMap::new();
            for (fi, f) in self.faces.iter().enumerate() {
                let n = f.v.len();
                for i in 0..n {
                    uses[f.v[i] as usize] += 1;
                    directed.insert((f.v[i], f.v[(i + 1) % n]), fi);
                }
            }
            let mut any = false;
            // `removed`: face absorvida por outra. `touched`: mudou nesta passada,
            // então os índices de aresta do mapa não valem mais para ela.
            let mut removed = vec![false; self.faces.len()];
            let mut touched = vec![false; self.faces.len()];
            for fi in 0..self.faces.len() {
                if removed[fi] || touched[fi] {
                    continue;
                }
                let n = self.faces[fi].v.len();
                for i in 0..n {
                    let (a, b) = (self.faces[fi].v[i], self.faces[fi].v[(i + 1) % n]);
                    let Some(&fj) = directed.get(&(b, a)) else { continue };
                    if fj == fi || removed[fj] || touched[fj] {
                        continue;
                    }
                    if let Some(face) = self.try_merge(fi, i, fj, &uses, check_uv) {
                        self.faces[fi] = face;
                        let other = std::mem::take(&mut groups[fj]);
                        groups[fi].extend(other);
                        removed[fj] = true;
                        touched[fi] = true;
                        any = true;
                        break;
                    }
                }
            }
            if !any {
                break;
            }
            merged = true;
            let mut k = 0;
            self.faces.retain(|_| {
                let keep = !removed[k];
                k += 1;
                keep
            });
            let mut k = 0;
            groups.retain(|_| {
                let keep = !removed[k];
                k += 1;
                keep
            });
        }
        let skip: Vec<bool> = groups.iter().map(|g| !check_uv && g.len() > 1).collect();
        if self.dissolve_collinear(&skip) > 0 || merged {
            self.compact();
        }
        groups
    }

    /// Toda aresta é compartilhada por exatamente duas faces em sentidos opostos?
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_closed(&self) -> bool {
        let mut directed: HashMap<(u32, u32), i32> = HashMap::new();
        for f in &self.faces {
            let n = f.v.len();
            for i in 0..n {
                *directed.entry((f.v[i], f.v[(i + 1) % n])).or_insert(0) += 1;
            }
        }
        !directed.is_empty() && directed.iter().all(|(&(a, b), &c)| c == 1 && directed.get(&(b, a)) == Some(&1))
    }

    pub fn volume(&self) -> f32 {
        let mut vol = 0.0;
        for f in &self.faces {
            let p0 = self.verts[f.v[0] as usize];
            for i in 1..f.v.len() - 1 {
                let p1 = self.verts[f.v[i] as usize];
                let p2 = self.verts[f.v[i + 1] as usize];
                vol += p0.dot(p1.cross(p2)) / 6.0;
            }
        }
        vol
    }
}
