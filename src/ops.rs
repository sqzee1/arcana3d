//! Operações de edição acionadas por menus, botões e atalhos.

use crate::app::{App, Tool};
use crate::csg::{self, BoolOp};
use crate::doc::{Object, SelMode};
use crate::mesh::Mesh;
use crate::primitives::{self, Prim};
use crate::texture::Rgba;
use glam::{Vec2, Vec3};
use std::collections::{BTreeMap, BTreeSet, HashSet};

impl App {
    pub fn push_undo(&mut self) {
        self.history.push(&self.doc);
        self.modified = true;
        self.gc_pending = true;
    }

    pub fn say(&mut self, s: impl Into<String>) {
        self.status = s.into();
    }

    pub fn undo(&mut self) {
        if self.history.undo(&mut self.doc) {
            self.sel.clear();
            self.last_paint = None;
            self.last_px = None;
            self.tex_dirty = true;
            self.say("Desfeito");
        } else {
            self.say("Nada para desfazer");
        }
    }

    pub fn redo(&mut self) {
        if self.history.redo(&mut self.doc) {
            self.sel.clear();
            self.tex_dirty = true;
            self.say("Refeito");
        } else {
            self.say("Nada para refazer");
        }
    }

    pub fn set_mode(&mut self, mode: SelMode) {
        if self.sel_mode == mode {
            return;
        }
        // Leva a seleção junto quando faz sentido (objeto -> faces, faces -> vértices...).
        let verts = self.sel.verts_by_obj(&self.doc, self.sel_mode);
        let faces = self.sel.faces_by_obj(&self.doc, self.sel_mode);
        let objs: BTreeSet<usize> = verts.keys().copied().collect();
        self.sel.clear();
        match mode {
            SelMode::Object => self.sel.objects = objs,
            SelMode::Face => {
                for (o, fs) in faces {
                    self.sel.faces.extend(fs.into_iter().map(|f| (o, f)));
                }
            }
            SelMode::Vertex => {
                for (o, vs) in verts {
                    self.sel.verts.extend(vs.into_iter().map(|v| (o, v)));
                }
            }
            SelMode::Edge => {
                for (o, fs) in faces {
                    for f in fs {
                        let face = &self.doc.objects[o].mesh.faces[f];
                        for i in 0..face.v.len() {
                            let (a, b) = crate::mesh::edge_key(face.v[i], face.v[(i + 1) % face.v.len()]);
                            self.sel.edges.insert((o, a, b));
                        }
                    }
                }
            }
        }
        self.sel_mode = mode;
        if !self.tool.is_transform() {
            self.tool = Tool::Select;
        }
    }

    pub fn select_all(&mut self) {
        self.sel.clear();
        for (oi, o) in self.doc.objects.iter().enumerate() {
            if !o.visible {
                continue;
            }
            match self.sel_mode {
                SelMode::Object => {
                    self.sel.objects.insert(oi);
                }
                SelMode::Face => self.sel.faces.extend((0..o.mesh.faces.len()).map(|f| (oi, f))),
                SelMode::Vertex => self.sel.verts.extend((0..o.mesh.verts.len() as u32).map(|v| (oi, v))),
                SelMode::Edge => self.sel.edges.extend(o.mesh.edges().into_iter().map(|(a, b)| (oi, a, b))),
            }
        }
    }

    fn select_object(&mut self, oi: usize) {
        self.sel.clear();
        self.sel.objects.insert(oi);
        self.sel_mode = SelMode::Object;
        self.primary = Some(oi);
    }

    /// Cor da textura no meio da UV de uma face (para faces novas herdarem o tom).
    fn face_color(&self, oi: usize, fi: usize) -> Rgba {
        let f = &self.doc.objects[oi].mesh.faces[fi];
        if !f.has_uv() {
            return self.color;
        }
        let c = f.uv.iter().copied().sum::<Vec2>() / f.uv.len() as f32;
        let px = self.doc.tex.get(c.x as i32, c.y as i32);
        if px[3] == 0 {
            self.color
        } else {
            px
        }
    }

