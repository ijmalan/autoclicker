#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod engine;
mod hotkeys;
mod platform;
mod updater;

use app::MnxmnApp;
use eframe::egui;
use std::sync::Arc;

fn load_window_icon() -> Option<Arc<egui::IconData>> {
    let bytes = include_bytes!("../assets/mnxmn_icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("MNXMN Auto Clicker")
        .with_decorations(false)
        .with_inner_size([680.0, 660.0])
        .with_min_inner_size([560.0, 520.0]);

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "MNXMN Auto Clicker",
        options,
        Box::new(|cc| Ok(Box::new(MnxmnApp::new(cc)))),
    )
}
