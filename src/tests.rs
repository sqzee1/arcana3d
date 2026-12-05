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
fn primitivas_fechadas_e_viradas_para_fora() {
    for p in Prim::ALL {
        let m = primitives::build(p, Vec3::new(1.0, 1.5, 2.0), 8);
        assert!(!m.faces.is_empty(), "{p:?} vazio");
        if p == Prim::Plane {
            assert!(m.face_normal(0).y > 0.99);
            continue;
        }
        assert!(m.volume() > 0.01, "{p:?} volume {}", m.volume());
        if p != Prim::Stairs {
            assert!(m.is_closed(), "{p:?} não é fechado");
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
fn booleanas_conservam_volume() {
    let a = primitives::cube(Vec3::ONE);
    let b = moved(primitives::cube(Vec3::ONE), Vec3::new(0.5, 0.5, 0.5));
    let u = boolean(&a, &b, BoolOp::Union);
    assert!(approx(u.volume(), 1.875, 1e-3), "união {}", u.volume());
    let s = boolean(&a, &b, BoolOp::Subtract);
    assert!(approx(s.volume(), 0.875, 1e-3), "subtração {}", s.volume());
    let i = boolean(&a, &b, BoolOp::Intersect);
    assert!(approx(i.volume(), 0.125, 1e-3), "interseção {}", i.volume());
    assert_eq!(i.faces.len(), 6);
    // União de cubos encostados lado a lado: o interior some e sobra uma caixa.
    let c = moved(primitives::cube(Vec3::ONE), Vec3::new(1.0, 0.0, 0.0));
    let j = boolean(&a, &c, BoolOp::Union);
    assert!(approx(j.volume(), 2.0, 1e-3), "encostados {}", j.volume());
    assert!(j.faces.len() <= 10, "faces demais: {}", j.faces.len());
    // Cilindro atravessando um cubo.
    let cyl = primitives::cylinder(Vec3::new(0.5, 2.0, 0.5), 8);
    let d = boolean(&a, &cyl, BoolOp::Subtract);
    let expect = 1.0 - cyl.volume() / 2.0;
    assert!(approx(d.volume(), expect, 2e-3), "furo {} != {expect}", d.volume());
    println!("união: {} faces, subtração: {} faces, furo: {} faces", u.faces.len(), s.faces.len(), d.faces.len());
}

#[test]
fn extrusao_mantem_malha_fechada() {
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
fn soldar_e_remover_faces_internas() {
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
fn cortar_e_criar_faces() {
    let mut m = primitives::cube(Vec3::ONE);
    let f = m.faces[0].clone();
    assert!(m.connect_verts(f.v[0], f.v[2]));
    assert_eq!(m.faces.len(), 7);
    assert!(m.is_closed());
    let mids = m.split_edges(&[(f.v[0], f.v[1])]);
    assert_eq!(mids.len(), 1);
    assert!(m.is_closed());
    // Apaga uma face e fecha o buraco de novo.
    let mut c = primitives::cube(Vec3::ONE);
    let hole = c.faces[2].v.clone();
    c.delete_faces(&[2usize].into_iter().collect());
    assert!(!c.is_closed());
    c.make_face(&hole).unwrap();
    assert!(c.is_closed());
    assert!(approx(c.volume(), 1.0, 1e-4));
}

#[test]
fn uv_automatico_nao_sobrepoe() {
    let mut doc = Document::default();
    doc.add_object("Cubo", primitives::cube(Vec3::ONE));
    doc.add_object("Esfera", primitives::sphere(Vec3::splat(2.0), 8, 4));
    doc.add_object("Chão", primitives::plane(Vec3::splat(6.0)));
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
            assert!(!overlap, "UV {i} e {j} se sobrepõem: {a:?} {b:?}");
        }
    }
    // O cubo de 1 unidade usa 16 px por face.
    let (lo, hi) = doc.objects[0].mesh.faces[0].uv_bounds();
    assert_eq!((hi - lo).x, 16.0);
    assert_eq!(doc.tex.get(lo.x as i32, lo.y as i32)[3], 255);
}

#[test]
fn salvar_e_exportar() {
    let dir = std::env::temp_dir().join(format!("arcana3d-teste-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = Document::default();
    doc.add_object("Cubo", primitives::cube(Vec3::ONE));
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
fn extrusao_de_aresta_continua_a_superficie() {
    let mut m = primitives::plane(Vec3::new(1.0, 0.0, 1.0));
    let f = m.faces[0].clone();
    let (faces, tips) = m.extrude_edges(&[(f.v[0], f.v[1])], 0.5);
    assert_eq!((faces.len(), tips.len()), (1, 1));
    assert_eq!(m.faces.len(), 2);
    // A face nova fica no mesmo plano, virada para o mesmo lado, e avança 0,5 para fora.
    assert!(m.face_normal(1).y > 0.99, "normal {:?}", m.face_normal(1));
    let (lo, hi) = m.bounds().unwrap();
    assert!(approx(hi.z - lo.z, 1.5, 1e-5) && approx(hi.x - lo.x, 1.0, 1e-5));
}

#[test]
fn pintura_e_balde() {
    use crate::texture::Image;
    let mut img = Image::new(16, 16, [0; 4]);
    img.line(0, 0, 15, 15, 1, [255, 0, 0, 255]);
    assert_eq!(img.get(7, 7), [255, 0, 0, 255]);
    assert_eq!(img.get(7, 8), [0; 4]);
    img.flood_fill(15, 0, [0, 255, 0, 255], None);
    assert_eq!(img.get(10, 2), [0, 255, 0, 255]);
    assert_eq!(img.get(2, 10), [0; 4], "a diagonal segura o balde");
    img.flood_fill(0, 15, [0, 0, 255, 255], Some((0, 8, 8, 8)));
    assert_eq!(img.get(1, 14), [0, 0, 255, 255]);
    assert_eq!(img.get(1, 6), [0; 4], "o limite da face segura o balde");
    img.brush(8, 8, 3, [9, 9, 9, 255], None);
    assert_eq!(img.get(7, 7), [9, 9, 9, 255]);
    assert_eq!(img.get(9, 9), [9, 9, 9, 255]);
    assert_eq!(img.get(10, 10), [255, 0, 0, 255]);
}