    pub fn add_primitive(&mut self, p: Prim) {
        self.push_undo();
        let mut m = primitives::build(p, self.prim_size, self.prim_sides);
        let lo = m.bounds().map_or(Vec3::ZERO, |b| b.0);
        let t = self.cam.target;
        let off = Vec3::new((t.x * 2.0).round() / 2.0, -lo.y, (t.z * 2.0).round() / 2.0);
        for v in &mut m.verts {
            *v += off;
        }
        let oi = self.doc.add_object(p.label(), m);
        self.select_object(oi);
        self.tex_dirty = true;
        if !self.tool.is_transform() || self.tool == Tool::Select {
            self.tool = Tool::Move;
        }
        self.say(format!("{} adicionado", p.label()));
    }

    fn drop_empty_objects(&mut self) {
        self.doc.objects.retain(|o| !o.mesh.faces.is_empty());
    }

    pub fn delete_selected(&mut self) {
        if self.sel.is_empty(self.sel_mode) {
            return;
        }
        self.push_undo();
        match self.sel_mode {
            SelMode::Object => {
                for &o in self.sel.objects.iter().rev() {
                    self.doc.objects.remove(o);
                }
            }
            SelMode::Face => {
                for (o, fs) in self.sel.faces_by_obj(&self.doc, SelMode::Face) {
                    self.doc.objects[o].mesh.delete_faces(&fs.into_iter().collect());
                }
            }
            SelMode::Vertex => {
                for (o, vs) in self.sel.verts_by_obj(&self.doc, SelMode::Vertex) {
                    self.doc.objects[o].mesh.delete_verts(&vs.into_iter().collect());
                }
            }
            SelMode::Edge => {
                let mut per: BTreeMap<usize, HashSet<(u32, u32)>> = BTreeMap::new();
                for &(o, a, b) in &self.sel.edges {
                    per.entry(o).or_default().insert((a, b));
                }
                for (o, es) in per {
                    self.doc.objects[o].mesh.delete_edges(&es);
                }
            }
        }
        self.drop_empty_objects();
        self.sel.clear();
        self.say("Apagado");
    }

    pub fn duplicate_selected(&mut self) {
        if self.sel.is_empty(self.sel_mode) {
            return;
        }
        self.push_undo();
        match self.sel_mode {
            SelMode::Object => {
                let mut new = BTreeSet::new();
                for o in self.sel.objects.clone() {
                    let mut c = self.doc.objects[o].clone();
                    c.name = self.doc.unique_name(&c.name);
                    self.doc.objects.push(c);
                    new.insert(self.doc.objects.len() - 1);
                }
                self.sel.objects = new;
            }
            _ => {
                let faces = self.sel.faces_by_obj(&self.doc, self.sel_mode);
                self.sel.clear();
                for (o, fs) in faces {
                    let mesh = &mut self.doc.objects[o].mesh;
                    let mut part = Mesh { verts: mesh.verts.clone(), faces: fs.iter().map(|f| mesh.faces[*f].clone()).collect() };
                    part.compact();
                    let (_, fo) = mesh.append(&part);
                    self.sel.faces.extend((fo..mesh.faces.len()).map(|f| (o, f)));
                }
                self.sel_mode = SelMode::Face;
            }
        }
        self.tool = Tool::Move;
        self.say("Duplicado — arraste o gizmo para afastar a cópia");
    }

    fn extrude_edges(&mut self) {
        let mut per: BTreeMap<usize, Vec<(u32, u32)>> = BTreeMap::new();
        for &(o, a, b) in &self.sel.edges {
            per.entry(o).or_default().push((a, b));
        }
        self.push_undo();
        self.sel.clear();
        for (o, es) in per {
            // A face nova herda o tom da face vizinha.
            let neighbor = es.first().and_then(|(a, b)| self.doc.objects[o].mesh.faces.iter().position(|f| f.v.contains(a) && f.v.contains(b)));
            let color = neighbor.map_or(self.color, |f| self.face_color(o, f));
            let (faces, tips) = self.doc.objects[o].mesh.extrude_edges(&es, self.extrude_dist);
            let list: Vec<(usize, usize)> = faces.into_iter().map(|f| (o, f)).collect();
            self.doc.auto_uv(&list, color);
            self.sel.edges.extend(tips.into_iter().map(|(a, b)| (o, a, b)));
        }
        self.tool = Tool::Move;
        self.tex_dirty = true;
        self.say("Arestas extrudadas — arraste o gizmo para posicionar a nova borda");
    }

