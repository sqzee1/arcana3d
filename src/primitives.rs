//! Basic shape generators. All centered on the origin; `size` is the full size.

use crate::mesh::{Face, Mesh};
use glam::Vec3;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prim {
    Cube,
    Plane,
    Wedge,
    Pyramid,
    Cylinder,
    Cone,
    Sphere,
    Torus,
    Stairs,
}

impl Prim {
    pub const ALL: [Prim; 9] =
        [Prim::Cube, Prim::Plane, Prim::Wedge, Prim::Pyramid, Prim::Cylinder, Prim::Cone, Prim::Sphere, Prim::Torus, Prim::Stairs];

    pub fn label(self) -> &'static str {
        match self {
            Prim::Cube => tr!("Cube", "Cubo"),
            Prim::Plane => tr!("Plane", "Plano"),
            Prim::Wedge => tr!("Wedge", "Rampa"),
            Prim::Pyramid => tr!("Pyramid", "Pirâmide"),
            Prim::Cylinder => tr!("Cylinder", "Cilindro"),
            Prim::Cone => tr!("Cone", "Cone"),
            Prim::Sphere => tr!("Sphere", "Esfera"),
            Prim::Torus => tr!("Torus (ring)", "Toro (anel)"),
            Prim::Stairs => tr!("Stairs", "Escada"),
        }
    }

    pub fn uses_sides(self) -> bool {
        matches!(self, Prim::Cylinder | Prim::Cone | Prim::Sphere | Prim::Torus | Prim::Stairs)
    }
}

fn finish(mut m: Mesh) -> Mesh {
    if m.volume() < 0.0 {
        let all: Vec<usize> = (0..m.faces.len()).collect();
        m.flip(&all);
    }
    m
}

fn quad(m: &mut Mesh, a: u32, b: u32, c: u32, d: u32) {
    m.faces.push(Face::new(vec![a, b, c, d]));
}

pub fn build(p: Prim, size: Vec3, sides: u32) -> Mesh {
    let sides = sides.clamp(3, 64);
    match p {
        Prim::Cube => cube(size),
        Prim::Plane => plane(size),
        Prim::Wedge => wedge(size),
        Prim::Pyramid => pyramid(size),
        Prim::Cylinder => cylinder(size, sides),
        Prim::Cone => cone(size, sides),
        Prim::Sphere => sphere(size, sides, (sides / 2).max(2)),
        Prim::Torus => torus(size, sides, (sides / 2).max(3)),
        Prim::Stairs => stairs(size, sides.min(32)),
    }
}

pub fn cube(size: Vec3) -> Mesh {
    let h = size * 0.5;
    let mut m = Mesh::default();
    for i in 0..8 {
        m.verts.push(Vec3::new(
            if i & 1 != 0 { h.x } else { -h.x },
            if i & 2 != 0 { h.y } else { -h.y },
            if i & 4 != 0 { h.z } else { -h.z },
        ));
    }
    quad(&mut m, 4, 5, 7, 6); // +Z
    quad(&mut m, 1, 0, 2, 3); // -Z
    quad(&mut m, 5, 1, 3, 7); // +X
    quad(&mut m, 0, 4, 6, 2); // -X
    quad(&mut m, 6, 7, 3, 2); // +Y
    quad(&mut m, 0, 1, 5, 4); // -Y
    finish(m)
}

pub fn plane(size: Vec3) -> Mesh {
    let h = size * 0.5;
    let mut m = Mesh::default();
    m.verts = vec![Vec3::new(-h.x, 0.0, h.z), Vec3::new(h.x, 0.0, h.z), Vec3::new(h.x, 0.0, -h.z), Vec3::new(-h.x, 0.0, -h.z)];
    quad(&mut m, 0, 1, 2, 3);
    m
}

pub fn wedge(size: Vec3) -> Mesh {
    let h = size * 0.5;
    let mut m = Mesh::default();
    m.verts = vec![
        Vec3::new(-h.x, -h.y, h.z),
        Vec3::new(h.x, -h.y, h.z),
        Vec3::new(h.x, -h.y, -h.z),
        Vec3::new(-h.x, -h.y, -h.z),
        Vec3::new(h.x, h.y, -h.z),
        Vec3::new(-h.x, h.y, -h.z),
    ];
    quad(&mut m, 3, 2, 1, 0); // base
    quad(&mut m, 2, 3, 5, 4); // back
    quad(&mut m, 0, 1, 4, 5); // slope
    m.faces.push(Face::new(vec![1, 2, 4]));
    m.faces.push(Face::new(vec![3, 0, 5]));
    finish(m)
}

pub fn pyramid(size: Vec3) -> Mesh {
    let h = size * 0.5;
    let mut m = Mesh::default();
    m.verts = vec![
        Vec3::new(-h.x, -h.y, h.z),
        Vec3::new(h.x, -h.y, h.z),
        Vec3::new(h.x, -h.y, -h.z),
        Vec3::new(-h.x, -h.y, -h.z),
        Vec3::new(0.0, h.y, 0.0),
    ];
    quad(&mut m, 3, 2, 1, 0);
    for i in 0..4u32 {
        m.faces.push(Face::new(vec![i, (i + 1) % 4, 4]));
    }
    finish(m)
}

fn ring(m: &mut Mesh, n: u32, rx: f32, rz: f32, y: f32) -> u32 {
    let base = m.verts.len() as u32;
    let off = PI / n as f32;
    for i in 0..n {
        let a = TAU * i as f32 / n as f32 + off;
        m.verts.push(Vec3::new(a.cos() * rx, y, a.sin() * rz));
    }
    base
}

