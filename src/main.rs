//! Jacaré 3D — editor low poly com pintura em pixel art.

mod app;
mod camera;
mod csg;
mod demo;
mod doc;
mod io;
mod mesh;
mod ops;
mod primitives;
mod render;
mod texedit;
mod texture;
#[cfg(test)]
mod tests;
mod viewport;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Jacaré 3D").with_app_id("jacare3d").with_inner_size([1440.0, 880.0]).with_min_inner_size([900.0, 560.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native("Jacaré 3D", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