    /// Extruda e já deixa a ferramenta Escalar pronta para ajustar a ponta.
    pub fn extrude_and_scale(&mut self) {
        let before = self.sel.faces.len() + self.sel.edges.len();
        self.extrude();
        if before > 0 && self.tool == Tool::Move {
            self.tool = Tool::Scale;
            self.say("Extrudido — arraste o gizmo de escala para afinar ou alargar a ponta");
        }
    }

    pub fn extrude(&mut self) {
        if self.sel_mode == SelMode::Edge && !self.sel.edges.is_empty() {
            return self.extrude_edges();
        }
        let faces = self.sel.faces_by_obj(&self.doc, self.sel_mode);
        if faces.is_empty() || self.sel_mode == SelMode::Object {
            self.say("Extrudir: selecione faces (tecla 2) ou arestas de borda (tecla 3)");
            return;
        }
        self.push_undo();
        self.sel.clear();
        for (o, fs) in faces {
            let color = self.face_color(o, fs[0]);
            let mesh = &mut self.doc.objects[o].mesh;
            let n = fs.iter().map(|f| mesh.face_normal(*f)).sum::<Vec3>().normalize_or_zero();
            let (tops, sides) = mesh.extrude(&fs, n * self.extrude_dist);
            // Escala da ponta: afina (< 1) ou alarga (> 1) a face nova em volta do centro dela.
            let s = self.extrude_scale;
            if (s - 1.0).abs() > 1e-4 {
                let mut top_verts = BTreeSet::new();
                for &f in &tops {
                    top_verts.extend(mesh.faces[f].v.iter().copied());
                }
                let c = top_verts.iter().map(|v| mesh.verts[*v as usize]).sum::<Vec3>() / top_verts.len().max(1) as f32;
                // Escala só no plano da face: a altura da extrusão não muda.
                let scale = |p: Vec3| {
                    let d = p - c;
                    let along = n * d.dot(n);
                    c + along + (d - along) * s
                };
                let mut per = BTreeMap::new();
                per.insert(o, top_verts.clone());
                let locks = if self.lock_texel { self.doc.lock_faces(&per) } else { Vec::new() };
                let mesh = &mut self.doc.objects[o].mesh;
                for v in &top_verts {
                    mesh.verts[*v as usize] = scale(mesh.verts[*v as usize]);
                }
                if !locks.is_empty() {
                    self.doc.apply_locks(&locks);
                    self.doc.finalize_locks(&locks);
                }
            }
            let side_list: Vec<(usize, usize)> = sides.into_iter().map(|f| (o, f)).collect();
            self.doc.auto_uv(&side_list, color);
            self.sel.faces.extend(tops.into_iter().map(|f| (o, f)));
        }
        self.sel_mode = SelMode::Face;
        self.tool = Tool::Move;
        self.tex_dirty = true;
        self.say("Extrudido — arraste o gizmo para ajustar a altura");
    }

    pub fn inset(&mut self) {
        let faces = self.sel.faces_by_obj(&self.doc, self.sel_mode);
        if faces.is_empty() || self.sel_mode == SelMode::Object {
            self.say("Inset: selecione faces no modo Face (tecla 2)");
            return;
        }
        self.push_undo();
        self.sel.clear();
        for (o, fs) in faces {
            self.doc.objects[o].mesh.inset(&fs, self.inset_amount);
            self.sel.faces.extend(fs.into_iter().map(|f| (o, f)));
        }
        self.sel_mode = SelMode::Face;
        self.say("Inset aplicado");
    }

