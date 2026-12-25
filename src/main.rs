mod app;
mod config;
mod haptics;
mod hid;
mod installer;

use app::TbodApp;
use eframe::egui;

fn main() -> eframe::Result<()> {
    if std::env::args().any(|a| a == "--daemon") {
        haptics::run_daemon();
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1060.0, 760.0])
            .with_min_inner_size([940.0, 660.0])
            .with_title("The Blood of Dawnwalker — DualSense Configurer"),
        ..Default::default()
    };

    eframe::run_native(
        "tbod-ds-configurer",
        options,
        Box::new(|cc| Ok(Box::new(TbodApp::new(cc)))),
    )
}
