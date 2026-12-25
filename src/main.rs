mod app;
mod config;
mod hid;
mod installer;

use app::TbodApp;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([960.0, 760.0])
            .with_min_inner_size([820.0, 640.0])
            .with_title("The Blood of Dawnwalker — DualSense Configurer"),
        ..Default::default()
    };

    eframe::run_native(
        "tbod-ds-configurer",
        options,
        Box::new(|cc| Ok(Box::new(TbodApp::new(cc)))),
    )
}