    pub fn subdivide(&mut self) {
        let faces = self.sel.faces_by_obj(&self.doc, self.sel_mode);
        if faces.is_empty() {
            self.say("Subdividir: selecione faces ou objetos");
            return;
        }
        self.push_undo();
        let object_mode = self.sel_mode == SelMode::Object;
        if !object_mode {
            self.sel.clear();
        }
        for (o, fs) in faces {
            let new = self.doc.objects[o].mesh.subdivide(&fs);
            if !object_mode {
                self.sel.faces.extend(new.into_iter().map(|f| (o, f)));
            }
        }
        if !object_mode {
            self.sel_mode = SelMode::Face;
        }
        self.say("Subdividido");
    }

    pub fn triangulate(&mut self) {
        let faces = self.sel.faces_by_obj(&self.doc, self.sel_mode);
        if faces.is_empty() {
            self.say("Triangular: selecione faces ou objetos");
            return;
        }
        self.push_undo();
        let object_mode = self.sel_mode == SelMode::Object;
        if !object_mode {
            self.sel.clear();
        }
        for (o, fs) in faces {
            let new = self.doc.objects[o].mesh.triangulate(&fs);
            if !object_mode {
                self.sel.faces.extend(new.into_iter().map(|f| (o, f)));
            }
        }
        self.say("Triangulado");
    }

    pub fn flip_normals(&mut self) {
        let faces = self.sel.faces_by_obj(&self.doc, self.sel_mode);
        if faces.is_empty() {
            self.say("Inverter: selecione faces ou objetos");
            return;
        }
        self.push_undo();
        for (o, fs) in faces {
            self.doc.objects[o].mesh.flip(&fs);
        }
        self.say("Normais invertidas");
    }

    pub fn merge_center(&mut self) {
        let verts = self.sel.verts_by_obj(&self.doc, self.sel_mode);
        if self.sel_mode == SelMode::Object || verts.values().all(|v| v.len() < 2) {
            self.say("Mesclar: selecione 2 ou mais vértices (tecla 4)");
            return;
        }
        self.push_undo();
        for (o, vs) in verts {
            if vs.len() < 2 {
                continue;
            }
            let mesh = &mut self.doc.objects[o].mesh;
            let list: Vec<u32> = vs.into_iter().collect();
            let c = list.iter().map(|v| mesh.verts[*v as usize]).sum::<Vec3>() / list.len() as f32;
            mesh.merge_verts(&list, c);
        }
        self.drop_empty_objects();
        self.sel.clear();
        self.say("Vértices mesclados no centro");
    }

    /// Solda vértices próximos nos objetos da seleção (ou em todos).
    pub fn weld(&mut self) {
        let mut objs: Vec<usize> = self.sel.verts_by_obj(&self.doc, self.sel_mode).keys().copied().collect();
        if objs.is_empty() {
            objs = (0..self.doc.objects.len()).collect();
        }
        self.push_undo();
        let (mut merged, mut removed) = (0, 0);
        for o in objs {
            let mesh = &mut self.doc.objects[o].mesh;
            merged += mesh.weld(self.weld_dist, None);
            if self.join_clean {
                removed += mesh.remove_internal_faces();
                removed += self.doc.optimize_object(o, true);
            }
        }
        self.drop_empty_objects();
        self.sel.clear();
        self.tex_dirty = true;
        if merged + removed == 0 {
            self.history.discard_last();
            self.say("Soldar: nada a menos da distância configurada");
        } else {
            self.say(format!("Soldados {merged} vértices, {removed} faces eliminadas"));
        }
    }

