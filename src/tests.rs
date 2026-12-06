use crate::csg::{boolean, BoolOp};
use crate::doc::Document;
use crate::mesh::Mesh;
use crate::primitives::{self, Prim};
use glam::Vec3;

fn moved(mut m: Mesh, d: Vec3) -> Mesh {
    for v in &mut m.verts {
        *v += d;
    }
    m
}

fn approx(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn primitives_are_closed_and_face_outward() {
    for p in Prim::ALL {
        let m = primitives::build(p, Vec3::new(1.0, 1.5, 2.0), 8);
        assert!(!m.faces.is_empty(), "{p:?} empty");
        if p == Prim::Plane {
            assert!(m.face_normal(0).y > 0.99);
            continue;
        }
        assert!(m.volume() > 0.01, "{p:?} volume {}", m.volume());
        if p != Prim::Stairs {
            assert!(m.is_closed(), "{p:?} is not closed");
        }
    }
    let c = primitives::cube(Vec3::new(1.0, 2.0, 3.0));
    assert!(approx(c.volume(), 6.0, 1e-4));
    for f in 0..c.faces.len() {
        assert!(c.face_normal(f).dot(c.face_center(f)) > 0.0);
    }
    assert!(approx(primitives::stairs(Vec3::ONE, 4).volume(), 0.625, 1e-3));
}

#[test]
fn booleans_preserve_volume() {
    let a = primitives::cube(Vec3::ONE);
    let b = moved(primitives::cube(Vec3::ONE), Vec3::new(0.5, 0.5, 0.5));
    let u = boolean(&a, &b, BoolOp::Union);
    assert!(approx(u.volume(), 1.875, 1e-3), "union {}", u.volume());
    let s = boolean(&a, &b, BoolOp::Subtract);
    assert!(approx(s.volume(), 0.875, 1e-3), "subtraction {}", s.volume());
    let i = boolean(&a, &b, BoolOp::Intersect);
    assert!(approx(i.volume(), 0.125, 1e-3), "intersection {}", i.volume());
    assert_eq!(i.faces.len(), 6);
    // Union of cubes touching side by side: the interior disappears and a box remains.
    let c = moved(primitives::cube(Vec3::ONE), Vec3::new(1.0, 0.0, 0.0));
    let j = boolean(&a, &c, BoolOp::Union);
    assert!(approx(j.volume(), 2.0, 1e-3), "touching {}", j.volume());
    assert!(j.faces.len() <= 10, "too many faces: {}", j.faces.len());
    // Cylinder going through a cube.
    let cyl = primitives::cylinder(Vec3::new(0.5, 2.0, 0.5), 8);
    let d = boolean(&a, &cyl, BoolOp::Subtract);
    let expect = 1.0 - cyl.volume() / 2.0;
    assert!(approx(d.volume(), expect, 2e-3), "hole {} != {expect}", d.volume());
    println!("union: {} faces, subtraction: {} faces, hole: {} faces", u.faces.len(), s.faces.len(), d.faces.len());
}

#[test]
fn extrusion_keeps_mesh_closed() {
    let mut m = primitives::cube(Vec3::ONE);
    let top = (0..m.faces.len()).find(|f| m.face_normal(*f).y > 0.9).unwrap();
    let (tops, sides) = m.extrude(&[top], Vec3::Y * 0.5);
    assert_eq!(tops.len(), 1);
    assert_eq!(sides.len(), 4);
    assert!(m.is_closed());
    assert!(approx(m.volume(), 1.5, 1e-4));
    let before = m.volume();
    let all: Vec<usize> = (0..m.faces.len()).collect();
    m.subdivide(&all);
    assert!(m.is_closed());
    assert!(approx(m.volume(), before, 1e-4));
    m.inset(&[0], 0.3);
    assert!(m.is_closed());
    let all: Vec<usize> = (0..m.faces.len()).collect();
    m.triangulate(&all);
    assert!(m.is_closed());
    assert!(approx(m.volume(), before, 1e-4));
}

#[test]
fn weld_and_remove_internal_faces() {
    let mut m = primitives::cube(Vec3::ONE);
    m.append(&moved(primitives::cube(Vec3::ONE), Vec3::X));
    assert_eq!(m.verts.len(), 16);
    assert_eq!(m.weld(1e-3, None), 4);
    assert_eq!(m.verts.len(), 12);
    assert_eq!(m.remove_internal_faces(), 2);
    assert_eq!(m.faces.len(), 10);
    assert!(m.is_closed());
    assert!(approx(m.volume(), 2.0, 1e-4));
}

#[test]
fn cut_and_create_faces() {
    let mut m = primitives::cube(Vec3::ONE);
    let f = m.faces[0].clone();
    assert!(m.connect_verts(f.v[0], f.v[2]));
    assert_eq!(m.faces.len(), 7);
    assert!(m.is_closed());
    let mids = m.split_edges(&[(f.v[0], f.v[1])]);
    assert_eq!(mids.len(), 1);
    assert!(m.is_closed());
    // Delete a face and close the hole again.
    let mut c = primitives::cube(Vec3::ONE);
    let hole = c.faces[2].v.clone();
    c.delete_faces(&[2usize].into_iter().collect());
    assert!(!c.is_closed());
    c.make_face(&hole).unwrap();
    assert!(c.is_closed());
    assert!(approx(c.volume(), 1.0, 1e-4));
}

#[test]
fn automatic_uv_does_not_overlap() {
    let mut doc = Document::default();
    doc.add_object("Cube", primitives::cube(Vec3::ONE));
    doc.add_object("Sphere", primitives::sphere(Vec3::splat(2.0), 8, 4));
    doc.add_object("Ground", primitives::plane(Vec3::splat(6.0)));
    let mut rects = Vec::new();
    for o in &doc.objects {
        for f in &o.mesh.faces {
            assert!(f.has_uv());
            let (lo, hi) = f.uv_bounds();
            assert!(lo.x >= 0.0 && lo.y >= 0.0 && hi.x <= doc.tex.w as f32 && hi.y <= doc.tex.h as f32);
            rects.push((lo.floor(), hi.ceil()));
        }
    }
    for i in 0..rects.len() {
        for j in i + 1..rects.len() {
            let (a, b) = (rects[i], rects[j]);
            let overlap = a.0.x < b.1.x - 0.01 && b.0.x < a.1.x - 0.01 && a.0.y < b.1.y - 0.01 && b.0.y < a.1.y - 0.01;
            assert!(!overlap, "UV {i} and {j} overlap: {a:?} {b:?}");
        }
    }
    // A 1-unit cube uses 16 px per face.
    let (lo, hi) = doc.objects[0].mesh.faces[0].uv_bounds();
    assert_eq!((hi - lo).x, 16.0);
    assert_eq!(doc.tex.get(lo.x as i32, lo.y as i32)[3], 255);
}

#[test]
fn save_and_export() {
    let dir = std::env::temp_dir().join(format!("arcana3d-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::default();
    doc.add_object("Cube", primitives::cube(Vec3::ONE));
    doc.add_object("Cone", primitives::cone(Vec3::ONE, 6));
    let p = dir.join("a.a3d");
    crate::io::save_project(&doc, &p).unwrap();
    let back = crate::io::load_project(&p).unwrap();
    assert_eq!(back.objects.len(), 2);
    assert_eq!(*back.tex, *doc.tex);
    assert_eq!(back.objects[1].mesh.faces.len(), doc.objects[1].mesh.faces.len());
    crate::io::export_obj(&doc, &dir.join("m.obj")).unwrap();
    assert!(dir.join("m.png").exists() && dir.join("m.mtl").exists());
    let imported = crate::io::import_obj(&dir.join("m.obj"), doc.tex.w, doc.tex.h).unwrap();
    assert_eq!(imported.len(), 2);
    assert_eq!(imported[0].1.faces.len(), 6);
    assert!((imported[0].1.faces[0].uv[0] - doc.objects[0].mesh.faces[0].uv[0]).length() < 1e-2);
    crate::io::export_glb(&doc, &dir.join("m.glb")).unwrap();
    let glb = std::fs::read(dir.join("m.glb")).unwrap();
    assert_eq!(&glb[0..4], b"glTF");
    assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn edge_extrusion_continues_the_surface() {
    let mut m = primitives::plane(Vec3::new(1.0, 0.0, 1.0));
    let f = m.faces[0].clone();
    let (faces, tips) = m.extrude_edges(&[(f.v[0], f.v[1])], 0.5);
    assert_eq!((faces.len(), tips.len()), (1, 1));
    assert_eq!(m.faces.len(), 2);
    // The new face lies in the same plane, faces the same way, and extends 0.5 outward.
    assert!(m.face_normal(1).y > 0.99, "normal {:?}", m.face_normal(1));
    let (lo, hi) = m.bounds().unwrap();
    assert!(approx(hi.z - lo.z, 1.5, 1e-5) && approx(hi.x - lo.x, 1.0, 1e-5));
}

#[test]
fn painting_and_bucket() {
    use crate::texture::Image;
    let mut img = Image::new(16, 16, [0; 4]);
    img.line(0, 0, 15, 15, 1, [255, 0, 0, 255], None);
    assert_eq!(img.get(7, 7), [255, 0, 0, 255]);
    assert_eq!(img.get(7, 8), [0; 4]);
    img.flood_fill(15, 0, [0, 255, 0, 255], None);
    assert_eq!(img.get(10, 2), [0, 255, 0, 255]);
    assert_eq!(img.get(2, 10), [0; 4], "the diagonal stops the bucket");
    img.flood_fill(0, 15, [0, 0, 255, 255], Some((0, 8, 8, 8)));
    assert_eq!(img.get(1, 14), [0, 0, 255, 255]);
    assert_eq!(img.get(1, 6), [0; 4], "the face boundary stops the bucket");
    img.brush(8, 8, 3, [9, 9, 9, 255], None);
    assert_eq!(img.get(7, 7), [9, 9, 9, 255]);
    assert_eq!(img.get(9, 9), [9, 9, 9, 255]);
    assert_eq!(img.get(10, 10), [255, 0, 0, 255]);
}

/// UV rectangles of all faces must not overlap.
fn no_overlap(doc: &Document) {
    let mut rects = Vec::new();
    for o in &doc.objects {
        for f in &o.mesh.faces {
            let r = crate::doc::uv_rect(&f.uv);
            assert!(r.0 >= 0 && r.1 >= 0 && r.2 <= doc.tex.w as i32 && r.3 <= doc.tex.h as i32, "UV outside the texture: {r:?}");
            rects.push(r);
        }
    }
    for i in 0..rects.len() {
        for j in i + 1..rects.len() {
            let (a, b) = (rects[i], rects[j]);
            assert!(!(a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3), "UV {i} and {j} overlap: {a:?} {b:?}");
        }
    }
}

#[test]
fn merge_coplanar_faces() {
    // Subdivide and merge back: the cube returns to 6 faces with 4 corners.
    let mut doc = Document::default();
    doc.add_object("Cube", primitives::cube(Vec3::ONE));
    let m = &mut doc.objects[0].mesh;
    let all: Vec<usize> = (0..m.faces.len()).collect();
    m.subdivide(&all);
    assert_eq!(m.faces.len(), 24);
    assert_eq!(m.merge_coplanar(), 18);
    assert_eq!(m.faces.len(), 6);
    assert!(m.faces.iter().all(|f| f.v.len() == 4), "vertices left in the middle of edges");
    assert_eq!(m.verts.len(), 8);
    assert!(m.is_closed() && approx(m.volume(), 1.0, 1e-4));
    // Faces with different textures don't merge without redoing the painting.
    let mut two = primitives::cube(Vec3::ONE);
    two.append(&moved(primitives::cube(Vec3::ONE), Vec3::X));
    let mut doc = Document::default();
    doc.add_object("Two", two);
    let m = &mut doc.objects[0].mesh;
    m.weld(1e-3, None);
    m.remove_internal_faces();
    assert_eq!(m.merge_coplanar(), 0);
}

#[test]
fn solid_or_not() {
    assert!(primitives::cube(Vec3::ONE).is_solid());
    assert!(primitives::cylinder(Vec3::ONE, 8).is_solid());
    assert!(!primitives::plane(Vec3::ONE).is_solid());
    let mut open = primitives::cube(Vec3::ONE);
    open.delete_faces(&[0usize].into_iter().collect());
    assert!(!open.is_solid());
    // The result of a boolean has T-junctions but is still a solid.
    let a = primitives::cube(Vec3::ONE);
    let b = moved(primitives::cube(Vec3::splat(0.5)), Vec3::new(0.5, 0.1, 0.0));
    let u = boolean(&a, &b, BoolOp::Union);
    assert!(u.is_solid(), "union should be solid");
    // Distant objects: nothing gets cut.
    let far = moved(primitives::cube(Vec3::ONE), Vec3::X * 5.0);
    assert_eq!(boolean(&a, &far, BoolOp::Union).faces.len(), 12);
    assert_eq!(boolean(&a, &far, BoolOp::Subtract).faces.len(), 6);
    assert_eq!(boolean(&a, &far, BoolOp::Intersect).faces.len(), 0);
}

#[test]
fn optimized_union_preserves_painting() {
    let mut doc = Document::default();
    let a = doc.add_object("A", primitives::cube(Vec3::ONE));
    let b = doc.add_object("B", moved(primitives::cube(Vec3::ONE), Vec3::X));
    // Paint the top faces: A red with one blue pixel, B green.
    let top = |doc: &Document, o: usize| (0..6).find(|f| doc.objects[o].mesh.face_normal(*f).y > 0.9).unwrap();
    let (ta, tb) = (top(&doc, a), top(&doc, b));
    let (ra, rb) = (crate::doc::uv_rect(&doc.objects[a].mesh.faces[ta].uv), crate::doc::uv_rect(&doc.objects[b].mesh.faces[tb].uv));
    let (red, green, blue) = ([255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]);
    doc.tex_mut().fill_rect(ra.0, ra.1, 16, 16, red);
    doc.tex_mut().fill_rect(rb.0, rb.1, 16, 16, green);
    doc.tex_mut().set(ra.0 + 3, ra.1 + 5, blue);
    // Join: boolean + weld + optimization.
    let merged = boolean(&doc.objects[a].mesh, &doc.objects[b].mesh, BoolOp::Union);
    doc.objects[a].mesh = merged;
    doc.objects.remove(b);
    doc.objects[a].mesh.weld(1e-3, None);
    doc.objects[a].mesh.remove_internal_faces();
    doc.optimize_object(a, true);
    doc.gc_allocs();
    let m = &doc.objects[a].mesh;
    assert_eq!(m.faces.len(), 6, "the 2×1×1 box should have 6 faces");
    assert_eq!(m.verts.len(), 8);
    assert!(m.is_closed() && approx(m.volume(), 2.0, 1e-4));
    no_overlap(&doc);
    // The top face is now 32×16 px: half red (with the blue pixel), half green.
    let t = (0..6).find(|f| m.face_normal(*f).y > 0.9).unwrap();
    let r = crate::doc::uv_rect(&m.faces[t].uv);
    assert_eq!((r.2 - r.0, r.3 - r.1), (32, 16));
    let mut count = [0; 3];
    for y in r.1..r.3 {
        for x in r.0..r.2 {
            let c = doc.tex.get(x, y);
            for (k, want) in [red, green, blue].iter().enumerate() {
                count[k] += (c == *want) as usize;
            }
        }
    }
    assert_eq!(count, [255, 256, 1], "painting was not preserved");
    // The color at each point of the model stays the same: A's center is red, B's green.
    let sample = |p: Vec3| {
        let h = m.raycast(p + Vec3::Y * 3.0, Vec3::NEG_Y, false).unwrap();
        doc.tex.get(h.uv.x.floor() as i32, h.uv.y.floor() as i32)
    };
    assert_eq!(sample(Vec3::new(0.1, 0.0, 0.1)), red);
    assert_eq!(sample(Vec3::new(1.1, 0.0, 0.1)), green);
}

#[test]
fn stretching_keeps_pixel_size() {
    use std::collections::{BTreeMap, BTreeSet};
    let mut doc = Document::default();
    doc.add_object("Cube", primitives::cube(Vec3::ONE));
    doc.add_object("Neighbor", moved(primitives::cube(Vec3::ONE), Vec3::Z * 3.0));
    let top = (0..6).find(|f| doc.objects[0].mesh.face_normal(*f).y > 0.9).unwrap();
    let r0 = crate::doc::uv_rect(&doc.objects[0].mesh.faces[top].uv);
    let mark = [1, 2, 3, 255];
    doc.tex_mut().set(r0.0 + 2, r0.1 + 2, mark);
    let before = doc.tex.clone();
    // Stretch the cube to 3 units in X (scaling around the center).
    let mut verts: BTreeMap<usize, BTreeSet<u32>> = BTreeMap::new();
    verts.insert(0, (0..8).collect());
    let locks = doc.lock_faces(&verts);
    assert_eq!(locks.len(), 6);
    for v in &mut doc.objects[0].mesh.verts {
        v.x *= 3.0;
    }
    doc.apply_locks(&locks);
    assert!(doc.finalize_locks(&locks));
    no_overlap(&doc);
    // Every face has exactly 16 px per unit in both directions.
    let m = &doc.objects[0].mesh;
    for (fi, f) in m.faces.iter().enumerate() {
        for i in 0..f.v.len() {
            let j = (i + 1) % f.v.len();
            let world = (m.verts[f.v[i] as usize] - m.verts[f.v[j] as usize]).length();
            let tex = (f.uv[i] - f.uv[j]).length();
            assert!(approx(tex, world * 16.0, 1e-2), "face {fi}: {tex} px for {world} units");
        }
    }
    let r1 = crate::doc::uv_rect(&m.faces[top].uv);
    assert_eq!((r1.2 - r1.0, r1.3 - r1.1), (48, 16));
    // The old painting is still there, and the new area came filled.
    let marks = (r1.1..r1.3).flat_map(|y| (r1.0..r1.2).map(move |x| (x, y))).filter(|(x, y)| doc.tex.get(*x, *y) == mark).count();
    assert_eq!(marks, 1);
    assert!((r1.1..r1.3).all(|y| (r1.0..r1.2).all(|x| doc.tex.get(x, y)[3] == 255)));
    // The other object was not touched.
    for f in &doc.objects[1].mesh.faces {
        let r = crate::doc::uv_rect(&f.uv);
        for y in r.1..r.3 {
            for x in r.0..r.2 {
                assert_eq!(doc.tex.get(x, y), before.get(x, y));
            }
        }
    }
    // Just moving or rotating does not change the UV.
    let uv_before: Vec<_> = doc.objects[1].mesh.faces.iter().map(|f| f.uv.clone()).collect();
    let mut verts: BTreeMap<usize, BTreeSet<u32>> = BTreeMap::new();
    verts.insert(1, (0..8).collect());
    let locks = doc.lock_faces(&verts);
    for v in &mut doc.objects[1].mesh.verts {
        *v = glam::Quat::from_rotation_y(0.7) * *v + Vec3::new(1.0, 2.0, 3.0);
    }
    doc.apply_locks(&locks);
    assert!(!doc.finalize_locks(&locks));
    let uv_after: Vec<_> = doc.objects[1].mesh.faces.iter().map(|f| f.uv.clone()).collect();
    assert_eq!(uv_before, uv_after);
    // The old rectangles, now unowned, become free again.
    assert!(doc.gc_allocs());
    assert!(!doc.gc_allocs());
}

#[test]
fn loose_atlas_art_is_not_overwritten() {
    // A drawing painted outside any face (a tileset, for example) stays intact
    // when the program reserves space for new faces.
    let mut doc = Document::default();
    let art = [200, 10, 220, 255];
    doc.tex_mut().fill_rect(0, 0, 40, 40, art);
    doc.add_object("Cube", primitives::cube(Vec3::ONE));
    doc.add_object("Sphere", primitives::sphere(Vec3::splat(2.0), 8, 4));
    assert!((0..40).all(|y| (0..40).all(|x| doc.tex.get(x, y) == art)));
    doc.objects.remove(0);
    doc.gc_allocs();
    assert!((0..40).all(|y| (0..40).all(|x| doc.tex.get(x, y) == art)));
}

#[test]
fn color_ramp() {
    use crate::color::{hsv_to_rgb, neighbors, ramp, rgb_to_hsv, RAMP};
    for c in [[223, 62, 35, 255], [36, 130, 58, 255], [29, 111, 209, 255], [128, 128, 128, 255], [250, 240, 200, 255], [20, 12, 28, 255]] {
        let (h, s, v) = rgb_to_hsv(c);
        let back = hsv_to_rgb(h, s, v);
        assert!((0..3).all(|k| (back[k] as i32 - c[k] as i32).abs() <= 1), "{c:?} -> {back:?}");
        let r = ramp(c);
        assert_eq!(r[RAMP / 2], c);
        let lum = |c: [u8; 4]| 0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32;
        for i in 1..RAMP {
            assert!(lum(r[i]) >= lum(r[i - 1]) - 0.5, "ramp of {c:?} does not increase at {i}: {r:?}");
        }
        assert_eq!(neighbors(c)[3], c);
    }
}

#[test]
fn mcp_answers_initialize_and_lists_tools() {
    use crate::mcp::{handle, ToolOut};
    use serde_json::{json, Value};
    let call = |tool: &str, _a: &Value| ToolOut::ok(format!("ok {tool}"));
    let init = handle(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}), &call).unwrap();
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    assert!(handle(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}), &call).is_none());
    let list = handle(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}), &call).unwrap();
    assert!(list["result"]["tools"].as_array().unwrap().len() >= 15);
    let r = handle(&json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_scene","arguments":{}}}), &call).unwrap();
    assert_eq!(r["result"]["content"][0]["text"], "ok get_scene");
}
