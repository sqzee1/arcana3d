//! Operações booleanas (unir, subtrair, interseção) por árvore BSP.
//! As UVs acompanham os cortes, então a pintura sobrevive à operação, e os
//! pedaços de uma mesma face são reunidos de volta para manter o resultado low poly.

use crate::mesh::{Face, Mesh};
use glam::{DVec2, DVec3, Vec2, Vec3};

const EPS: f64 = 1e-5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoolOp {
    Union,
    Subtract,
    Intersect,
}

#[derive(Clone, Copy)]
struct Vert {
    p: DVec3,
    uv: DVec2,
}

#[derive(Clone, Copy)]
struct Plane {
    n: DVec3,
    w: f64,
}

#[derive(Clone)]
struct Poly {
    v: Vec<Vert>,
    plane: Plane,
}

impl Poly {
    fn new(v: Vec<Vert>) -> Option<Poly> {
        let mut n = DVec3::ZERO;
        for i in 0..v.len() {
            let a = v[i].p;
            let b = v[(i + 1) % v.len()].p;
            n += DVec3::new((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y));
        }
        if n.length() < 1e-12 {
            return None;
        }
        let n = n.normalize();
        let w = v.iter().map(|x| n.dot(x.p)).sum::<f64>() / v.len() as f64;
        Some(Poly { v, plane: Plane { n, w } })
    }

    fn flip(&mut self) {
        self.v.reverse();
        self.plane.n = -self.plane.n;
        self.plane.w = -self.plane.w;
    }

    fn area(&self) -> f64 {
        let mut a = DVec3::ZERO;
        for i in 1..self.v.len().saturating_sub(1) {
            a += (self.v[i].p - self.v[0].p).cross(self.v[i + 1].p - self.v[0].p);
        }
        a.length() * 0.5
    }
}

const COPLANAR: u8 = 0;
const FRONT: u8 = 1;
const BACK: u8 = 2;
const SPANNING: u8 = 3;

fn split(plane: &Plane, poly: Poly, cf: &mut Vec<Poly>, cb: &mut Vec<Poly>, f: &mut Vec<Poly>, b: &mut Vec<Poly>) {
    let mut ptype = 0u8;
    let types: Vec<u8> = poly
        .v
        .iter()
        .map(|v| {
            let t = plane.n.dot(v.p) - plane.w;
            let ty = if t < -EPS {
                BACK
            } else if t > EPS {
                FRONT
            } else {
                COPLANAR
            };
            ptype |= ty;
            ty
        })
        .collect();
    match ptype {
        COPLANAR => {
            if plane.n.dot(poly.plane.n) > 0.0 {
                cf.push(poly)
            } else {
                cb.push(poly)
            }
        }
        FRONT => f.push(poly),
        BACK => b.push(poly),
        _ => {
            let mut fv = Vec::new();
            let mut bv = Vec::new();
            let n = poly.v.len();
            for i in 0..n {
                let j = (i + 1) % n;
                let (ti, tj) = (types[i], types[j]);
                let (vi, vj) = (poly.v[i], poly.v[j]);
                if ti != BACK {
                    fv.push(vi);
                }
                if ti != FRONT {
                    bv.push(vi);
                }
                if (ti | tj) == SPANNING {
                    let t = (plane.w - plane.n.dot(vi.p)) / plane.n.dot(vj.p - vi.p);
                    let v = Vert { p: vi.p.lerp(vj.p, t), uv: vi.uv.lerp(vj.uv, t) };
                    fv.push(v);
                    bv.push(v);
                }
            }
            if fv.len() >= 3 {
                f.push(Poly { v: fv, plane: poly.plane });
            }
            if bv.len() >= 3 {
                b.push(Poly { v: bv, plane: poly.plane });
            }
        }
    }
}

#[derive(Default)]
struct Node {
    plane: Option<Plane>,
    front: Option<Box<Node>>,
    back: Option<Box<Node>>,
}