    /// Junta os objetos selecionados em um só. Com "Otimizar ao unir": sólidos que
    /// se tocam são fundidos de verdade (o interior some), as emendas são soldadas
    /// e as faces no mesmo plano viram uma só, levando a pintura junto.
    pub fn join_objects(&mut self) {
        if self.sel_mode != SelMode::Object || self.sel.objects.len() < 2 {
            self.say("Unir: selecione 2 ou mais objetos (Shift+clique no modo Objeto)");
            return;
        }
        self.push_undo();
        let list: Vec<usize> = self.sel.objects.iter().copied().collect();
        let keep = self.primary.filter(|p| list.contains(p)).unwrap_or(list[0]);
        let before: usize = list.iter().map(|o| self.doc.objects[*o].mesh.faces.len()).sum();
        let mut acc = self.doc.objects[keep].mesh.clone();
        let mut fused = 0;
        for &o in &list {
            if o == keep {
                continue;
            }
            let other = &self.doc.objects[o].mesh;
            let touching = match (acc.bounds(), other.bounds()) {
                (Some((al, ah)), Some((bl, bh))) => (0..3).all(|k| al[k] <= bh[k] + 1e-4 && bl[k] <= ah[k] + 1e-4),
                _ => false,
            };
            if self.join_clean && touching && acc.is_solid() && other.is_solid() {
                let r = csg::boolean(&acc, other, BoolOp::Union);
                let (va, vb, vr) = (acc.volume(), other.volume(), r.volume());
                // Só aceita a fusão se o resultado for um sólido coerente.
                if r.is_solid() && vr >= va.max(vb) - 1e-3 && vr <= va + vb + 1e-3 {
                    acc = r;
                    fused += 1;
                    continue;
                }
            }
            acc.append(other);
        }
        let mut merged = 0;
        if self.join_clean {
            merged = acc.weld(self.weld_dist, None);
            acc.remove_internal_faces();
        }
        self.doc.objects[keep].mesh = acc;
        if self.join_clean {
            self.doc.optimize_object(keep, true);
        }
        let after = self.doc.objects[keep].mesh.faces.len();
        let name = self.doc.objects[keep].name.clone();
        for &o in list.iter().rev() {
            if o != keep {
                self.doc.objects.remove(o);
            }
        }
        let idx = self.doc.objects.iter().position(|o| o.name == name).unwrap_or(0);
        self.select_object(idx);
        self.tex_dirty = true;
        if self.join_clean {
            self.say(format!("Unidos em \"{name}\": de {before} para {after} faces ({fused} sólidos fundidos, {merged} vértices soldados)"));
        } else {
            self.say(format!("Unidos em \"{name}\" sem otimizar: {after} faces"));
        }
    }

    /// Reduz as faces dos objetos selecionados (ou de todos) sem mudar forma nem pintura.
    pub fn optimize_selected(&mut self) {
        let mut objs: Vec<usize> = self.sel.verts_by_obj(&self.doc, self.sel_mode).keys().copied().collect();
        if objs.is_empty() {
            objs = (0..self.doc.objects.len()).collect();
        }
        self.push_undo();
        let (mut before, mut after, mut welded) = (0, 0, 0);
        for o in objs {
            before += self.doc.objects[o].mesh.faces.len();
            let mesh = &mut self.doc.objects[o].mesh;
            welded += mesh.weld(self.weld_dist, None);
            mesh.remove_internal_faces();
            self.doc.optimize_object(o, true);
            after += self.doc.objects[o].mesh.faces.len();
        }
        self.drop_empty_objects();
        self.sel.sanitize(&self.doc);
        if self.sel_mode != SelMode::Object {
            self.sel.clear();
        }
        self.tex_dirty = true;
        if before == after && welded == 0 {
            self.history.discard_last();
            self.say("Otimizar: a malha já está no mínimo de faces");
        } else {
            self.say(format!("Malha otimizada: de {before} para {after} faces, {welded} vértices soldados"));
        }
    }

    /// Cria a outra metade dos objetos selecionados, espelhada pelo plano que passa
    /// pela origem, e solda as duas metades. As duas usam a mesma pintura.
    pub fn mirror_copy(&mut self, axis: usize) {
        if self.sel_mode != SelMode::Object || self.sel.objects.is_empty() {
            self.say("Espelhar cópia: selecione objetos (tecla 1)");
            return;
        }
        let name = ["X", "Y", "Z"][axis];
        let list: Vec<usize> = self.sel.objects.iter().copied().collect();
        for &o in &list {
            if let Some((lo, hi)) = self.doc.objects[o].mesh.bounds() {
                if lo[axis] < -1e-4 && hi[axis] > 1e-4 {
                    self.say(format!(
                        "Espelhar cópia: \"{}\" atravessa o plano {name} = 0. Deixe o objeto inteiro de um lado só (encostado em {name} = 0 para as metades se soldarem).",
                        self.doc.objects[o].name
                    ));
                    return;
                }
            }
        }
        self.push_undo();
        let mut removed = 0;
        for &o in &list {
            let mesh = &mut self.doc.objects[o].mesh;
            let mut copy = mesh.clone();
            for v in &mut copy.verts {
                v[axis] = -v[axis];
            }
            let all: Vec<usize> = (0..copy.faces.len()).collect();
            copy.flip(&all);
            mesh.append(&copy);
            mesh.weld(self.weld_dist, None);
            removed += mesh.remove_internal_faces();
            mesh.merge_coplanar();
        }
        self.drop_empty_objects();
        self.sel.sanitize(&self.doc);
        self.say(format!("Cópia espelhada em {name} criada e soldada ({removed} faces internas removidas). As duas metades compartilham a pintura."));
    }

