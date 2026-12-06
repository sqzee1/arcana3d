//! 3D viewport: navigation, selection, gizmos, direct painting on the model and tiles.

use crate::app::{App, Drag, Elem, FillMode, PaintMark, Tool};
use crate::camera::View;
use crate::doc::SelMode;
use crate::mesh::{edge_key, face_basis, Face, Hit};
use crate::render::{MeshVertex, OverlayVertex, Scene};
use eframe::egui::{self, Color32, PointerButton, Pos2, Rect, Sense, Stroke};
use glam::{Quat, Vec2, Vec3};
use std::f32::consts::{PI, TAU};

const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];
const AXIS_COLORS: [Color32; 3] = [Color32::from_rgb(236, 88, 88), Color32::from_rgb(120, 204, 88), Color32::from_rgb(88, 146, 244)];
const AXIS_NAMES: [&str; 3] = ["X", "Y", "Z"];
const GIZMO_PX: f32 = 84.0;
const ORANGE: [f32; 4] = [1.0, 0.56, 0.12, 1.0];

/// Converts an sRGB color (0..1) to the linear space used by the render target.
fn lin(c: [f32; 4]) -> [f32; 4] {
    [c[0].powf(2.2), c[1].powf(2.2), c[2].powf(2.2), c[3]]
}

fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> (f32, f32) {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    ((a + ab * t).distance(p), t)
}

fn ring_point(pivot: Vec3, axis: usize, l: f32, t: f32) -> Vec3 {
    let a = AXES[(axis + 1) % 3];
    let b = AXES[(axis + 2) % 3];
    pivot + (a * t.cos() + b * t.sin()) * l
}

