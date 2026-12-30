mod app;
mod config;
mod haptics;
mod hid;
mod installer;
mod touchpad;

use app::TbodApp;
use eframe::egui;

fn main() -> eframe::Result<()> {
    if std::env::args().any(|a| a == "--daemon") {
        if let Err(e) = haptics::run_daemon() {
            eprintln!("tbod-ds-configurer haptics daemon error: {e}");
        }
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 920.0])
            .with_min_inner_size([980.0, 720.0])
            .with_title("The Blood of Dawnwalker — DualSense Configurer"),
        ..Default::default()
    };

    eframe::run_native(
        "tbod-ds-configurer",
        options,
        Box::new(|cc| Ok(Box::new(TbodApp::new(cc)))),
    )
}
