//! Starts the editor, with the project named on the command line if any.

// Windows would open a console beside the window of a finished program.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use eframe::egui;
use nova_app::{NovaApp, config_folder};
use nova_parser::parser::shelf::standard_folder;

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 400.0])
            .with_title("Nova")
            .with_icon(icon())
            // What the desktop file for Linux is called.
            .with_app_id("nova-eda"),
        #[cfg(target_os = "macos")]
        event_loop_builder: Some(Box::new(|builder| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            // Its quit key would end the program without asking about
            // unsaved changes; the window has its own.
            builder.with_default_menu(false);
        })),
        ..eframe::NativeOptions::default()
    };
    eframe::run_native(
        "Nova",
        options,
        Box::new(move |_| {
            let mut app = NovaApp::new(config_folder());
            if let Some(folder) = standard_folder() {
                app.use_library(folder);
            }
            if let Some(path) = path {
                app.open(&path);
            }
            Ok(Box::new(app))
        }),
    )
}

/// The picture of the window where windows have one. On macOS the program
/// keeps the one of its bundle.
fn icon() -> egui::IconData {
    if cfg!(target_os = "macos") {
        return egui::IconData::default();
    }
    let picture = include_bytes!("../icons/nova.png");
    eframe::icon_data::from_png_bytes(picture).unwrap_or_default()
}