    pub fn separate(&mut self) {
        let faces = self.sel.faces_by_obj(&self.doc, self.sel_mode);
        if faces.is_empty() || self.sel_mode == SelMode::Object {
            self.say("Separar: selecione faces no modo Face");
            return;
        }
        self.push_undo();
        let mut new_objs = Vec::new();
        for (o, fs) in faces {
            let mesh = &mut self.doc.objects[o].mesh;
            let mut part = Mesh { verts: mesh.verts.clone(), faces: fs.iter().map(|f| mesh.faces[*f].clone()).collect() };
            part.compact();
            mesh.delete_faces(&fs.into_iter().collect());
            let name = self.doc.unique_name(&format!("{} parte", self.doc.objects[o].name));
            new_objs.push(Object { name, mesh: part, visible: true });
        }
        let names: Vec<String> = new_objs.iter().map(|o| o.name.clone()).collect();
        self.doc.objects.extend(new_objs);
        self.drop_empty_objects();
        self.sel.clear();
        self.sel_mode = SelMode::Object;
        for (i, o) in self.doc.objects.iter().enumerate() {
            if names.contains(&o.name) {
                self.sel.objects.insert(i);
            }
        }
        self.say("Faces separadas em um novo objeto");
    }

    pub fn make_face(&mut self) {
        let verts = self.sel.verts_by_obj(&self.doc, self.sel_mode);
        if self.sel_mode == SelMode::Object || self.sel_mode == SelMode::Face || verts.values().all(|v| v.len() < 3) {
            self.say("Criar face: selecione 3+ vértices ou 2 arestas do mesmo objeto");
            return;
        }
        self.push_undo();
        let mut made = Vec::new();
        for (o, vs) in verts {
            if vs.len() < 3 {
                continue;
            }
            let list: Vec<u32> = vs.into_iter().collect();
            if let Some(f) = self.doc.objects[o].mesh.make_face(&list) {
                made.push((o, f));
            }
        }
        if made.is_empty() {
            self.history.discard_last();
            self.say("Não deu para criar a face (vértices alinhados?)");
            return;
        }
        let color = self.color;
        self.doc.auto_uv(&made, color);
        self.sel.clear();
        self.sel.faces.extend(made);
        self.sel_mode = SelMode::Face;
        self.tex_dirty = true;
        self.say("Face criada");
    }

    pub fn split_edges(&mut self) {
        if self.sel_mode != SelMode::Edge || self.sel.edges.is_empty() {
            self.say("Dividir aresta: selecione arestas (tecla 3)");
            return;
        }
        self.push_undo();
        let mut per: BTreeMap<usize, Vec<(u32, u32)>> = BTreeMap::new();
        for &(o, a, b) in &self.sel.edges {
            per.entry(o).or_default().push((a, b));
        }
        self.sel.clear();
        for (o, es) in per {
            let new = self.doc.objects[o].mesh.split_edges(&es);
            self.sel.verts.extend(new.into_iter().map(|v| (o, v)));
        }
        self.sel_mode = SelMode::Vertex;
        self.say("Arestas divididas — os vértices novos ficaram selecionados");
    }

