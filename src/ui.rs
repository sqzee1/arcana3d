//! Peças de interface: cartões recolhíveis, controle segmentado e ícones das ferramentas.

use crate::app::Tool;
use crate::theme::{c, Theme};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};
use std::f32::consts::{PI, TAU};

/// Cartão com título clicável (abre/fecha) e conteúdo com fundo próprio.
pub fn card<R>(ui: &mut egui::Ui, theme: &Theme, title: &str, open: &mut bool, add: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    let mut out = None;
    egui::Frame::new().fill(c(theme.card)).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 20.0), Sense::click());
        let p = ui.painter();
        let hovered = resp.hovered();
        let col = if hovered { c(theme.text) } else { theme.weak_text() };
        // Triângulo: aponta para a direita fechado, para baixo aberto.
        let ctr = Pos2::new(rect.left() + 6.0, rect.center().y);
        let pts = if *open {
            vec![ctr + egui::vec2(-4.0, -2.5), ctr + egui::vec2(4.0, -2.5), ctr + egui::vec2(0.0, 3.0)]
        } else {
            vec![ctr + egui::vec2(-2.5, -4.0), ctr + egui::vec2(3.0, 0.0), ctr + egui::vec2(-2.5, 4.0)]
        };
        p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
        p.text(Pos2::new(rect.left() + 18.0, rect.center().y), egui::Align2::LEFT_CENTER, title, egui::FontId::proportional(13.5), c(theme.text));
        if resp.clicked() {
            *open = !*open;
        }
        if *open {
            ui.add_space(2.0);
            out = Some(add(ui));
        }
    });
    ui.add_space(6.0);
    out
}

/// Controle segmentado (botões colados, um selecionado).
pub fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, theme: &Theme, value: &mut T, items: &[(T, &str, &str)], width: f32) -> bool {
    let mut changed = false;
    let n = items.len() as f32;
    let h = 24.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, h), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(6), c(theme.field));
    let w = width / n;
    for (i, (v, label, tip)) in items.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + egui::vec2(w * i as f32, 0.0), egui::vec2(w, h)).shrink(2.0);
        let resp = ui.interact(r, ui.id().with(("seg", label)), Sense::click()).on_hover_text(*tip);
        let sel = *value == *v;
        let fill = if sel {
            c(theme.accent)
        } else if resp.hovered() {
            c(theme.widget)
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(r, CornerRadius::same(5), fill);
        let tc = if sel { Color32::WHITE } else { c(theme.text) };
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, *label, egui::FontId::proportional(13.0), tc);
        if resp.clicked() && !sel {
            *value = *v;
            changed = true;
        }
    }
    changed
}

/// Botão quadrado com ícone desenhado. Devolve a resposta (clique, hover).
pub fn icon_button(ui: &mut egui::Ui, theme: &Theme, size: f32, selected: bool, draw: impl FnOnce(&egui::Painter, Rect, Color32)) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(size, size), Sense::click());
    let fill = if selected {
        c(theme.accent)
    } else if resp.hovered() {
        c(theme.widget)
    } else {
        Color32::TRANSPARENT
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(7), fill);
    let fg = if selected { Color32::WHITE } else if resp.hovered() { c(theme.text) } else { theme.weak_text() };
    draw(p, rect.shrink(size * 0.22), fg);
    resp
}

fn arrow_head(p: &egui::Painter, tip: Pos2, dir: Vec2, size: f32, col: Color32) {
    let d = dir.normalized();
    let n = egui::vec2(-d.y, d.x);
    p.add(Shape::convex_polygon(vec![tip, tip - d * size + n * size * 0.6, tip - d * size - n * size * 0.6], col, Stroke::NONE));
}

