#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ai;
mod audio;
mod engineer;
mod settings;
mod state;
mod telemetry;
mod ui;

use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn main() -> eframe::Result<()> {
    let cfg = settings::Settings::load();
    let state = Arc::new(Mutex::new(state::GameState::default()));
    let capture = telemetry::CaptureCtl::default();
    let listen_error = telemetry::start_listener(cfg.udp_port, state.clone(), capture.clone()).err();
    let settings = Arc::new(Mutex::new(cfg));
    let view = Arc::new(Mutex::new(engineer::EngineerView::default()));
    let audio = audio::spawn();
    // Alert changes made from the chat. Held in memory only, so every start is clean.
    let controls = Arc::new(Mutex::new(engineer::control::Controls::default()));
    engineer::spawn(state.clone(), settings.clone(), view.clone(), audio.clone(), controls.clone());

    let game_open = Arc::new(AtomicBool::new(false));
    {
        let flag = game_open.clone();
        std::thread::spawn(move || loop {
            flag.store(telemetry::game_running(), Ordering::Relaxed);
            std::thread::sleep(Duration::from_secs(2));
        });
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Pitcomms").with_inner_size([1180.0, 760.0]).with_min_inner_size([960.0, 620.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Pitcomms",
        options,
        Box::new(move |cc| {
            ui::theme::apply(&cc.egui_ctx);
            Ok(Box::new(ui::App::new(state, settings, view, audio, game_open, listen_error, capture, controls)))
        }),
    )
}