    pub fn connect_verts(&mut self) {
        let list: Vec<(usize, u32)> = self.sel.verts.iter().copied().collect();
        if self.sel_mode != SelMode::Vertex || list.len() != 2 || list[0].0 != list[1].0 {
            self.say("Conectar: selecione exatamente 2 vértices da mesma face");
            return;
        }
        self.push_undo();
        if self.doc.objects[list[0].0].mesh.connect_verts(list[0].1, list[1].1) {
            self.say("Face cortada entre os dois vértices");
        } else {
            self.history.discard_last();
            self.say("Conectar: os vértices precisam estar na mesma face e não ser vizinhos");
        }
    }

    pub fn boolean(&mut self, op: BoolOp) {
        if self.sel_mode != SelMode::Object || self.sel.objects.len() != 2 {
            self.say("Booleana: selecione exatamente 2 objetos (o primeiro clicado é o principal)");
            return;
        }
        let list: Vec<usize> = self.sel.objects.iter().copied().collect();
        let a = self.primary.filter(|p| list.contains(p)).unwrap_or(list[0]);
        let b = if list[0] == a { list[1] } else { list[0] };
        self.push_undo();
        let result = csg::boolean(&self.doc.objects[a].mesh, &self.doc.objects[b].mesh, op);
        if result.faces.is_empty() {
            self.history.discard_last();
            self.say("Booleana: o resultado ficou vazio, nada foi alterado");
            return;
        }
        let name = self.doc.objects[a].name.clone();
        let faces = result.faces.len();
        self.doc.objects[a].mesh = result;
        self.doc.objects.remove(b);
        let idx = self.doc.objects.iter().position(|o| o.name == name).unwrap_or(0);
        self.select_object(idx);
        let what = match op {
            BoolOp::Union => "União",
            BoolOp::Subtract => "Subtração",
            BoolOp::Intersect => "Interseção",
        };
        self.say(format!("{what} concluída: \"{name}\" agora tem {faces} faces"));
    }

    /// Aplica uma transformação aos vértices selecionados, mantendo o tamanho do
    /// pixel nas faces que esticarem. Devolve false se não havia seleção.
    fn transform_selection(&mut self, f: impl Fn(Vec3) -> Vec3) -> bool {
        let verts = self.sel.verts_by_obj(&self.doc, self.sel_mode);
        if verts.is_empty() {
            return false;
        }
        self.push_undo();
        let locks = if self.lock_texel { self.doc.lock_faces(&verts) } else { Vec::new() };
        for (o, vs) in &verts {
            for v in vs {
                let p = &mut self.doc.objects[*o].mesh.verts[*v as usize];
                *p = f(*p);
            }
        }
        if !locks.is_empty() {
            self.doc.apply_locks(&locks);
            if self.doc.finalize_locks(&locks) {
                self.tex_dirty = true;
            }
        }
        true
    }

