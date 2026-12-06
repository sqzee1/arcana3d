//! Arcana 3D — low-poly 3D editor with pixel-art painting.
// No console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod i18n;

mod app;
mod camera;
mod color;
mod csg;
mod demo;
mod doc;
mod io;
mod mcp;
mod mesh;
mod ops;
mod primitives;
mod render;
mod texedit;
mod texture;
mod tools;
mod theme;
mod ui;
#[cfg(test)]
mod tests;
mod viewport;

use eframe::egui;

fn main() -> eframe::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        mcp::run_stdio();
        return Ok(());
    }
    let mut viewport = egui::ViewportBuilder::default().with_title("Arcana 3D").with_app_id("arcana3d").with_inner_size([1440.0, 880.0]).with_min_inner_size([900.0, 560.0]);
    if let Ok(icon) = image::load_from_memory(include_bytes!("../assets/icon.png")) {
        let icon = icon.to_rgba8();
        viewport = viewport.with_icon(egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() });
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native("Arcana 3D", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