impl Node {
    fn build(polys: Vec<Poly>) -> Node {
        let mut node = Node::default();
        if polys.is_empty() {
            return node;
        }
        let plane = polys[0].plane;
        node.plane = Some(plane);
        let (mut cf, mut cb, mut f, mut b) = (vec![], vec![], vec![], vec![]);
        for p in polys {
            split(&plane, p, &mut cf, &mut cb, &mut f, &mut b);
        }
        if !f.is_empty() {
            node.front = Some(Box::new(Node::build(f)));
        }
        if !b.is_empty() {
            node.back = Some(Box::new(Node::build(b)));
        }
        node
    }

    fn invert(&mut self) {
        if let Some(p) = &mut self.plane {
            p.n = -p.n;
            p.w = -p.w;
        }
        if let Some(f) = &mut self.front {
            f.invert();
        }
        if let Some(b) = &mut self.back {
            b.invert();
        }
        std::mem::swap(&mut self.front, &mut self.back);
    }

    /// Remove as partes dos polígonos que caem dentro do sólido desta árvore.
    fn clip(&self, polys: Vec<Poly>) -> Vec<Poly> {
        let Some(plane) = &self.plane else {
            return polys;
        };
        let (mut cf, mut cb, mut f, mut b) = (vec![], vec![], vec![], vec![]);
        for p in polys {
            split(plane, p, &mut cf, &mut cb, &mut f, &mut b);
        }
        f.append(&mut cf);
        b.append(&mut cb);
        let mut f = match &self.front {
            Some(n) => n.clip(f),
            None => f,
        };
        let b = match &self.back {
            Some(n) => n.clip(b),
            None => vec![],
        };
        f.extend(b);
        f
    }
}

/// Tenta colar de volta fragmentos convexos que vieram da mesma face.
fn merge_fragments(mut frags: Vec<Poly>) -> Vec<Poly> {
    let close = |a: DVec3, b: DVec3| a.distance_squared(b) < 1e-12;
    loop {
        let mut merged = None;
        'outer: for i in 0..frags.len() {
            for j in i + 1..frags.len() {
                let (a, b) = (&frags[i], &frags[j]);
                let (na, nb) = (a.v.len(), b.v.len());
                for k in 0..na {
                    let (a0, a1) = (a.v[k].p, a.v[(k + 1) % na].p);
                    for m in 0..nb {
                        let (b0, b1) = (b.v[m].p, b.v[(m + 1) % nb].p);
                        if close(a0, b1) && close(a1, b0) {
                            // a: ... a0 [aresta] a1 ...   b: ... b0(=a1) [aresta] b1(=a0) ...
                            let mut v = Vec::with_capacity(na + nb - 2);
                            for s in 0..na {
                                v.push(a.v[(k + 1 + s) % na]);
                            }
                            for s in 0..nb - 2 {
                                v.push(b.v[(m + 2 + s) % nb]);
                            }
                            if let Some(v) = simplify_convex(v, a.plane.n) {
                                merged = Some((i, j, Poly { v, plane: a.plane }));
                                break 'outer;
                            }
                        }
                    }
                }
            }
        }
        match merged {
            Some((i, j, p)) => {
                frags.remove(j);
                frags[i] = p;
            }
            None => return frags,
        }
    }
}

/// Remove vértices colineares e devolve None se o contorno não for convexo.
fn simplify_convex(v: Vec<Vert>, n: DVec3) -> Option<Vec<Vert>> {
    let len = v.len();
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let prev = v[(i + len - 1) % len].p;
        let cur = v[i].p;
        let next = v[(i + 1) % len].p;
        let e0 = cur - prev;
        let e1 = next - cur;
        let c = e0.cross(e1).dot(n);
        let scale = e0.length() * e1.length();
        if c < -1e-7 * scale.max(1e-12) {
            return None;
        }
        if c > 1e-7 * scale.max(1e-12) {
            out.push(v[i]);
        }
    }
    if out.len() >= 3 {
        Some(out)
    } else {
        None
    }
}

type Bounds = (DVec3, DVec3);

fn bounds(polys: &[Poly]) -> Bounds {
    let mut lo = DVec3::splat(f64::MAX);
    let mut hi = DVec3::splat(f64::MIN);
    for p in polys {
        for v in &p.v {
            lo = lo.min(v.p);
            hi = hi.max(v.p);
        }
    }
    (lo, hi)
}

