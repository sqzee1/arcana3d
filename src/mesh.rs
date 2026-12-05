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
