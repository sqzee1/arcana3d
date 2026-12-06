//! 2D texture editor: pixel-by-pixel painting, tile selection and UV adjustment.

use crate::app::{App, Drag, FillMode, Tool};
use crate::texture::point_in_poly;
use eframe::egui::{self, Color32, PointerButton, Pos2, Rect, Sense, Stroke};
use glam::Vec2;

impl App {
    pub fn tex_editor_ui(&mut self, ui: &mut egui::Ui) {
        let (tw, th) = (self.doc.tex.w as f32, self.doc.tex.h as f32);
        ui.horizontal(|ui| {
            ui.strong(tr!("Texture", "Textura"));
            ui.label(format!("{}×{} px", self.doc.tex.w, self.doc.tex.h));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(tr!("Fit", "Ajustar")).on_hover_text(tr!("Shows the whole texture", "Mostra a textura inteira")).clicked() {
                    self.tex_fit = true;
                }
                ui.checkbox(&mut self.show_all_uvs, "UVs").on_hover_text(tr!("Shows the outline of every face on the texture", "Mostra o contorno de todas as faces na textura"));
            });
        });
        let w = ui.available_width();
        let h = w.min(ui.available_height() * 0.55).max(160.0);
        let (resp, painter) = ui.allocate_painter(egui::vec2(w, h), Sense::click_and_drag());
        let rect = resp.rect;
        let painter = painter.with_clip_rect(rect);
        painter.rect_filled(rect, 6.0, crate::theme::c(self.theme().field));

        if self.tex_fit {
            self.tex_zoom = ((rect.width() / tw).min(rect.height() / th) * 0.94).clamp(0.25, 64.0);
            self.tex_pan = egui::vec2((rect.width() - tw * self.tex_zoom) * 0.5, (rect.height() - th * self.tex_zoom) * 0.5);
            self.tex_fit = false;
        }

        let (pointer, mods, scroll, pressed, down, released) = ui.input(|i| {
            (i.pointer.hover_pos(), i.modifiers, i.smooth_scroll_delta.y, i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released())
        });
        if resp.hovered() && scroll != 0.0 {
            if let Some(p) = pointer {
                let old = self.tex_zoom;
                self.tex_zoom = (old * (scroll * 0.004).exp()).clamp(0.25, 64.0);
                let local = p - rect.min - self.tex_pan;
                self.tex_pan -= local * (self.tex_zoom / old - 1.0);
            }
        }
        if resp.dragged_by(PointerButton::Secondary) || resp.dragged_by(PointerButton::Middle) {
            self.tex_pan += resp.drag_delta();
        }

        let zoom = self.tex_zoom;
        let origin = rect.min + self.tex_pan;
        let to_screen = |p: Vec2| Pos2::new(origin.x + p.x * zoom, origin.y + p.y * zoom);
        let to_px = |s: Pos2| Vec2::new((s.x - origin.x) / zoom, (s.y - origin.y) / zoom);
        let img_rect = Rect::from_min_size(origin, egui::vec2(tw * zoom, th * zoom));

        // Transparency checkerboard (only the visible part).
        let vis = img_rect.intersect(rect);
        if vis.is_positive() {
            let mut cell = 4.0f32;
            while (vis.width() / (cell * zoom)) * (vis.height() / (cell * zoom)) > 3000.0 {
                cell *= 2.0;
            }
            painter.rect_filled(vis, 0.0, Color32::from_rgb(52, 54, 62));
            let a = to_px(vis.min);
            let b = to_px(vis.max);
            let (x0, y0) = ((a.x / cell).floor() as i32, (a.y / cell).floor() as i32);
            let (x1, y1) = ((b.x / cell).ceil() as i32, (b.y / cell).ceil() as i32);
            for y in y0..y1 {
                for x in x0..x1 {
                    if (x + y) % 2 == 0 {
                        let r = Rect::from_min_max(to_screen(Vec2::new(x as f32, y as f32) * cell), to_screen(Vec2::new(x as f32 + 1.0, y as f32 + 1.0) * cell));
                        painter.rect_filled(r.intersect(vis), 0.0, Color32::from_rgb(66, 68, 78));
                    }
                }
            }
        }
        if let Some(r) = &self.renderer {
            painter.image(r.atlas_tex, img_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        painter.rect_stroke(img_rect, 0.0, Stroke::new(1.0_f32, Color32::from_gray(110)), egui::StrokeKind::Outside);

        // Grids: pixel (when zoomed in) and tile.
        let grid = |step: f32, color: Color32| {
            if vis.is_positive() {
                let a = to_px(vis.min);
                let b = to_px(vis.max);
                let mut x = (a.x / step).ceil() * step;
                while x <= b.x {
                    painter.line_segment([to_screen(Vec2::new(x, a.y)), to_screen(Vec2::new(x, b.y))], Stroke::new(1.0_f32, color));
                    x += step;
                }
                let mut y = (a.y / step).ceil() * step;
                while y <= b.y {
                    painter.line_segment([to_screen(Vec2::new(a.x, y)), to_screen(Vec2::new(b.x, y))], Stroke::new(1.0_f32, color));
                    y += step;
                }
            }
        };
        if zoom >= 10.0 {
            grid(1.0, Color32::from_white_alpha(14));
        }
        if self.tool.is_tile() && self.tile_size as f32 * zoom >= 6.0 {
            grid(self.tile_size as f32, Color32::from_white_alpha(46));
        }

        // UV outlines.
        let outline = |uv: &[Vec2], stroke: Stroke| {
            let pts: Vec<Pos2> = uv.iter().map(|p| to_screen(*p)).collect();
            painter.add(egui::Shape::closed_line(pts, stroke));
        };
        if self.show_all_uvs {
            for o in self.doc.objects.iter().filter(|o| o.visible) {
                for f in o.mesh.faces.iter().take(4000) {
                    outline(&f.uv, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(150, 190, 255, 90)));
                }
            }
        }
        if self.tool.is_transform() {
            for (o, f) in self.sel.face_list(&self.doc, self.sel_mode).into_iter().take(4000) {
                outline(&self.doc.objects[o].mesh.faces[f].uv, Stroke::new(1.5_f32, Color32::from_rgb(255, 160, 50)));
            }
        }
        if let Some((o, h)) = self.hover {
            if let Some(f) = self.doc.objects.get(o).and_then(|ob| ob.mesh.faces.get(h.face)) {
                outline(&f.uv, Stroke::new(1.0_f32, Color32::WHITE));
                let p = to_screen(h.uv.floor());
                painter.rect_stroke(Rect::from_min_size(p, egui::vec2(zoom, zoom)), 0.0, Stroke::new(1.5_f32, Color32::WHITE), egui::StrokeKind::Outside);
            }
        }
        if self.tool.is_tile() {
            let [x, y, w, h] = self.tile_sel.map(|v| v as f32);
            let r = Rect::from_min_max(to_screen(Vec2::new(x, y)), to_screen(Vec2::new(x + w, y + h)));
            painter.rect_stroke(r, 0.0, Stroke::new(3.0_f32, Color32::BLACK), egui::StrokeKind::Outside);
            painter.rect_stroke(r, 0.0, Stroke::new(1.5_f32, Color32::from_rgb(255, 216, 77)), egui::StrokeKind::Outside);
        }

        // Interaction.
        let over = resp.hovered() || resp.is_pointer_button_down_on();
        let px = pointer.map(|p| to_px(p));
        let cell = px.map(|p| (p.x.floor() as i32, p.y.floor() as i32));
        if let (Some((x, y)), true) = (cell, resp.hovered()) {
            if self.doc.tex.inside(x, y) {
                let size = if matches!(self.tool, Tool::Pencil | Tool::Eraser) { self.brush } else { 1 };
                let o = (size - 1) / 2;
                let r = Rect::from_min_size(to_screen(Vec2::new((x - o) as f32, (y - o) as f32)), egui::vec2(size as f32 * zoom, size as f32 * zoom));
                if self.tool.is_paint() {
                    painter.rect_stroke(r, 0.0, Stroke::new(1.0_f32, Color32::WHITE), egui::StrokeKind::Outside);
                }
                painter.text(rect.left_bottom() + egui::vec2(6.0, -4.0), egui::Align2::LEFT_BOTTOM, format!("{x}, {y}"), egui::FontId::monospace(11.0), Color32::from_gray(200));
            }
        }

        if let (Some(a), Some((x, y)), true, true) = (self.last_px, cell, mods.shift && resp.hovered(), matches!(self.tool, Tool::Pencil | Tool::Eraser)) {
            let (p0, p1) = (to_screen(Vec2::new(a.0 as f32 + 0.5, a.1 as f32 + 0.5)), to_screen(Vec2::new(x as f32 + 0.5, y as f32 + 0.5)));
            painter.line_segment([p0, p1], Stroke::new(3.0_f32, Color32::from_black_alpha(150)));
            painter.line_segment([p0, p1], Stroke::new(1.2_f32, Color32::WHITE));
        }
        if self.tool.is_paint() {
            if pressed && over {
                if let Some((x, y)) = cell {
                    if mods.alt || self.tool == Tool::Picker {
                        self.pick_color(x, y);
                    } else {
                        self.push_undo();
                        self.note_color();
                        // Shift+click: straight line from the last painted pixel.
                        let from = self.last_px.filter(|_| mods.shift && self.tool != Tool::Fill).unwrap_or((x, y));
                        self.tex_paint(from.0, from.1, x, y);
                        if self.tool != Tool::Fill {
                            self.drag = Drag::TexPaint { last: (x, y) };
                        }
                    }
                }
            } else if down {
                if let (Drag::TexPaint { last }, Some((x, y))) = (&self.drag, cell) {
                    let last = *last;
                    if last != (x, y) {
                        self.tex_paint(last.0, last.1, x, y);
                        self.drag = Drag::TexPaint { last: (x, y) };
                    }
                }
            }
            if released {
                if let Drag::TexPaint { .. } = self.drag {
                    self.drag = Drag::None;
                }
            }
        } else if self.tool.is_tile() {
            let ts = self.tile_size.max(1);
            let snap = |v: i32| v.div_euclid(ts) * ts;
            if pressed && over {
                if let Some((x, y)) = cell {
                    self.drag = Drag::TileSelect { start: (snap(x), snap(y)) };
                }
            }
            if let (Drag::TileSelect { start }, Some((x, y))) = (&self.drag, cell) {
                let (sx, sy) = *start;
                let (cx, cy) = (snap(x), snap(y));
                let (x0, y0) = (sx.min(cx), sy.min(cy));
                self.tile_sel = [x0, y0, sx.max(cx) + ts - x0, sy.max(cy) + ts - y0];
            }
            if released {
                if let Drag::TileSelect { .. } = self.drag {
                    self.drag = Drag::None;
                    let [x, y, w, h] = self.tile_sel;
                    self.say(trf!("Tile selected: {w}×{h} px at ({x}, {y})", "Tile selecionado: {w}×{h} px em ({x}, {y})"));
                }
            }
        } else {
            // Transform tools: dragging moves the UV of the selected faces.
            if resp.drag_started() && resp.dragged_by(PointerButton::Primary) {
                let faces = self.sel.face_list(&self.doc, self.sel_mode);
                if let (Some(p), false) = (px, faces.is_empty()) {
                    let orig = faces.iter().map(|&(o, f)| ((o, f), self.doc.objects[o].mesh.faces[f].uv.clone())).collect();
                    self.push_undo();
                    self.drag = Drag::UvMove { start: p, orig, changed: false };
                }
            }
            if resp.dragged_by(PointerButton::Primary) {
                let mut drag = std::mem::replace(&mut self.drag, Drag::None);
                if let (Drag::UvMove { start, orig, changed }, Some(p)) = (&mut drag, px) {
                    let d = (p - *start).round();
                    *changed |= d != Vec2::ZERO;
                    for ((o, f), uvs) in orig.iter() {
                        for (k, uv) in uvs.iter().enumerate() {
                            self.doc.objects[*o].mesh.faces[*f].uv[k] = *uv + d;
                        }
                    }
                    self.status = trf!("Move UV: {:+} px, {:+} px", "Mover UV: {:+} px, {:+} px", d.x, d.y);
                }
                self.drag = drag;
            }
            if resp.drag_stopped_by(PointerButton::Primary) {
                if let Drag::UvMove { changed, .. } = std::mem::replace(&mut self.drag, Drag::None) {
                    if !changed {
                        self.history.discard_last();
                    }
                }
            }
        }
    }

    fn tex_paint(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        let (color, brush, mode, tool) = (self.color, self.brush, self.fill_mode, self.tool);
        match tool {
            Tool::Pencil => self.doc.tex_mut().line(x0, y0, x1, y1, brush, color, None),
            Tool::Eraser => self.doc.tex_mut().line(x0, y0, x1, y1, brush, [0; 4], None),
            Tool::Fill => {
                let p = Vec2::new(x1 as f32 + 0.5, y1 as f32 + 0.5);
                let face = match mode {
                    FillMode::Face => self.doc.objects.iter().filter(|o| o.visible).flat_map(|o| o.mesh.faces.iter()).find(|f| point_in_poly(p, &f.uv)).cloned(),
                    FillMode::Contiguous => None,
                };
                match face {
                    Some(f) => self.doc.tex_mut().fill_polygon(&f.uv, color),
                    None => self.doc.tex_mut().flood_fill(x1, y1, color, None),
                }
            }
            _ => {}
        }
        if self.symmetry.is_some() {
            // Mirror: every pixel of the stroke is also painted on the opposite side of the model.
            let mut pts = vec![(x1, y1)];
            if tool != Tool::Fill {
                let n = (x1 - x0).abs().max((y1 - y0).abs());
                pts = (0..=n).map(|i| if n == 0 { (x0, y0) } else { (x0 + (x1 - x0) * i / n, y0 + (y1 - y0) * i / n) }).collect();
            }
            for (x, y) in pts {
                if let Some((oi, hit)) = self.mirror_px(x, y) {
                    self.stamp(oi, &hit);
                }
            }
        }
        self.last_px = Some((x1, y1));
        self.tex_dirty = true;
    }

    /// Point of the model on the other side of the paint mirror for a texture pixel.
    fn mirror_px(&self, x: i32, y: i32) -> Option<(usize, crate::mesh::Hit)> {
        let axis = self.symmetry?;
        let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
        for (oi, o) in self.doc.objects.iter().enumerate().filter(|(_, o)| o.visible) {
            for (fi, f) in o.mesh.faces.iter().enumerate() {
                if !point_in_poly(p, &f.uv) {
                    continue;
                }
                let Some(mut pos) = o.mesh.uv_to_pos(fi, p) else { continue };
                let mut n = o.mesh.face_normal(fi);
                let c = self.sym_center(oi)[axis];
                pos[axis] = 2.0 * c - pos[axis];
                n[axis] = -n[axis];
                // Ray from outside in, right on top of the mirrored point.
                let (ro, rd) = (pos + n * 0.02, -n);
                let hit = if self.sym_origin {
                    self.doc.raycast(ro, rd, false)
                } else {
                    o.mesh.raycast(ro, rd, false).map(|h| (oi, h))
                };
                return hit.filter(|(_, h)| h.t < 0.05);
            }
        }
        None
    }
}
