//! Example scene: a small low-poly house with procedurally generated pixel-art texture.

use crate::doc::Document;
use crate::mesh::Mesh;
use crate::primitives;
use crate::texture::Rgba;
use glam::Vec3;

fn hash(x: i32, y: i32) -> u32 {
    let mut n = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263);
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    n ^ (n >> 16)
}

fn at(mut m: Mesh, p: Vec3) -> Mesh {
    for v in &mut m.verts {
        *v += p;
    }
    m
}

fn rgb(h: u32) -> Rgba {
    [(h >> 16) as u8, (h >> 8) as u8, h as u8, 255]
}

/// Paints every face of the object with a pattern: f(x, y, width, height, normal).
fn paint(doc: &mut Document, oi: usize, f: impl Fn(i32, i32, i32, i32, Vec3) -> Rgba) {
    for fi in 0..doc.objects[oi].mesh.faces.len() {
        let n = doc.objects[oi].mesh.face_normal(fi);
        let (lo, hi) = doc.objects[oi].mesh.faces[fi].uv_bounds();
        let (x0, y0) = ((lo.x + 0.01).floor() as i32, (lo.y + 0.01).floor() as i32);
        let (w, h) = (((hi.x - 0.01).ceil() as i32 - x0).max(1), ((hi.y - 0.01).ceil() as i32 - y0).max(1));
        for y in 0..h {
            for x in 0..w {
                doc.tex_mut().set(x0 + x, y0 + y, f(x, y, w, h, n));
            }
        }
    }
}

pub fn build() -> Document {
    let mut doc = Document::default();

    let ground = doc.add_object(tr!("Ground", "Chão"), primitives::plane(Vec3::new(6.0, 0.0, 6.0)));
    paint(&mut doc, ground, |x, y, _, _, _| {
        let path = (x - 48).abs() < 5 + (hash(0, y / 3) % 2) as i32 && y > 56;
        if path {
            [rgb(0xc9a66b), rgb(0xb8935a), rgb(0xd4b47c)][(hash(x, y) % 3) as usize]
        } else {
            match hash(x, y) % 11 {
                0 => rgb(0x6fbf4a),
                1 | 2 => rgb(0x3f8f3a),
                _ => rgb(0x4fa33f),
            }
        }
    });

    let walls = doc.add_object(tr!("Walls", "Paredes"), at(primitives::cube(Vec3::new(2.0, 1.25, 2.0)), Vec3::new(0.0, 0.625, 0.0)));
    paint(&mut doc, walls, |x, y, w, h, n| {
        if n.y.abs() > 0.5 {
            return rgb(0x8a6a4a);
        }
        let front = n.z > 0.5;
        if front && (x - w / 2).abs() < 4 && y >= h - 12 {
            // door
            let edge = (x - w / 2).abs() == 3 || y == h - 12;
            return if edge { rgb(0x4a2c17) } else if x == w / 2 + 1 && y == h - 6 { rgb(0xffd541) } else { [rgb(0x7a4a26), rgb(0x8a5630)][(x % 2) as usize] };
        }
        let window = !front && (x - w / 2).abs() < 4 && (5..12).contains(&y);
        if window {
            let frame = (x - w / 2).abs() == 3 || y == 5 || y == 11 || x == w / 2;
            return if frame { rgb(0x5a3a22) } else if (x + y) % 5 == 0 { rgb(0xb8f1ff) } else { rgb(0x4aa8d8) };
        }
        let row = y / 4;
        let mortar = y % 4 == 3 || (x + if row % 2 == 0 { 0 } else { 4 }) % 8 == 7;
        if mortar {
            rgb(0xb9a58c)
        } else {
            [rgb(0xe2cfb0), rgb(0xd9c4a2), rgb(0xe8d8bc)][(hash(x / 8 + row * 7, row) % 3) as usize]
        }
    });

    let roof = doc.add_object(tr!("Roof", "Telhado"), at(primitives::pyramid(Vec3::new(2.5, 1.0, 2.5)), Vec3::new(0.0, 1.75, 0.0)));
    paint(&mut doc, roof, |x, y, _, _, n| {
        if n.y < -0.5 {
            return rgb(0x73172d);
        }
        let row = y / 3;
        let edge = y % 3 == 2 || (x + row * 2) % 5 == 4;
        if edge {
            rgb(0x8f1f28)
        } else if hash(x / 5, row) % 4 == 0 {
            rgb(0xd0452f)
        } else {
            rgb(0xb4302a)
        }
    });

    let wood = |x: i32, y: i32, _: i32, _: i32, n: Vec3| {
        if n.y.abs() > 0.5 {
            return [rgb(0x9c6a3c), rgb(0x8a5a30)][((x / 2 + y / 2) % 2) as usize];
        }
        match (x % 4, hash(x / 4, y) % 9) {
            (3, _) => rgb(0x4f3018),
            (_, 0) => rgb(0x5f3a1e),
            _ => rgb(0x6f4526),
        }
    };
    let trunk = doc.add_object(tr!("Trunk", "Tronco"), at(primitives::cylinder(Vec3::new(0.375, 1.0, 0.375), 6), Vec3::new(-2.0, 0.5, 0.75)));
    paint(&mut doc, trunk, wood);

    let leaves_pattern = |x: i32, y: i32, _: i32, _: i32, _: Vec3| match hash(x, y) % 7 {
        0 => rgb(0x9cdb43),
        1 | 2 => rgb(0x1a7a3a),
        _ => rgb(0x2f9e44),
    };
    let leaves = doc.add_object(tr!("Canopy", "Copa"), at(primitives::cone(Vec3::new(1.5, 1.25, 1.5), 6), Vec3::new(-2.0, 1.5, 0.75)));
    paint(&mut doc, leaves, leaves_pattern);
    let top = doc.add_object(tr!("Upper canopy", "Copa de cima"), at(primitives::cone(Vec3::new(1.0, 1.0, 1.0), 6), Vec3::new(-2.0, 2.25, 0.75)));
    paint(&mut doc, top, leaves_pattern);

    let crate_ = doc.add_object(tr!("Crate", "Caixote"), at(primitives::cube(Vec3::splat(0.5)), Vec3::new(1.5, 0.25, 1.25)));
    paint(&mut doc, crate_, |x, y, w, h, _| {
        let border = x == 0 || y == 0 || x == w - 1 || y == h - 1;
        if border {
            rgb(0x5a3a1c)
        } else if x == y || x == w - 1 - y {
            rgb(0x7a5028)
        } else {
            [rgb(0xc98a4b), rgb(0xb97a3e)][((y / 2) % 2) as usize]
        }
    });

    let barrel = doc.add_object(tr!("Barrel", "Barril"), at(primitives::cylinder(Vec3::new(0.5, 0.625, 0.5), 8), Vec3::new(2.125, 0.3125, 0.5)));
    paint(&mut doc, barrel, |x, y, _, h, n| {
        if n.y.abs() > 0.5 {
            return [rgb(0x8a5a30), rgb(0x9c6a3c)][((x / 2) % 2) as usize];
        }
        if y == 2 || y == h - 3 {
            rgb(0x7a84a0)
        } else if x % 3 == 2 {
            rgb(0x6b3a1c)
        } else {
            rgb(0x9c5a2c)
        }
    });
    doc
}
