//! The standard library in the window: parts that every project can take.

mod common;

use common::TempDir;
use common::window::{Window, button, is_dialog_open, press, shows, window};
use eframe::egui::{self, Key};
use egui_kittest::kittest::Queryable;
use nova_app::NovaApp;
use nova_schematic::Tool;

const MODULES: &str = include_str!("../../../example/files/chips.nva_mod");
const SYMBOLS: &str = include_str!("../../../example/files/symbol-lib.nva_sym");
const FOOTPRINT: &str = include_str!("../../../example/files/footprint.nva_fp");

/// A new project, and a standard library with files in deep folders.
fn project(dir: &TempDir) -> Window {
    dir.write("std/Resistor/SMD/Chip/chips.nva_mod", MODULES);
    dir.write("std/Basic/symbols.nva_sym", SYMBOLS);
    let large = FOOTPRINT.replace("\"R_0603\"", "\"R_2512\"");
    dir.write("std/Resistor/SMD/Large/R_2512.nva_fp", &large);
    let mut app = NovaApp::new(None);
    app.use_library(dir.path("std"));
    app.create(&dir.path("blink"));
    assert!(app.editor().is_some(), "{}", app.message());
    window(app)
}

fn look_for(window: &mut Window, text: &str) {
    window.event(egui::Event::Text(text.into()));
    window.run();
}

fn in_hand(window: &Window) -> Option<String> {
    match window.state().editor().unwrap().tool() {
        Tool::Place { lib, .. } => Some(lib.clone()),
        _ => None,
    }
}

#[test]
fn the_folders_of_the_standard_library_are_a_tree() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::P);
    // Folded, so that the parts of the project are in sight.
    assert!(window.query_by_label("Resistor").is_none());
    assert!(window.query_by_label("Passive").is_some());
    for folder in ["Standard library", "Resistor", "SMD", "Chip"] {
        assert!(window.query_by_label("R_0603").is_none(), "{folder}");
        button(&mut window, folder);
    }
    button(&mut window, "R_0603");
    button(&mut window, "Place");
    assert!(!is_dialog_open(&window), "{}", window.state().message());

    // It is a part of the project from now on, with its footprint.
    assert_eq!(in_hand(&window).as_deref(), Some("R_0603/Resistor/0603"));
    assert!(dir.path("blink/lib/R_0603.nva_mod").is_file());
    let libraries = &window.state().editor().unwrap().project().libraries;
    assert!(libraries.symbol("R_0603/Resistor/0603").is_some());
    assert!(libraries.footprint("R_0603").is_some());
}

#[test]
fn a_symbol_of_the_standard_library_is_found_by_typing() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::P);
    look_for(&mut window, "basic led");
    press(&mut window, Key::Enter);
    let taken = in_hand(&window);
    assert_eq!(
        taken.as_deref(),
        Some("basic/Diode/LED"),
        "{}",
        window.state().message()
    );
    let text = dir.read("blink/lib/basic.nva_sym");
    assert!(
        text.contains("\"LED\"") && !text.contains("\"0402\""),
        "{text}"
    );

    // It is listed once, as a part of the project.
    press(&mut window, Key::P);
    look_for(&mut window, "basic led");
    assert_eq!(window.query_all_by_label("LED").count(), 1);
    press(&mut window, Key::Escape);

    // Folders can be looked for too.
    press(&mut window, Key::P);
    look_for(&mut window, "smd chip");
    press(&mut window, Key::Enter);
    assert_eq!(in_hand(&window).as_deref(), Some("R_0603/Resistor/0603"));
}

#[test]
fn a_footprint_of_the_standard_library_is_taken() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    button(&mut window, "Design");
    button(&mut window, "Edit footprint…");
    look_for(&mut window, "2512");
    assert!(shows(&window, "Standard library/Resistor/SMD/Large"));
    press(&mut window, Key::Enter);
    let editor = window.state().footprint_editor();
    let name = editor.map(|editor| editor.footprint().name.clone());
    assert_eq!(
        name.as_deref(),
        Some("R_2512"),
        "{}",
        window.state().message()
    );
    assert!(dir.path("blink/lib/R_2512.nva_fp").is_file());
}

#[test]
fn a_part_of_a_module_is_not_taken_to_draw_it() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::P);
    look_for(&mut window, "smd chip");
    button(&mut window, "Edit symbol…");
    assert!(shows(&window, "a module cannot be changed"));
    assert!(!dir.path("blink/lib/R_0603.nva_mod").exists());
}

#[test]
fn a_file_that_cannot_be_read_is_named() {
    let dir = TempDir::new();
    dir.write("std/a/broken.nva_sym", "(");
    let mut window = project(&dir);
    press(&mut window, Key::P);
    look_for(&mut window, "basic led");
    press(&mut window, Key::Enter);
    assert_eq!(in_hand(&window).as_deref(), Some("basic/Diode/LED"));
    press(&mut window, Key::Escape);
    press(&mut window, Key::P);
    assert!(shows(&window, "broken.nva_sym"));
}

/// Writes pictures of the popup with the folder of a library, if there is one:
/// `NOVA_LIBRARY` names it, and `NOVA_PICTURES` where the pictures go.
#[test]
fn pictures() {
    let variable = |name| std::env::var_os(name).map(std::path::PathBuf::from);
    let (Some(folder), Some(library)) = (variable("NOVA_PICTURES"), variable("NOVA_LIBRARY"))
    else {
        return;
    };
    let dir = TempDir::new();
    let mut app = NovaApp::new(None);
    app.use_library(library);
    app.create(&dir.path("blink"));
    let mut window = window(app);
    let picture = |window: &mut Window, name: &str| {
        let image = window.render().unwrap();
        image.save(folder.join(format!("{name}.png"))).unwrap();
    };
    press(&mut window, Key::P);
    picture(&mut window, "standard-folded");
    button(&mut window, "Standard library");
    button(&mut window, "Capacitor");
    picture(&mut window, "standard-folders");
    look_for(&mut window, "adp7118");
    picture(&mut window, "standard-search");
    press(&mut window, Key::Escape);
    button(&mut window, "Design");
    button(&mut window, "Edit footprint…");
    look_for(&mut window, "sot-23");
    picture(&mut window, "standard-footprint");
}

#[test]
fn a_search_can_be_typed_after_a_folder_was_opened() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::P);
    button(&mut window, "Standard library");
    look_for(&mut window, "basic led");
    press(&mut window, Key::Enter);
    assert_eq!(in_hand(&window).as_deref(), Some("basic/Diode/LED"));
}

#[test]
fn long_names_leave_room_for_the_picture() {
    let dir = TempDir::new();
    let name = "Chip_with_a_name_that_is_much_longer_than_the_list_is_wide";
    let long = FOOTPRINT.replace("\"R_0603\"", &format!("{name:?}"));
    dir.write("std/A folder with a long name/And one more/x.nva_fp", &long);
    let mut window = project(&dir);
    button(&mut window, "Design");
    button(&mut window, "Edit footprint…");
    look_for(&mut window, "much_longer");
    // The name under the picture begins where the picture does, which is left
    // of the middle of the popup.
    let below = window.query_all_by_label(name).last().unwrap().rect();
    let middle = window.ctx.content_rect().center().x;
    assert!(below.left() < middle, "{below:?}");
}