impl App {
    pub fn viewport_ui(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        if rect.width() < 8.0 || rect.height() < 8.0 {
            return;
        }
        let (pointer, mods, scroll, pinch, pressed, down, released, origin, rmb) = ui.input(|i| {
            (
                i.pointer.hover_pos(),
                i.modifiers,
                i.smooth_scroll_delta.y,
                i.zoom_delta(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.press_origin(),
                i.pointer.secondary_down(),
            )
        });

        if resp.dragged_by(PointerButton::Secondary) {
            let d = resp.drag_delta();
            if mods.shift {
                self.cam.pan(d.x, d.y, rect.height());
            } else if mods.alt != self.rmb_orbit {
                self.cam.orbit(d.x, d.y);
            } else {
                self.cam.look(d.x, d.y);
            }
        }
        if resp.dragged_by(PointerButton::Middle) {
            let d = resp.drag_delta();
            self.cam.pan(d.x, d.y, rect.height());
        }
        if resp.hovered() || resp.is_pointer_button_down_on() {
            if scroll != 0.0 && rmb {
                // Right button held + wheel: changes the fly speed (WASD).
                self.fly_speed = (self.fly_speed * (scroll * 0.004).exp()).clamp(0.5, 60.0);
                self.status = trf!("Camera speed: {:.1}", "Velocidade da câmera: {:.1}", self.fly_speed);
            } else if scroll != 0.0 {
                self.cam.zoom((-scroll * 0.0025).exp());
            }
            if pinch != 1.0 {
                self.cam.zoom(1.0 / pinch);
            }
        }

        self.view_aspect = rect.width() / rect.height().max(1.0);
        self.viewport_rect = rect;
        let view = View::new(&self.cam, rect);
        let over = resp.hovered() || resp.is_pointer_button_down_on();
        self.hover = None;
        self.hover_elem = None;
        self.tile_preview = None;
        if let Some(p) = pointer.filter(|p| over && rect.contains(*p)) {
            let (ro, rd) = view.ray(p);
            self.hover = self.doc.raycast(ro, rd, self.cull);
            if self.tool.is_transform() && matches!(self.drag, Drag::None) && !down && self.gizmo_hit(&view, p).is_none() {
                self.hover_elem = self.element_at(&view, p);
            }
            if self.tool == Tool::TileDraw && !mods.command && !mods.alt {
                self.tile_preview = self.tile_cell(&view, p).map(|c| c.0);
            }
        }

        if let Some(s) = self.test_stroke.take() {
            let at = |x: f32, y: f32| rect.min + egui::vec2(rect.width() * x, rect.height() * y);
            let (a, b) = (at(s[0], s[1]), at(s[2], s[3]));
            self.push_undo();
            for i in 0..=200 {
                let p = a + (b - a) * (i as f32 / 200.0);
                if self.tool == Tool::TileDraw {
                    if let Some((c, _)) = self.tile_cell(&view, p) {
                        self.put_tile(c);
                    }
                } else {
                    self.paint_at(&view, p);
                }
            }
        }

        if self.tool.is_transform() {
            self.handle_transform(&resp, &view, pointer, origin, mods);
        } else if self.tool.is_paint() {
            self.handle_paint(&view, pointer, mods, pressed && over, down, released);
        } else {
            self.handle_tile(&view, pointer, mods, pressed && over, down, released);
        }

        let ppp = ui.ctx().pixels_per_point();
        let scene = self.build_scene(&view, ppp);
        let size = ((rect.width() * ppp).round() as u32, (rect.height() * ppp).round() as u32);
        let painter = ui.painter_at(rect);
        match (frame.wgpu_render_state(), self.renderer.as_mut()) {
            (Some(rs), Some(r)) => {
                if self.tex_dirty {
                    r.upload_atlas(rs, &self.doc.tex);
                    self.tex_dirty = false;
                }
                r.render(rs, size, &scene);
                if let Some(id) = r.viewport_tex {
                    painter.image(id, rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
            }
            _ => {
                painter.rect_filled(rect, 0.0, Color32::from_rgb(40, 20, 20));
                painter.text(rect.center(), egui::Align2::CENTER_CENTER, tr!("GPU unavailable (wgpu failed to start)", "GPU indisponível (wgpu não iniciou)"), egui::FontId::proportional(16.0), Color32::WHITE);
            }
        }

        self.draw_gizmo(&painter, &view);
        // Straight-line guide (Shift) from the last painted pixel.
        if matches!(self.tool, Tool::Pencil | Tool::Eraser) && mods.shift && self.hover.is_some() {
            if let (Some(m), Some(p)) = (self.last_paint, pointer) {
                if let Some(a) = view.project(m.pos) {
                    painter.line_segment([a, p], Stroke::new(3.0_f32, Color32::from_black_alpha(150)));
                    painter.line_segment([a, p], Stroke::new(1.2_f32, Color32::WHITE));
                }
            }
        }
        if let (Drag::BoxSel { start }, Some(p)) = (&self.drag, pointer) {
            let r = Rect::from_two_pos(*start, p);
            painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(255, 160, 40, 28));
            painter.rect_stroke(r, 0.0, Stroke::new(1.0_f32, Color32::from_rgb(255, 170, 60)), egui::StrokeKind::Inside);
        }
        self.view_buttons(ui, rect);
    }

    fn view_buttons(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let theme = *self.theme();
        // Floating bar on the left: selection mode.
        let left = Rect::from_min_size(rect.left_top() + egui::vec2(10.0, 10.0), egui::vec2(300.0, 32.0));
        let mut lc = ui.new_child(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::left_to_right(egui::Align::Center)));
        egui::Frame::new().fill(crate::theme::c(theme.header).gamma_multiply(0.92)).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::same(4)).show(&mut lc, |ui| {
            let mut mode = self.sel_mode;
            let items = [
                (SelMode::Object, tr!("Object", "Objeto"), tr!("Select whole objects (key 1)", "Selecionar objetos inteiros (tecla 1)")),
                (SelMode::Face, tr!("Face", "Face"), tr!("Select faces (key 2)", "Selecionar faces (tecla 2)")),
                (SelMode::Edge, tr!("Edge", "Aresta"), tr!("Select edges (key 3)", "Selecionar arestas (tecla 3)")),
                (SelMode::Vertex, tr!("Vertex", "Vértice"), tr!("Select vertices (key 4)", "Selecionar vértices (tecla 4)")),
            ];
            if crate::ui::segmented(ui, &theme, &mut mode, &items, 280.0) {
                self.set_mode(mode);
            }
        });
        let area = Rect::from_min_size(rect.right_top() + egui::vec2(-400.0, 10.0), egui::vec2(390.0, 32.0));
        let mut outer = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::right_to_left(egui::Align::Center)));
        egui::Frame::new().fill(crate::theme::c(theme.header).gamma_multiply(0.92)).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::same(4)).show(&mut outer, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let ortho = if self.cam.ortho { tr!("Orthographic", "Ortográfica") } else { tr!("Perspective", "Perspectiva") };
            if ui.button(ortho).on_hover_text(tr!("Toggles between perspective and orthographic", "Alterna entre perspectiva e ortográfica")).clicked() {
                self.cam.ortho = !self.cam.ortho;
            }
            if ui.button(tr!("Top", "Topo")).clicked() {
                self.cam.yaw = 0.0;
                self.cam.pitch = 1.57;
            }
            if ui.button(tr!("Side", "Lado")).clicked() {
                self.cam.yaw = PI / 2.0;
                self.cam.pitch = 0.0;
            }
            if ui.button(tr!("Front", "Frente")).clicked() {
                self.cam.yaw = 0.0;
                self.cam.pitch = 0.0;
            }
            if ui.button(tr!("Frame", "Enquadrar")).on_hover_text(tr!("Centers the camera on the selection (F)", "Centraliza a câmera na seleção (F)")).clicked() {
                self.frame_view();
            }
        });
    }

    // ---------------------------------------------------------------- selection and gizmo

    fn gizmo_pivot(&self) -> Option<Vec3> {
        if let Drag::Gizmo { pivot, .. } = &self.drag {
            if self.tool != Tool::Move {
                return Some(*pivot);
            }
        }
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

    /// Which gizmo handle is under the pointer: Some(None) = center, Some(Some(axis)).
    fn gizmo_hit(&self, view: &View, pos: Pos2) -> Option<Option<usize>> {
        let pivot = self.gizmo_pivot()?;
        let c = view.project(pivot)?;
        let l = GIZMO_PX * view.world_per_point(pivot);
        let mut best: Option<(f32, usize)> = None;
        match self.tool {
            Tool::Move | Tool::Scale => {
                if c.distance(pos) < 11.0 {
                    return Some(None);
                }
                for k in 0..3 {
                    if let Some(e) = view.project(pivot + AXES[k] * l) {
                        let d = seg_dist(pos, c, e).0;
                        if d < 10.0 && best.map_or(true, |b| d < b.0) {
                            best = Some((d, k));
                        }
                    }
                }
            }
            Tool::Rotate => {
                for k in 0..3 {
                    let pts: Vec<Pos2> = (0..=48).filter_map(|i| view.project(ring_point(pivot, k, l, TAU * i as f32 / 48.0))).collect();
                    for w in pts.windows(2) {
                        let d = seg_dist(pos, w[0], w[1]).0;
                        if d < 9.0 && best.map_or(true, |b| d < b.0) {
                            best = Some((d, k));
                        }
                    }
                }
            }
            _ => {}
        }
        best.map(|b| Some(b.1))
    }

    fn handle_transform(&mut self, resp: &egui::Response, view: &View, pointer: Option<Pos2>, origin: Option<Pos2>, mods: egui::Modifiers) {
        if resp.drag_started() && resp.dragged_by(PointerButton::Primary) {
            let start = origin.or(pointer).unwrap_or(view.rect.center());
            match self.gizmo_hit(view, start) {
                Some(handle) => {
                    let pivot = self.gizmo_pivot().unwrap_or(Vec3::ZERO);
                    let mut orig = Vec::new();
                    let verts = self.sel.verts_by_obj(&self.doc, self.sel_mode);
                    for (o, vs) in &verts {
                        for v in vs {
                            orig.push((*o, *v, self.doc.objects[*o].mesh.verts[*v as usize]));
                        }
                    }
                    self.push_undo();
                    let locks = if self.lock_texel { self.doc.lock_faces(&verts) } else { Vec::new() };
                    // With few locked faces the texture can be rebuilt on every frame of the drag.
                    let live = (locks.len() as u64) * (self.doc.tex.w as u64 * self.doc.tex.h as u64) <= 8_000_000;
                    self.drag =
                        Drag::Gizmo { handle, start, pivot, orig, changed: false, locks, live, tex0: self.doc.tex.clone(), allocs0: self.doc.allocs.clone() };
                }
                None => self.drag = Drag::BoxSel { start },
            }
        }
        if resp.dragged_by(PointerButton::Primary) {
            if let Some(p) = pointer {
                self.gizmo_update(view, p, mods);
            }
        }
        if resp.drag_stopped_by(PointerButton::Primary) {
            match std::mem::replace(&mut self.drag, Drag::None) {
                Drag::Gizmo { changed, locks, live, tex0, allocs0, .. } => {
                    if !changed {
                        self.doc.tex = tex0;
                        self.doc.allocs = allocs0;
                        self.doc.apply_locks(&locks);
                        self.history.discard_last();
                        self.tex_dirty = true;
                    } else if !locks.is_empty() && !live && self.doc.finalize_locks(&locks) {
                        self.tex_dirty = true;
                    }
                }
                Drag::BoxSel { start } => {
                    if let Some(p) = pointer.or(resp.interact_pointer_pos()) {
                        self.box_select(view, Rect::from_two_pos(start, p), mods.shift);
                    }
                }
                other => self.drag = other,
            }
        }
        if resp.clicked_by(PointerButton::Primary) {
            if let Some(p) = pointer.or(resp.interact_pointer_pos()) {
                self.pick(view, p, mods.shift);
            }
        }
    }

    fn gizmo_update(&mut self, view: &View, p: Pos2, mods: egui::Modifiers) {
        let mut drag = std::mem::replace(&mut self.drag, Drag::None);
        if let Drag::Gizmo { handle, start, pivot, orig, changed, locks, live, tex0, allocs0 } = &mut drag {
            let (handle, start, pivot) = (*handle, *start, *pivot);
            let snap = self.snap != mods.command;
            let l = GIZMO_PX * view.world_per_point(pivot);
            let d = p - start;
            // How far the pointer moved along the projected axis, in "handle lengths".
            let along = |k: usize| -> f32 {
                match (view.project(pivot), view.project(pivot + AXES[k] * l)) {
                    (Some(c), Some(e)) => {
                        let a = e - c;
                        d.dot(a) / a.length_sq().max(1e-4)
                    }
                    _ => 0.0,
                }
            };
            let step = self.grid_step;
            let msg;
            let f: Box<dyn Fn(Vec3) -> Vec3> = match (self.tool, handle) {
                (Tool::Move, Some(k)) => {
                    let mut amount = along(k) * l;
                    if snap {
                        amount = (amount / step).round() * step;
                    }
                    msg = trf!("Move {}: {:+.3}", "Mover {}: {:+.3}", AXIS_NAMES[k], amount);
                    let delta = AXES[k] * amount;
                    Box::new(move |q| q + delta)
                }
                (Tool::Move, None) => {
                    let wpp = view.world_per_point(pivot);
                    let mut delta = view.right * d.x * wpp - view.up * d.y * wpp;
                    if snap {
                        delta = (delta / step).round() * step;
                    }
                    msg = trf!("Move: {:+.3}  {:+.3}  {:+.3}", "Mover: {:+.3}  {:+.3}  {:+.3}", delta.x, delta.y, delta.z);
                    Box::new(move |q| q + delta)
                }
                (Tool::Rotate, Some(k)) => {
                    let c = view.project(pivot).unwrap_or(start);
                    let a0 = (start.y - c.y).atan2(start.x - c.x);
                    let a1 = (p.y - c.y).atan2(p.x - c.x);
                    let mut ang = a1 - a0;
                    while ang > PI {
                        ang -= TAU;
                    }
                    while ang < -PI {
                        ang += TAU;
                    }
                    if AXES[k].dot(view.eye - pivot) > 0.0 {
                        ang = -ang;
                    }
                    if snap {
                        let s = self.angle_step.to_radians();
                        ang = (ang / s).round() * s;
                    }
                    msg = trf!("Rotate {}: {:+.1}°", "Girar {}: {:+.1}°", AXIS_NAMES[k], ang.to_degrees());
                    let q = Quat::from_axis_angle(AXES[k], ang);
                    Box::new(move |v| pivot + q * (v - pivot))
                }
                (Tool::Scale, handle) => {
                    let mut factor = match handle {
                        Some(k) => 1.0 + along(k),
                        None => 1.0 + (d.x - d.y) / 120.0,
                    };
                    if snap {
                        factor = (factor / 0.125).round() * 0.125;
                    }
                    let factor = factor.max(0.01);
                    let mut s = Vec3::ONE;
                    match handle {
                        Some(k) => {
                            s[k] = factor;
                            msg = trf!("Scale {}: {:.3}×", "Escalar {}: {:.3}×", AXIS_NAMES[k], factor);
                        }
                        None => {
                            s = Vec3::splat(factor);
                            msg = trf!("Scale: {:.3}×", "Escalar: {:.3}×", factor);
                        }
                    }
                    Box::new(move |v| pivot + (v - pivot) * s)
                }
                _ => {
                    msg = String::new();
                    Box::new(|v| v)
                }
            };
            for (o, v, p0) in orig.iter() {
                let np = f(*p0);
                if np != *p0 {
                    *changed = true;
                }
                self.doc.objects[*o].mesh.verts[*v as usize] = np;
            }
            if !locks.is_empty() {
                if *live {
                    self.doc.tex = tex0.clone();
                    self.doc.allocs = allocs0.clone();
                }
                self.doc.apply_locks(locks);
                if *live {
                    self.doc.finalize_locks(locks);
                    self.tex_dirty = true;
                }
            }
            self.status = msg;
        }
        self.drag = drag;
    }

    fn occluded(&self, view: &View, p: Vec3) -> bool {
        let Some(s) = view.project(p) else { return true };
        let (ro, rd) = view.ray(s);
        let d = (p - ro).length();
        self.doc.raycast(ro, rd, false).map_or(false, |(_, h)| h.t < d - 0.01 - d * 0.003)
    }

    /// Element (of the current selection mode) under the pointer.
    fn element_at(&self, view: &View, pos: Pos2) -> Option<Elem> {
        let (ro, rd) = view.ray(pos);
        match self.sel_mode {
            SelMode::Object => self.doc.raycast(ro, rd, self.cull).map(|(o, _)| Elem::Object(o)),
            SelMode::Face => self.doc.raycast(ro, rd, self.cull).map(|(o, h)| Elem::Face(o, h.face)),
            SelMode::Vertex => {
                let mut best: Option<(f32, Elem)> = None;
                for (oi, o) in self.doc.objects.iter().enumerate().filter(|(_, o)| o.visible) {
                    for (vi, v) in o.mesh.verts.iter().enumerate() {
                        if let Some(s) = view.project(*v) {
                            let d = s.distance(pos);
                            if d < 12.0 && best.map_or(true, |b| d < b.0) && !self.occluded(view, *v) {
                                best = Some((d, Elem::Vertex(oi, vi as u32)));
                            }
                        }
                    }
                }
                best.map(|b| b.1)
            }
            SelMode::Edge => {
                let mut best: Option<(f32, Elem)> = None;
                for (oi, o) in self.doc.objects.iter().enumerate().filter(|(_, o)| o.visible) {
                    for (a, b) in o.mesh.edges() {
                        let (pa, pb) = (o.mesh.verts[a as usize], o.mesh.verts[b as usize]);
                        if let (Some(sa), Some(sb)) = (view.project(pa), view.project(pb)) {
                            let (d, t) = seg_dist(pos, sa, sb);
                            if d < 9.0 && best.map_or(true, |x| d < x.0) && !self.occluded(view, pa.lerp(pb, t.clamp(0.1, 0.9))) {
                                best = Some((d, Elem::Edge(oi, a, b)));
                            }
                        }
                    }
                }
                best.map(|b| b.1)
            }
        }
    }

    fn pick(&mut self, view: &View, pos: Pos2, add: bool) {
        let elem = self.element_at(view, pos);
        if !add {
            self.sel.clear();
        }
        fn toggle<T: Ord>(set: &mut std::collections::BTreeSet<T>, k: T, add: bool) {
            if add && set.contains(&k) {
                set.remove(&k);
            } else {
                set.insert(k);
            }
        }
        match elem {
            Some(Elem::Object(o)) => {
                if self.sel.objects.is_empty() {
                    self.primary = Some(o);
                }
                toggle(&mut self.sel.objects, o, add);
            }
            Some(Elem::Face(o, f)) => toggle(&mut self.sel.faces, (o, f), add),
            Some(Elem::Edge(o, a, b)) => toggle(&mut self.sel.edges, (o, a, b), add),
            Some(Elem::Vertex(o, v)) => toggle(&mut self.sel.verts, (o, v), add),
            None => {}
        }
    }

    fn box_select(&mut self, view: &View, r: Rect, add: bool) {
        if !add {
            self.sel.clear();
        }
        let inside = |p: Vec3| view.project(p).map_or(false, |s| r.contains(s));
        for (oi, o) in self.doc.objects.iter().enumerate().filter(|(_, o)| o.visible) {
            match self.sel_mode {
                SelMode::Object => {
                    if !o.mesh.verts.is_empty() && o.mesh.verts.iter().all(|v| inside(*v)) {
                        if self.sel.objects.is_empty() {
                            self.primary = Some(oi);
                        }
                        self.sel.objects.insert(oi);
                    }
                }
                SelMode::Face => {
                    for fi in 0..o.mesh.faces.len() {
                        if inside(o.mesh.face_center(fi)) {
                            self.sel.faces.insert((oi, fi));
                        }
                    }
                }
                SelMode::Vertex => {
                    for (vi, v) in o.mesh.verts.iter().enumerate() {
                        if inside(*v) {
                            self.sel.verts.insert((oi, vi as u32));
                        }
                    }
                }
                SelMode::Edge => {
                    for (a, b) in o.mesh.edges() {
                        if inside(o.mesh.verts[a as usize]) && inside(o.mesh.verts[b as usize]) {
                            self.sel.edges.insert((oi, a, b));
                        }
                    }
                }
            }
        }
    }

    fn draw_gizmo(&self, painter: &egui::Painter, view: &View) {
        if !matches!(self.tool, Tool::Move | Tool::Rotate | Tool::Scale) {
            return;
        }
        let Some(pivot) = self.gizmo_pivot() else { return };
        let Some(c) = view.project(pivot) else { return };
        let l = GIZMO_PX * view.world_per_point(pivot);
        let active = if let Drag::Gizmo { handle, .. } = &self.drag { Some(*handle) } else { None };
        let color = |k: usize| if active == Some(Some(k)) { Color32::from_rgb(255, 230, 90) } else { AXIS_COLORS[k] };
        let shadow = Color32::from_black_alpha(110);
        match self.tool {
            Tool::Rotate => {
                for k in 0..3 {
                    let pts: Vec<Pos2> = (0..=64).filter_map(|i| view.project(ring_point(pivot, k, l, TAU * i as f32 / 64.0))).collect();
                    painter.add(egui::Shape::line(pts.clone(), Stroke::new(4.5_f32, shadow)));
                    painter.add(egui::Shape::line(pts, Stroke::new(2.5_f32, color(k))));
                }
                painter.circle_filled(c, 3.0, Color32::WHITE);
            }
            _ => {
                // Draw the axes pointing away from the camera first.
                let mut order = [0usize, 1, 2];
                order.sort_by(|a, b| AXES[*a].dot(view.forward).partial_cmp(&AXES[*b].dot(view.forward)).unwrap().reverse());
                for k in order {
                    let Some(e) = view.project(pivot + AXES[k] * l) else { continue };
                    painter.line_segment([c, e], Stroke::new(5.0_f32, shadow));
                    painter.line_segment([c, e], Stroke::new(3.0_f32, color(k)));
                    if self.tool == Tool::Move {
                        let dir = (e - c).normalized();
                        let n = egui::vec2(-dir.y, dir.x);
                        let tip = e + dir * 11.0;
                        painter.add(egui::Shape::convex_polygon(vec![tip, e + n * 6.0, e - n * 6.0], color(k), Stroke::new(1.0_f32, shadow)));
                    } else {
                        painter.rect(Rect::from_center_size(e, egui::vec2(11.0, 11.0)), 1.0, color(k), Stroke::new(1.0_f32, shadow), egui::StrokeKind::Outside);
                    }
                    painter.text(e + (e - c).normalized() * 22.0, egui::Align2::CENTER_CENTER, AXIS_NAMES[k], egui::FontId::proportional(12.0), color(k));
                }
                let center = if active == Some(None) { Color32::from_rgb(255, 230, 90) } else { Color32::WHITE };
                if self.tool == Tool::Move {
                    painter.circle(c, 6.0, center, Stroke::new(1.5_f32, shadow));
                } else {
                    painter.rect(Rect::from_center_size(c, egui::vec2(12.0, 12.0)), 1.0, center, Stroke::new(1.5_f32, shadow), egui::StrokeKind::Outside);
                }
            }
        }
    }

    // ---------------------------------------------------------------- 3D painting

    fn handle_paint(&mut self, view: &View, pointer: Option<Pos2>, mods: egui::Modifiers, pressed: bool, down: bool, released: bool) {
        if pressed {
            if let Some(p) = pointer {
                if mods.alt || self.tool == Tool::Picker {
                    if let Some((_, h)) = self.hover {
                        self.pick_color(h.uv.x.floor() as i32, h.uv.y.floor() as i32);
                    }
                } else if self.hover.is_some() {
                    self.push_undo();
                    self.note_color();
                    if self.tool == Tool::Fill {
                        self.paint_at(view, p);
                    } else {
                        if mods.shift {
                            self.paint_line_to(view, p);
                        }
                        self.drag = Drag::Paint { last: p };
                        self.paint_at(view, p);
                    }
                }
            }
        } else if down {
            if let (Drag::Paint { last }, Some(p)) = (&self.drag, pointer) {
                let last = *last;
                if last != p {
                    let steps = ((p - last).length() / 1.5).ceil().clamp(1.0, 300.0) as i32;
                    for i in 1..=steps {
                        self.paint_at(view, last + (p - last) * (i as f32 / steps as f32));
                    }
                    self.drag = Drag::Paint { last: p };
                }
            }
        }
        if released {
            if let Drag::Paint { .. } = self.drag {
                self.drag = Drag::None;
            }
        }
    }

    pub fn pick_color(&mut self, x: i32, y: i32) {
        let c = self.doc.tex.get(x, y);
        if c[3] > 0 {
            self.color = [c[0], c[1], c[2], 255];
            self.say(trf!("Color picked: #{:02x}{:02x}{:02x}", "Cor capturada: #{:02x}{:02x}{:02x}", c[0], c[1], c[2]));
        }
    }

    /// Straight line from the last painted pixel to the pointer (Shift+click, like in Aseprite).
    fn paint_line_to(&mut self, view: &View, pos: Pos2) {
        let Some(mark) = self.last_paint else { return };
        let (ro, rd) = view.ray(pos);
        let Some((oi, hit)) = self.doc.raycast(ro, rd, self.cull) else { return };
        let same_face = mark.obj == oi && mark.face == hit.face && self.symmetry.is_none();
        if same_face {
            // Same face: perfect pixel-by-pixel line, straight onto the texture.
            let face = &self.doc.objects[oi].mesh.faces[hit.face];
            let r = crate::doc::uv_rect(&face.uv);
            let clip = Some((r.0, r.1, r.2 - r.0, r.3 - r.1));
            let (x, y) = (hit.uv.x.floor() as i32, hit.uv.y.floor() as i32);
            let color = if self.tool == Tool::Eraser { [0; 4] } else { self.color };
            let brush = self.brush;
            self.doc.tex_mut().line(mark.px.0, mark.px.1, x, y, brush, color, clip);
            self.tex_dirty = true;
            return;
        }
        // Different faces: follow the line as seen by the camera, wrapping over the corners.
        let (a, b) = (mark.pos, hit.pos);
        let steps = match (view.project(a), view.project(b)) {
            (Some(sa), Some(sb)) => (sa.distance(sb) / 0.75).ceil().clamp(1.0, 4000.0) as i32,
            _ => 400,
        };
        for i in 0..=steps {
            if let Some(sp) = view.project(a.lerp(b, i as f32 / steps as f32)) {
                self.paint_at(view, sp);
            }
        }
    }

    /// Center of the paint mirror for an object.
    pub fn sym_center(&self, oi: usize) -> Vec3 {
        if self.sym_origin {
            return Vec3::ZERO;
        }
        self.doc.objects.get(oi).and_then(|o| o.mesh.bounds()).map_or(Vec3::ZERO, |(lo, hi)| (lo + hi) * 0.5)
    }

    fn paint_at(&mut self, view: &View, pos: Pos2) {
        let (ro, rd) = view.ray(pos);
        let Some((oi, hit)) = self.doc.raycast(ro, rd, self.cull) else { return };
        self.stamp(oi, &hit);
        self.last_paint = Some(PaintMark { pos: hit.pos, obj: oi, face: hit.face, px: (hit.uv.x.floor() as i32, hit.uv.y.floor() as i32) });
        if let Some(axis) = self.symmetry {
            let c = self.sym_center(oi)[axis];
            let (mut ro2, mut rd2) = (ro, rd);
            ro2[axis] = 2.0 * c - ro2[axis];
            rd2[axis] = -rd2[axis];
            let other = if self.sym_origin {
                self.doc.raycast(ro2, rd2, self.cull)
            } else {
                self.doc.objects[oi].mesh.raycast(ro2, rd2, self.cull).map(|h| (oi, h))
            };
            if let Some((o2, h2)) = other {
                self.stamp(o2, &h2);
            }
        }
    }

    /// Applies the current paint tool at the hit point.
    pub fn stamp(&mut self, oi: usize, hit: &Hit) {
        let (x, y) = (hit.uv.x.floor() as i32, hit.uv.y.floor() as i32);
        let face = self.doc.objects[oi].mesh.faces[hit.face].clone();
        let r = crate::doc::uv_rect(&face.uv);
        let clip = (r.0, r.1, r.2 - r.0, r.3 - r.1);
        let (color, brush, mode, tool) = (self.color, self.brush, self.fill_mode, self.tool);
        let tex = self.doc.tex_mut();
        match tool {
            Tool::Pencil => tex.brush(x, y, brush, color, Some(clip)),
            Tool::Eraser => tex.brush(x, y, brush, [0; 4], Some(clip)),
            Tool::Fill => match mode {
                FillMode::Contiguous => tex.flood_fill(x, y, color, Some(clip)),
                FillMode::Face => tex.fill_polygon(&face.uv, color),
            },
            _ => {}
        }
        self.tex_dirty = true;
    }

    // ---------------------------------------------------------------- tiles

    /// Work-plane cell under the pointer: (quad corners, cell key).
    fn tile_cell(&self, view: &View, pos: Pos2) -> Option<([Vec3; 4], [i32; 3])> {
        let (ro, rd) = view.ray(pos);
        let a = self.plane_axis;
        if rd[a].abs() < 1e-6 {
            return None;
        }
        let t = (self.plane_offset - ro[a]) / rd[a];
        if t <= 0.0 {
            return None;
        }
        let p = ro + rd * t;
        let sign = if view.eye[a] >= self.plane_offset { 1.0 } else { -1.0 };
        let (u, v) = face_basis(AXES[a] * sign);
        let ppu = self.doc.ppu as f32;
        let (mut cw, mut ch) = (self.tile_sel[2] as f32 / ppu, self.tile_sel[3] as f32 / ppu);
        if self.tile_rot % 2 == 1 {
            std::mem::swap(&mut cw, &mut ch);
        }
        let ia = (p.dot(u) / cw).floor();
        let ib = (p.dot(v) / ch).floor();
        let o = AXES[a] * self.plane_offset + u * (ia * cw) + v * (ib * ch);
        Some(([o, o + u * cw, o + u * cw + v * ch, o + v * ch], [ia as i32, ib as i32, sign as i32]))
    }

    /// UVs of the selected tile in order (bottom-left, bottom-right, top-right, top-left).
    fn tile_uvs(&self) -> [Vec2; 4] {
        let [x, y, w, h] = self.tile_sel.map(|v| v as f32);
        let mut uv = [Vec2::new(x, y + h), Vec2::new(x + w, y + h), Vec2::new(x + w, y), Vec2::new(x, y)];
        if self.tile_flip {
            uv.swap(0, 1);
            uv.swap(2, 3);
        }
        uv.rotate_left(self.tile_rot as usize % 4);
        uv
    }

    fn tile_target(&mut self) -> usize {
        if self.sel_mode == SelMode::Object && self.sel.objects.len() == 1 {
            return *self.sel.objects.iter().next().unwrap();
        }
        if let Some(i) = self.doc.objects.iter().position(|o| o.name == "Tiles") {
            return i;
        }
        self.doc.objects.push(crate::doc::Object { name: "Tiles".into(), mesh: Default::default(), visible: true });
        self.doc.objects.len() - 1
    }

    fn put_tile(&mut self, corners: [Vec3; 4]) {
        let uv = self.tile_uvs();
        let target = self.tile_target();
        let mesh = &mut self.doc.objects[target].mesh;
        let mut idx = [0u32; 4];
        for (k, c) in corners.iter().enumerate() {
            idx[k] = match mesh.verts.iter().position(|v| v.distance(*c) < 1e-4) {
                Some(i) => i as u32,
                None => {
                    mesh.verts.push(*c);
                    mesh.verts.len() as u32 - 1
                }
            };
        }
        let mut sorted = idx;
        sorted.sort_unstable();
        let existing = mesh.faces.iter().position(|f| {
            let mut v = f.v.clone();
            v.sort_unstable();
            v == sorted
        });
        let face = Face { v: idx.to_vec(), uv: uv.to_vec() };
        match existing {
            Some(i) => mesh.faces[i] = face,
            None => mesh.faces.push(face),
        }
    }

    fn apply_tile_to_face(&mut self, oi: usize, fi: usize) {
        let [x, y, w, h] = self.tile_sel.map(|v| v as f32);
        let mesh = &self.doc.objects[oi].mesh;
        let (u, v) = face_basis(mesh.face_normal(fi));
        let pts: Vec<Vec2> = mesh.faces[fi].v.iter().map(|&i| Vec2::new(mesh.verts[i as usize].dot(u), mesh.verts[i as usize].dot(v))).collect();
        let mut lo = Vec2::splat(f32::MAX);
        let mut hi = Vec2::splat(f32::MIN);
        for p in &pts {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let size = (hi - lo).max(Vec2::splat(1e-5));
        let (rot, flip) = (self.tile_rot, self.tile_flip);
        let face = &mut self.doc.objects[oi].mesh.faces[fi];
        for (k, p) in pts.iter().enumerate() {
            let mut s = (*p - lo) / size;
            if flip {
                s.x = 1.0 - s.x;
            }
            for _ in 0..rot % 4 {
                s = Vec2::new(1.0 - s.y, s.x);
            }
            face.uv[k] = Vec2::new(x + s.x * w, y + (1.0 - s.y) * h);
        }
    }

    fn handle_tile(&mut self, view: &View, pointer: Option<Pos2>, mods: egui::Modifiers, pressed: bool, down: bool, released: bool) {
        let Some(p) = pointer else { return };
        if pressed && mods.alt {
            // Alt+click: moves the work plane to the clicked face.
            if let Some((o, h)) = self.hover {
                let n = self.doc.objects[o].mesh.face_normal(h.face).abs();
                let a = if n.x >= n.y && n.x >= n.z { 0 } else if n.y >= n.z { 1 } else { 2 };
                let ppu = self.doc.ppu as f32;
                self.plane_axis = a;
                self.plane_offset = (h.pos[a] * ppu).round() / ppu;
                self.say(trf!("Work plane: {} = {}", "Plano de trabalho: {} = {}", AXIS_NAMES[a], self.plane_offset));
            }
            return;
        }
        if pressed {
            self.push_undo();
            self.drag = Drag::Tile { last: None, changed: false };
        }
        if (pressed || down) && matches!(self.drag, Drag::Tile { .. }) {
            let (ro, rd) = view.ray(p);
            let hit: Option<(usize, Hit)> = self.doc.raycast(ro, rd, self.cull);
            let Drag::Tile { last, changed } = &self.drag else { return };
            let (last, mut changed) = (*last, *changed);
            let mut key = last;
            if self.tool == Tool::TileUv || mods.command {
                if let Some((o, h)) = hit {
                    key = Some([o as i32, h.face as i32, -7]);
                    if key != last || pressed {
                        if mods.command {
                            self.doc.objects[o].mesh.delete_faces(&[h.face].into_iter().collect());
                            key = None;
                        } else {
                            self.apply_tile_to_face(o, h.face);
                        }
                        changed = true;
                    }
                }
            } else if let Some((corners, cell)) = self.tile_cell(view, p) {
                key = Some(cell);
                if key != last {
                    self.put_tile(corners);
                    changed = true;
                }
            }
            self.drag = Drag::Tile { last: key, changed };
        }
        if released {
            if let Drag::Tile { changed, .. } = self.drag {
                if !changed {
                    self.history.discard_last();
                }
                self.doc.objects.retain(|o| !o.mesh.faces.is_empty() || o.name == "Tiles");
                self.drag = Drag::None;
            }
        }
    }

    // ---------------------------------------------------------------- scene

    fn build_scene(&self, view: &View, ppp: f32) -> Scene {
        let mut scene = Scene { vp: view.vp, lighting: self.lighting, cull: self.cull, ..Default::default() };
        let t = self.theme();
        let srgb = |c: [u8; 3], a: f32| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, a];
        let bg = lin(srgb(t.viewport_top, 1.0));
        scene.bg = [bg[0] as f64, bg[1] as f64, bg[2] as f64];
        let (tw, th) = (self.doc.tex.w as f32, self.doc.tex.h as f32);
        let edit = self.tool.is_transform();

        for (oi, o) in self.doc.objects.iter().enumerate().filter(|(_, o)| o.visible) {
            let obj_sel = edit && self.sel_mode == SelMode::Object && self.sel.objects.contains(&oi);
            for (fi, f) in o.mesh.faces.iter().enumerate() {
                let n = o.mesh.face_normal(fi);
                let tint = if obj_sel {
                    lin([1.0, 0.6, 0.2, 0.16])
                } else if edit && self.sel_mode == SelMode::Face && self.sel.faces.contains(&(oi, fi)) {
                    lin([1.0, 0.55, 0.15, 0.45])
                } else {
                    [0.0; 4]
                };
                let c = f.uv.iter().copied().sum::<Vec2>() / f.uv.len() as f32;
                let vert = |k: usize| {
                    // Shrink the UV by a hair so nearest sampling doesn't bleed into the neighboring texel.
                    let uv = f.uv[k] + (c - f.uv[k]).signum() * 0.02;
                    MeshVertex { pos: o.mesh.verts[f.v[k] as usize].to_array(), normal: n.to_array(), uv: [uv.x / tw, uv.y / th], tint }
                };
                for k in 1..f.v.len() - 1 {
                    scene.mesh.extend([vert(0), vert(k), vert(k + 1)]);
                }
            }
        }

        let line = |lines: &mut Vec<OverlayVertex>, a: Vec3, b: Vec3, color: [f32; 4]| {
            lines.push(OverlayVertex { pos: a.to_array(), off: [0.0; 2], color });
            lines.push(OverlayVertex { pos: b.to_array(), off: [0.0; 2], color });
        };
        let point = |tris: &mut Vec<OverlayVertex>, p: Vec3, half: f32, color: [f32; 4]| {
            let h = half * ppp;
            for off in [[-h, -h], [h, -h], [h, h], [-h, -h], [h, h], [-h, h]] {
                tris.push(OverlayVertex { pos: p.to_array(), off, color });
            }
        };
        let thick = |tris: &mut Vec<OverlayVertex>, a: Vec3, b: Vec3, width: f32, color: [f32; 4]| {
            if let (Some(sa), Some(sb)) = (view.project(a), view.project(b)) {
                let d = (sb - sa).normalized();
                let n = [-d.y * width * 0.5 * ppp, d.x * width * 0.5 * ppp];
                let m = [-n[0], -n[1]];
                for (p, off) in [(a, n), (a, m), (b, n), (b, n), (a, m), (b, m)] {
                    tris.push(OverlayVertex { pos: p.to_array(), off, color });
                }
            }
        };

        // Grid on the work plane.
        if self.show_grid {
            let a = self.plane_axis;
            let (u, v) = (AXES[(a + 1) % 3], AXES[(a + 2) % 3]);
            let o = AXES[a] * self.plane_offset;
            let n = 16;
            let faint = lin(srgb(t.grid, 0.45));
            let axis_color = |k: usize| {
                let c = AXIS_COLORS[k];
                lin([c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 0.75])
            };
            for i in -n..=n {
                let t = i as f32;
                let e = n as f32;
                line(&mut scene.lines, o + u * t - v * e, o + u * t + v * e, if i == 0 { axis_color((a + 2) % 3) } else { faint });
                line(&mut scene.lines, o + v * t - u * e, o + v * t + u * e, if i == 0 { axis_color((a + 1) % 3) } else { faint });
            }
        }

        // Edges and vertices.
        let wire = self.show_wire || (edit && self.sel_mode != SelMode::Object);
        let wire_color = lin([0.04, 0.05, 0.08, 0.55]);
        for (oi, o) in self.doc.objects.iter().enumerate().filter(|(_, o)| o.visible) {
            let obj_sel = edit && self.sel_mode == SelMode::Object && self.sel.objects.contains(&oi);
            if wire || obj_sel {
                let color = if obj_sel { lin(ORANGE) } else { wire_color };
                for (a, b) in o.mesh.edges() {
                    line(&mut scene.lines, o.mesh.verts[a as usize], o.mesh.verts[b as usize], color);
                }
            }
            if edit && self.sel_mode == SelMode::Vertex {
                for (vi, v) in o.mesh.verts.iter().enumerate() {
                    if self.sel.verts.contains(&(oi, vi as u32)) {
                        point(&mut scene.tris, *v, 4.5, lin(ORANGE));
                    } else {
                        point(&mut scene.tris, *v, 3.0, lin([0.06, 0.07, 0.1, 1.0]));
                    }
                }
            }
        }
        if edit && self.sel_mode == SelMode::Edge {
            for &(o, a, b) in &self.sel.edges {
                let m = &self.doc.objects[o].mesh;
                thick(&mut scene.tris, m.verts[a as usize], m.verts[b as usize], 3.5, lin(ORANGE));
            }
        }
        if edit && self.sel_mode == SelMode::Face {
            for &(o, f) in &self.sel.faces {
                let m = &self.doc.objects[o].mesh;
                let face = &m.faces[f];
                for i in 0..face.v.len() {
                    let (a, b) = edge_key(face.v[i], face.v[(i + 1) % face.v.len()]);
                    line(&mut scene.lines, m.verts[a as usize], m.verts[b as usize], lin(ORANGE));
                }
            }
        }

        // Highlight of the element under the pointer.
        let white = lin([1.0, 1.0, 1.0, 0.9]);
        match self.hover_elem {
            Some(Elem::Face(o, f)) => {
                if let Some(face) = self.doc.objects.get(o).and_then(|ob| ob.mesh.faces.get(f)) {
                    let m = &self.doc.objects[o].mesh;
                    for i in 0..face.v.len() {
                        thick(&mut scene.tris, m.verts[face.v[i] as usize], m.verts[face.v[(i + 1) % face.v.len()] as usize], 2.0, white);
                    }
                }
            }
            Some(Elem::Edge(o, a, b)) => {
                if let Some(m) = self.doc.objects.get(o).map(|ob| &ob.mesh) {
                    if (a as usize) < m.verts.len() && (b as usize) < m.verts.len() {
                        thick(&mut scene.tris, m.verts[a as usize], m.verts[b as usize], 4.0, white);
                    }
                }
            }
            Some(Elem::Vertex(o, v)) => {
                if let Some(p) = self.doc.objects.get(o).and_then(|ob| ob.mesh.verts.get(v as usize)) {
                    point(&mut scene.tris, *p, 5.5, white);
                }
            }
            Some(Elem::Object(o)) => {
                if let Some(ob) = self.doc.objects.get(o).filter(|_| !self.sel.objects.contains(&o)) {
                    for (a, b) in ob.mesh.edges() {
                        line(&mut scene.lines, ob.mesh.verts[a as usize], ob.mesh.verts[b as usize], lin([1.0, 1.0, 1.0, 0.55]));
                    }
                }
            }
            None => {}
        }

        // Outline of the texel(s) under the brush.
        if self.tool.is_paint() {
            if let Some((oi, h)) = self.hover {
                let m = &self.doc.objects[oi].mesh;
                let f = &m.faces[h.face];
                let (p0, p1, p2) = (m.verts[f.v[0] as usize], m.verts[f.v[h.tri] as usize], m.verts[f.v[h.tri + 1] as usize]);
                let (e1, e2) = (f.uv[h.tri] - f.uv[0], f.uv[h.tri + 1] - f.uv[0]);
                let det = e1.x * e2.y - e1.y * e2.x;
                if det.abs() > 1e-8 {
                    let to3d = |q: Vec2| {
                        let d = q - f.uv[0];
                        let s = (d.x * e2.y - d.y * e2.x) / det;
                        let t = (e1.x * d.y - e1.y * d.x) / det;
                        p0 + (p1 - p0) * s + (p2 - p0) * t
                    };
                    let size = if matches!(self.tool, Tool::Pencil | Tool::Eraser) { self.brush } else { 1 };
                    let o = (size - 1) / 2;
                    let (lo, hi) = f.uv_bounds();
                    let a = Vec2::new(h.uv.x.floor() - o as f32, h.uv.y.floor() - o as f32).max(lo.floor());
                    let b = Vec2::new(h.uv.x.floor() - o as f32 + size as f32, h.uv.y.floor() - o as f32 + size as f32).min(hi.ceil());
                    let c = [to3d(a), to3d(Vec2::new(b.x, a.y)), to3d(b), to3d(Vec2::new(a.x, b.y))];
                    for i in 0..4 {
                        thick(&mut scene.tris, c[i], c[(i + 1) % 4], 3.0, lin([0.0, 0.0, 0.0, 0.85]));
                        thick(&mut scene.tris, c[i], c[(i + 1) % 4], 1.2, lin([1.0, 1.0, 1.0, 1.0]));
                    }
                }
            }
        }

        // Tile preview on the work plane.
        if let Some(c) = self.tile_preview {
            let fill = lin([1.0, 1.0, 1.0, 0.22]);
            for k in [0, 1, 2, 0, 2, 3] {
                scene.tris.push(OverlayVertex { pos: c[k].to_array(), off: [0.0; 2], color: fill });
            }
            for i in 0..4 {
                thick(&mut scene.tris, c[i], c[(i + 1) % 4], 2.0, lin([1.0, 0.85, 0.3, 1.0]));
            }
        }
        scene
    }
}
