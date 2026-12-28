#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1100.0, 700.0])
            .with_title("MPE Studio"),
        ..Default::default()
    };
    eframe::run_native(
        "MPE Studio",
        options,
        Box::new(|cc| Ok(Box::new(app::MpeApp::new(cc)))),
    )
}