    fn selection_center(&self) -> Option<Vec3> {
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for (o, vs) in self.sel.verts_by_obj(&self.doc, self.sel_mode) {
            for v in vs {
                let p = self.doc.objects[o].mesh.verts[v as usize];
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        (lo.x <= hi.x).then(|| (lo + hi) * 0.5)
    }

    pub fn snap_to_grid(&mut self) {
        let g = self.grid_step;
        if self.transform_selection(|p| (p / g).round() * g) {
            self.say(format!("Vértices encaixados na grade de {g}"));
        } else {
            self.say("Encaixar na grade: selecione algo primeiro");
        }
    }

    /// Empurra a seleção um passo de grade na direção dada.
    pub fn nudge(&mut self, dir: Vec3) {
        let d = dir * self.grid_step;
        if self.transform_selection(|p| p + d) {
            self.say(format!("Movido {:+.3}  {:+.3}  {:+.3}", d.x, d.y, d.z));
        }
    }

    /// Gira a seleção 90° em torno do próprio centro (eixo 1 = em pé, 0 = tombar).
    pub fn rotate90(&mut self, axis: usize) {
        let Some(c) = self.selection_center() else {
            self.say("Girar 90°: selecione algo primeiro");
            return;
        };
        let q = glam::Quat::from_axis_angle([Vec3::X, Vec3::Y, Vec3::Z][axis], std::f32::consts::FRAC_PI_2);
        // Arredonda para não acumular erro de ponto flutuante a cada giro.
        let fix = |v: Vec3| (v * 4096.0).round() / 4096.0;
        self.transform_selection(|p| fix(c + q * (p - c)));
        self.say(if axis == 1 { "Girado 90°" } else { "Tombado 90°" });
    }

    /// Escala a seleção em torno do próprio centro.
    pub fn scale_selection(&mut self, s: Vec3) {
        let Some(c) = self.selection_center() else { return };
        self.transform_selection(|p| c + (p - c) * s);
    }

    pub fn mirror(&mut self, axis: usize) {
        let verts = self.sel.verts_by_obj(&self.doc, self.sel_mode);
        let Some(c) = self.selection_center() else {
            self.say("Espelhar: selecione algo primeiro");
            return;
        };
        self.push_undo();
        for (o, vs) in &verts {
            let mesh = &mut self.doc.objects[*o].mesh;
            for v in vs {
                let p = &mut mesh.verts[*v as usize];
                p[axis] = 2.0 * c[axis] - p[axis];
            }
            let flip: Vec<usize> = mesh.faces.iter().enumerate().filter(|(_, f)| f.v.iter().all(|i| vs.contains(i))).map(|(i, _)| i).collect();
            mesh.flip(&flip);
        }
        self.say(format!("Espelhado no eixo {}", ["X", "Y", "Z"][axis]));
    }

    pub fn clear_unused_pixels(&mut self) {
        self.push_undo();
        let n = self.doc.clear_unused_pixels();
        if n == 0 {
            self.history.discard_last();
            self.say("Não há pixels fora das faces");
        } else {
            self.tex_dirty = true;
            self.say(format!("{n} pixels fora das faces foram apagados"));
        }
    }

    /// Refaz a UV das faces selecionadas com densidade de pixel uniforme.
    pub fn auto_uv_selected(&mut self) {
        let faces = self.sel.face_list(&self.doc, self.sel_mode);
        if faces.is_empty() {
            self.say("Refazer UV: selecione faces ou objetos");
            return;
        }
        self.push_undo();
        for f in faces {
            let color = self.face_color(f.0, f.1);
            self.doc.auto_uv(&[f], color);
        }
        self.tex_dirty = true;
        self.say("UV refeita: cada face ganhou um retângulo próprio na textura");
    }

    pub fn rotate_uv(&mut self) {
        let faces = self.sel.face_list(&self.doc, self.sel_mode);
        if faces.is_empty() {
            self.say("Girar UV: selecione faces");
            return;
        }
        self.push_undo();
        for (o, f) in faces {
            self.doc.objects[o].mesh.faces[f].uv.rotate_left(1);
        }
        self.say("UV girada");
    }

    pub fn flip_uv(&mut self, vertical: bool) {
        let faces = self.sel.face_list(&self.doc, self.sel_mode);
        if faces.is_empty() {
            self.say("Espelhar UV: selecione faces");
            return;
        }
        self.push_undo();
        for (o, f) in faces {
            let face = &mut self.doc.objects[o].mesh.faces[f];
            let (lo, hi) = face.uv_bounds();
            for uv in &mut face.uv {
                if vertical {
                    uv.y = lo.y + hi.y - uv.y;
                } else {
                    uv.x = lo.x + hi.x - uv.x;
                }
            }
        }
        self.say("UV espelhada");
    }

    /// Enquadra a câmera na seleção (ou em tudo).
    pub fn frame_view(&mut self) {
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        let verts = self.sel.verts_by_obj(&self.doc, self.sel_mode);
        if verts.is_empty() {
            for o in self.doc.objects.iter().filter(|o| o.visible) {
                if let Some((a, b)) = o.mesh.bounds() {
                    lo = lo.min(a);
                    hi = hi.max(b);
                }
            }
        } else {
            for (o, vs) in verts {
                for v in vs {
                    let p = self.doc.objects[o].mesh.verts[v as usize];
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
            }
        }
        if lo.x > hi.x {
            return;
        }
        self.cam.target = (lo + hi) * 0.5;
        self.cam.dist = self.cam.fit_dist((hi - lo).length() * 0.5, self.view_aspect);
    }
}
