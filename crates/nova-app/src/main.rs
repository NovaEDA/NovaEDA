//! Starts the editor, with the project named on the command line if any.

// Windows would open a console beside the window of a finished program.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use nova_app::library::Depot;
use nova_app::{Desktop, NovaApp, Window, config_folder};
use nova_parser::parser::shelf::standard_folder;

fn main() -> eframe::Result {
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: Window::Start.builder(),
        #[cfg(target_os = "macos")]
        event_loop_builder: Some(Box::new(|builder| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            // Its quit key would end the program without asking about
            // unsaved changes; the windows have their own.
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
            if let Some(depot) = Depot::usual() {
                let used = depot.clone();
                std::thread::spawn(move || used.tidy());
                app.use_depot(depot);
            }
            if let Some(path) = path {
                app.open(&path);
            }
            Ok(Box::new(Desktop::new(app)))
        }),
    )
}