/// Desenha o ícone de uma ferramenta dentro de `r`.
pub fn tool_icon(p: &egui::Painter, r: Rect, tool: Tool, col: Color32) {
    let s = r.width();
    let at = |x: f32, y: f32| Pos2::new(r.left() + x * s, r.top() + y * s);
    let line = Stroke::new((s * 0.09).max(1.5), col);
    match tool {
        Tool::Select => {
            let pts = vec![at(0.22, 0.05), at(0.22, 0.85), at(0.42, 0.66), at(0.56, 0.96), at(0.70, 0.89), at(0.56, 0.60), at(0.82, 0.60)];
            p.add(Shape::closed_line(pts, line));
        }
        Tool::Move => {
            let c0 = r.center();
            for d in [egui::vec2(1.0, 0.0), egui::vec2(-1.0, 0.0), egui::vec2(0.0, 1.0), egui::vec2(0.0, -1.0)] {
                p.line_segment([c0, c0 + d * s * 0.36], line);
                arrow_head(p, c0 + d * s * 0.5, d, s * 0.18, col);
            }
        }
        Tool::Rotate => {
            let c0 = r.center();
            let rad = s * 0.38;
            let pts: Vec<Pos2> = (0..=24).map(|i| {
                let a = -PI * 0.15 + (TAU * 0.78) * i as f32 / 24.0;
                c0 + egui::vec2(a.cos(), a.sin()) * rad
            }).collect();
            let last = *pts.last().unwrap();
            let prev = pts[pts.len() - 2];
            p.add(Shape::line(pts, line));
            arrow_head(p, last + (last - prev).normalized() * s * 0.08, last - prev, s * 0.2, col);
        }
        Tool::Scale => {
            p.rect_stroke(Rect::from_min_max(at(0.05, 0.45), at(0.55, 0.95)), 1.0, line, StrokeKind::Middle);
            p.rect_stroke(Rect::from_min_max(at(0.05, 0.05), at(0.95, 0.95)), 1.0, Stroke::new(line.width * 0.6, col.gamma_multiply(0.6)), StrokeKind::Middle);
            p.line_segment([at(0.45, 0.55), at(0.82, 0.18)], line);
            arrow_head(p, at(0.92, 0.08), egui::vec2(1.0, -1.0), s * 0.2, col);
        }
        Tool::Pencil => {
            let a = at(0.85, 0.15);
            let b = at(0.25, 0.75);
            let d = (b - a).normalized();
            let n = egui::vec2(-d.y, d.x) * s * 0.12;
            p.add(Shape::convex_polygon(vec![a + n, a - n, b - n, b + n], col, Stroke::NONE));
            p.add(Shape::convex_polygon(vec![b + n, b - n, at(0.1, 0.9)], col, Stroke::NONE));
        }
        Tool::Eraser => {
            let pts = [at(0.55, 0.12), at(0.92, 0.48), at(0.5, 0.9), at(0.13, 0.53)];
            p.add(Shape::closed_line(pts.to_vec(), line));
            p.add(Shape::convex_polygon(vec![pts[2], pts[3], at(0.33, 0.33), at(0.71, 0.71)], col, Stroke::NONE));
            p.line_segment([at(0.45, 0.95), at(0.95, 0.95)], line);
        }
        Tool::Fill => {
            let pts = vec![at(0.42, 0.12), at(0.8, 0.5), at(0.45, 0.85), at(0.08, 0.48)];
            p.add(Shape::closed_line(pts, line));
            p.line_segment([at(0.08, 0.48), at(0.8, 0.5)], line);
            p.circle_filled(at(0.86, 0.78), s * 0.1, col);
            p.add(Shape::convex_polygon(vec![at(0.86, 0.6), at(0.94, 0.76), at(0.78, 0.76)], col, Stroke::NONE));
        }
        Tool::Picker => {
            p.line_segment([at(0.12, 0.88), at(0.6, 0.4)], line);
            p.circle_filled(at(0.72, 0.28), s * 0.17, col);
            p.line_segment([at(0.5, 0.3), at(0.7, 0.5)], Stroke::new(line.width * 1.4, col));
        }
        Tool::TileDraw => {
            let g = 0.06;
            for (x, y) in [(0.05, 0.05), (0.5 + g, 0.05), (0.05, 0.5 + g), (0.5 + g, 0.5 + g)] {
                p.rect_filled(Rect::from_min_size(at(x, y), egui::vec2(s * (0.45 - g), s * (0.45 - g))), 2.0, col);
            }
        }
        Tool::TileUv => {
            // Um cubo em perspectiva com a face da frente quadriculada.
            let f = [at(0.1, 0.35), at(0.65, 0.35), at(0.65, 0.9), at(0.1, 0.9)];
            p.add(Shape::closed_line(vec![f[0], at(0.35, 0.1), at(0.9, 0.1), f[1]], line));
            p.add(Shape::closed_line(vec![f[1], at(0.9, 0.1), at(0.9, 0.65), f[2]], line));
            p.rect_filled(Rect::from_min_max(f[0], at(0.375, 0.625)), 0.0, col);
            p.rect_filled(Rect::from_min_max(at(0.375, 0.625), f[2]), 0.0, col);
            p.add(Shape::closed_line(f.to_vec(), line));
        }
    }
}

/// Bolinha de status (verde = ligado).
pub fn status_dot(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
    let col = if on { Color32::from_rgb(92, 200, 120) } else { Color32::from_gray(110) };
    ui.painter().circle_filled(rect.center(), 4.0, col);
    resp
}
