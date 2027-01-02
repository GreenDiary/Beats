#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod config;
pub mod diagnostics;
mod library;
mod platform;
mod player;
mod ui;

use crate::config::APP_NAME;
use crate::platform::updater::{cleanup_previous_update, spawn_background_updater};
use crate::platform::windows::{disable_power_throttling, set_app_id};
use crate::ui::app::BeatsApp;
use std::sync::Arc;

const LOGO_PNG: &[u8] = include_bytes!("../assets/beats.png");

fn main() -> eframe::Result<()> {
    env_logger::init();
    diagnostics::record("INFO", "Init", format!("Beats v{} starting", crate::config::APP_VERSION));
    set_app_id();
    disable_power_throttling();
    cleanup_previous_update();
    spawn_background_updater();

    let decoded = image::load_from_memory(LOGO_PNG)
        .expect("decode embedded beats.png")
        .to_rgba8();
    let (w, h) = decoded.dimensions();
    let rgba = decoded.into_raw();

    let icon = egui::IconData {
        rgba: rgba.clone(),
        width: w,
        height: h,
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([620.0, 500.0])
            .with_decorations(false)
            .with_icon(Arc::new(icon)),
        ..Default::default()
    };

    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(BeatsApp::new(cc, rgba, w, h)))),
    )
}