pub fn cylinder(size: Vec3, n: u32) -> Mesh {
    let h = size * 0.5;
    let mut m = Mesh::default();
    let b = ring(&mut m, n, h.x, h.z, -h.y);
    let t = ring(&mut m, n, h.x, h.z, h.y);
    m.faces.push(Face::new((0..n).map(|i| b + i).collect()));
    m.faces.push(Face::new((0..n).rev().map(|i| t + i).collect()));
    for i in 0..n {
        let j = (i + 1) % n;
        quad(&mut m, b + j, b + i, t + i, t + j);
    }
    finish(m)
}

pub fn cone(size: Vec3, n: u32) -> Mesh {
    let h = size * 0.5;
    let mut m = Mesh::default();
    let b = ring(&mut m, n, h.x, h.z, -h.y);
    let apex = m.verts.len() as u32;
    m.verts.push(Vec3::new(0.0, h.y, 0.0));
    m.faces.push(Face::new((0..n).map(|i| b + i).collect()));
    for i in 0..n {
        let j = (i + 1) % n;
        m.faces.push(Face::new(vec![b + j, b + i, apex]));
    }
    finish(m)
}

pub fn sphere(size: Vec3, n: u32, rings: u32) -> Mesh {
    let h = size * 0.5;
    let mut m = Mesh::default();
    let top = 0u32;
    m.verts.push(Vec3::new(0.0, h.y, 0.0));
    let mut bases = Vec::new();
    for k in 1..rings {
        let phi = PI * k as f32 / rings as f32;
        bases.push(ring(&mut m, n, h.x * phi.sin(), h.z * phi.sin(), h.y * phi.cos()));
    }
    let bottom = m.verts.len() as u32;
    m.verts.push(Vec3::new(0.0, -h.y, 0.0));
    for i in 0..n {
        let j = (i + 1) % n;
        m.faces.push(Face::new(vec![bases[0] + j, bases[0] + i, top]));
        for w in bases.windows(2) {
            quad(&mut m, w[1] + j, w[1] + i, w[0] + i, w[0] + j);
        }
        let last = *bases.last().unwrap();
        m.faces.push(Face::new(vec![bottom, last + i, last + j]));
    }
    finish(m)
}

pub fn torus(size: Vec3, n: u32, minor: u32) -> Mesh {
    let h = size * 0.5;
    let r = (h.x.min(h.z) * 0.3).min(h.y.max(0.05));
    let mut m = Mesh::default();
    for i in 0..n {
        let th = TAU * i as f32 / n as f32;
        for j in 0..minor {
            let ph = TAU * j as f32 / minor as f32 + PI / minor as f32;
            let rx = h.x - r + r * ph.cos();
            let rz = h.z - r + r * ph.cos();
            m.verts.push(Vec3::new(rx * th.cos(), r * ph.sin(), rz * th.sin()));
        }
    }
    for i in 0..n {
        let i2 = (i + 1) % n;
        for j in 0..minor {
            let j2 = (j + 1) % minor;
            quad(&mut m, i * minor + j, i2 * minor + j, i2 * minor + j2, i * minor + j2);
        }
    }
    finish(m)
}

/// Adds a loose quad, oriented so its normal agrees with `hint`.
fn quad_facing(m: &mut Mesh, p: [Vec3; 4], hint: Vec3) {
    let base = m.verts.len() as u32;
    m.verts.extend(p);
    let n = (p[1] - p[0]).cross(p[2] - p[1]);
    if n.dot(hint) >= 0.0 {
        quad(m, base, base + 1, base + 2, base + 3);
    } else {
        quad(m, base + 3, base + 2, base + 1, base);
    }
}

/// Solid staircase: the highest step is at -Z and it descends toward +Z.
pub fn stairs(size: Vec3, steps: u32) -> Mesh {
    let h = size * 0.5;
    let steps = steps.max(2);
    let dz = size.z / steps as f32;
    let dy = size.y / steps as f32;
    let mut m = Mesh::default();
    let v = Vec3::new;
    for s in 0..steps {
        let z0 = -h.z + dz * s as f32;
        let z1 = z0 + dz;
        let top = h.y - dy * s as f32;
        let next_top = top - dy;
        quad_facing(&mut m, [v(-h.x, top, z1), v(h.x, top, z1), v(h.x, top, z0), v(-h.x, top, z0)], Vec3::Y);
        quad_facing(&mut m, [v(-h.x, next_top, z1), v(h.x, next_top, z1), v(h.x, top, z1), v(-h.x, top, z1)], Vec3::Z);
        quad_facing(&mut m, [v(h.x, -h.y, z1), v(h.x, -h.y, z0), v(h.x, top, z0), v(h.x, top, z1)], Vec3::X);
        quad_facing(&mut m, [v(-h.x, -h.y, z0), v(-h.x, -h.y, z1), v(-h.x, top, z1), v(-h.x, top, z0)], Vec3::NEG_X);
    }
    quad_facing(&mut m, [v(h.x, -h.y, -h.z), v(-h.x, -h.y, -h.z), v(-h.x, h.y, -h.z), v(h.x, h.y, -h.z)], Vec3::NEG_Z);
    quad_facing(&mut m, [v(-h.x, -h.y, -h.z), v(h.x, -h.y, -h.z), v(h.x, -h.y, h.z), v(-h.x, -h.y, h.z)], Vec3::NEG_Y);
    m.weld(1e-4, None);
    m
}