fn outside(p: &Poly, b: &Bounds) -> bool {
    let mut lo = DVec3::splat(f64::MAX);
    let mut hi = DVec3::splat(f64::MIN);
    for v in &p.v {
        lo = lo.min(v.p);
        hi = hi.max(v.p);
    }
    let m = 1e-4;
    lo.x > b.1.x + m || lo.y > b.1.y + m || lo.z > b.1.z + m || hi.x < b.0.x - m || hi.y < b.0.y - m || hi.z < b.0.z - m
}

/// Recorta uma lista de faces contra a árvore, evitando fragmentação desnecessária.
/// `other` é a caixa do sólido da árvore: faces totalmente fora dela nem entram na
/// árvore — são mantidas (`keep_outside`) ou descartadas direto.
fn clip_list(tree: &Node, input: Vec<Poly>, other: &Bounds, keep_outside: bool) -> Vec<Poly> {
    let mut out = Vec::new();
    for p in input {
        if outside(&p, other) {
            if keep_outside {
                out.push(p);
            }
            continue;
        }
        let area = p.area();
        let frags = tree.clip(vec![p.clone()]);
        if frags.is_empty() {
            continue;
        }
        let kept: f64 = frags.iter().map(|f| f.area()).sum();
        if (kept - area).abs() <= 1e-7 * area.max(1.0) + 1e-10 {
            out.push(p);
        } else {
            out.extend(merge_fragments(frags));
        }
    }
    out
}

fn flipped(mut v: Vec<Poly>) -> Vec<Poly> {
    for p in &mut v {
        p.flip();
    }
    v
}

fn to_polys(m: &Mesh) -> Vec<Poly> {
    let mut out = Vec::new();
    for (fi, f) in m.faces.iter().enumerate() {
        let vert = |i: usize| Vert { p: m.verts[f.v[i] as usize].as_dvec3(), uv: f.uv[i].as_dvec2() };
        let n = m.face_normal(fi);
        let c = m.face_center(fi);
        let planar = f.v.iter().all(|&i| (m.verts[i as usize] - c).dot(n).abs() < 1e-4);
        if planar {
            if let Some(p) = Poly::new((0..f.v.len()).map(vert).collect()) {
                out.push(p);
            }
        } else {
            for i in 1..f.v.len() - 1 {
                if let Some(p) = Poly::new(vec![vert(0), vert(i), vert(i + 1)]) {
                    out.push(p);
                }
            }
        }
    }
    out
}

fn to_mesh(polys: Vec<Poly>) -> Mesh {
    let mut m = Mesh::default();
    for p in polys {
        let base = m.verts.len() as u32;
        let n = p.v.len() as u32;
        let mut uv = Vec::with_capacity(p.v.len());
        for v in &p.v {
            m.verts.push(Vec3::new(v.p.x as f32, v.p.y as f32, v.p.z as f32));
            uv.push(Vec2::new(v.uv.x as f32, v.uv.y as f32));
        }
        m.faces.push(Face { v: (base..base + n).collect(), uv });
    }
    m.weld(1e-4, None);
    m
}

pub fn boolean(a: &Mesh, b: &Mesh, op: BoolOp) -> Mesh {
    let pa = to_polys(a);
    let pb = to_polys(b);
    let (ba, bb) = (bounds(&pa), bounds(&pb));
    let mut ta = Node::build(pa.clone());
    let mut tb = Node::build(pb.clone());
    let result = match op {
        BoolOp::Union => {
            let a1 = clip_list(&tb, pa, &bb, true);
            let b1 = clip_list(&ta, pb, &ba, true);
            let b2 = flipped(clip_list(&ta, flipped(b1), &ba, true));
            [a1, b2].concat()
        }
        BoolOp::Subtract => {
            ta.invert();
            let a1 = flipped(clip_list(&tb, flipped(pa), &bb, true));
            let b1 = clip_list(&ta, pb, &ba, false);
            let b2 = clip_list(&ta, flipped(b1), &ba, false);
            [a1, b2].concat()
        }
        BoolOp::Intersect => {
            ta.invert();
            tb.invert();
            let a1 = flipped(clip_list(&tb, flipped(pa), &bb, false));
            let b1 = clip_list(&ta, pb, &ba, false);
            let b2 = flipped(clip_list(&ta, flipped(b1), &ba, false));
            [a1, b2].concat()
        }
    };
    to_mesh(result)
}
