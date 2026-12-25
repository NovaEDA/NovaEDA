//! Starts the editor, with the project named on the command line if any.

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
            .with_title("Nova"),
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
