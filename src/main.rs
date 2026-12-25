#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::Path;
use std::sync::Arc;

use birdnest::config::{self, Config};
use birdnest::keys::hello::WindowsHello;
use birdnest::keys::{KdfParams, TOR_FOLDER};
use birdnest::net::{Bluetooth, Carrier, NetOptions, Tor, Way};
use birdnest::ui::App;
use birdnest::{instance, tray};
use eframe::egui::ViewportBuilder;

fn main() -> eframe::Result {
    let chosen = config::chosen_dir();
    if chosen.is_none() && !instance::claim() {
        return Ok(());
    }
    let dir = chosen.unwrap_or_else(config::usual_dir);
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("BirdNest")
            .with_app_id("birdnest")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                    .expect("the bundled icon is a valid PNG"),
            )
            .with_inner_size(Config::load(&dir).window)
            .with_min_inner_size([760.0, 560.0]),
        ..Default::default()
    };
    let result = eframe::run_native(
        "BirdNest",
        options,
        Box::new(|cc| {
            let window = cc.egui_ctx.clone();
            instance::set_window(window.clone());
            tray::start(move || window.request_repaint());
            let net = NetOptions {
                far: ways(&dir),
                ..NetOptions::default()
            };
            let app = App::new(dir, KdfParams::default(), net, Arc::new(WindowsHello));
            Ok(Box::new(app))
        }),
    );
    tray::remove();
    result
}

/// What this computer has. The settings decide what is used.
fn ways(dir: &Path) -> Vec<(Way, Arc<dyn Carrier>)> {
    let mut ways: Vec<(Way, Arc<dyn Carrier>)> = Vec::new();
    if let Some(tor) = Tor::find(dir.join(TOR_FOLDER)) {
        ways.push((Way::Tor, Arc::new(tor)));
    }
    if let Some(bluetooth) = Bluetooth::find() {
        ways.push((Way::Bluetooth, Arc::new(bluetooth)));
    }
    ways
}
