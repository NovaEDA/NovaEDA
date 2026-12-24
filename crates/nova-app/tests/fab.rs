//! Files for the factory: making them and looking at them.

mod common;

use std::path::PathBuf;

use common::TempDir;
use common::window::{Window, button, is_dialog_open, press, project, shows, window};
use eframe::egui::{Key, Role};
use egui_kittest::kittest::Queryable;
use nova_app::NovaApp;
use nova_core::{
    Command, Contour, Drawing, Id, Ink, InkShape, Layer, Object, Plane, Point, Side, Text, Track,
    Via,
};
use nova_layout::fab::unpack;

fn mm(x: i64, y: i64) -> Point {
    Point {
        x: x * 1_000_000,
        y: y * 1_000_000,
    }
}

/// A window with a board that has a track, a via and a text on it.
fn board(dir: &TempDir) -> Window {
    let mut window = project(dir);
    let track = Track {
        from: mm(5, 5),
        to: mm(15, 5),
        width: 500_000,
        layer: Layer::Top,
        net: Some("A".into()),
    };
    let via = Via {
        at: mm(15, 5),
        size: 800_000,
        drill: 400_000,
        net: Some("A".into()),
        ..Via::default()
    };
    let text = Text {
        at: mm(10, 12),
        text: "NOVA".into(),
        size: 2_000_000,
        ..Text::default()
    };
    let drawing = Drawing {
        plane: Plane::Ink(Side::Top),
        net: None,
        ink: Ink {
            shape: InkShape::Text(text),
            width: 200_000,
        },
    };
    let commands = vec![
        Command::SetOutline(Some(Contour::rectangle(mm(0, 0), mm(20, 20)))),
        Command::Add(Id::from_u128(1), Object::Track(track)),
        Command::Add(Id::from_u128(2), Object::Via(via)),
        Command::Add(Id::from_u128(3), Object::Drawing(drawing)),
    ];
    let editor = window.state_mut().editor_mut().unwrap();
    editor.execute("Lay out", commands).unwrap();
    window.run();
    button(&mut window, "Show board");
    window
}

fn ask(window: &mut Window) {
    button(window, "File");
    button(window, "Export fabrication files…");
}

fn files_in(folder: &PathBuf) -> Vec<String> {
    let entries = std::fs::read_dir(folder).unwrap();
    let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<String> = names.collect();
    names.sort();
    names
}

#[test]
fn the_files_that_are_ticked_are_written() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    ask(&mut window);
    assert!(shows(&window, "Copper, Top"));
    for name in [
        "Solder mask, top",
        "Solder mask, bottom",
        "Bill of materials",
    ] {
        window.get_by_role_and_label(Role::CheckBox, name).click();
        window.run();
    }
    let folder = dir.path("out");
    window.state_mut().export_fabrication(&folder, false);
    window.run();
    assert!(!is_dialog_open(&window));
    let files = files_in(&folder);
    assert!(
        files.contains(&"blink-copper-top.gtl".to_string()),
        "{files:?}"
    );
    assert!(files.contains(&"blink-plated.drl".to_string()), "{files:?}");
    assert!(
        !files
            .iter()
            .any(|name| name.contains("mask") || name.contains("bom"))
    );
    assert!(
        shows(&window, "Wrote 9 files"),
        "{}",
        window.state().message()
    );

    // Once more, now all of them in one file.
    ask(&mut window);
    window
        .state_mut()
        .export_fabrication(&dir.path("all.zip"), true);
    let files = unpack(&std::fs::read(dir.path("all.zip")).unwrap()).unwrap();
    assert_eq!(files.len(), 12);
}

#[test]
fn errors_of_the_board_are_said_before() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    ask(&mut window);
    assert!(shows(&window, "No errors against the rules"));
    press(&mut window, Key::Escape);
    assert!(!is_dialog_open(&window));

    let near = Track {
        from: mm(5, 6),
        to: mm(15, 6),
        width: 1_500_000,
        layer: Layer::Top,
        net: Some("B".into()),
    };
    let editor = window.state_mut().editor_mut().unwrap();
    let add = Command::Add(Id::from_u128(9), Object::Track(near));
    editor.execute("Add", vec![add]).unwrap();
    window.run();
    ask(&mut window);
    assert!(shows(&window, "against the rules"));
    assert!(!shows(&window, "No errors"));
}

#[test]
fn a_design_file_is_never_written_over() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    let file = dir.path("blink/blink.nva_pcb");
    let before = std::fs::read(&file).unwrap();
    window.state_mut().export_fabrication(&file, true);
    window.run();
    assert!(is_dialog_open(&window));
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn the_files_can_be_looked_at_before_they_are_written() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    ask(&mut window);
    button(&mut window, "Preview");
    assert!(shows(&window, "blink-copper-top.gtl"));
    assert!(shows(&window, "Plated holes"));
    let is_shown = |window: &Window, name: &str| window.state().shown_plots().contains(&name);
    assert!(is_shown(&window, "blink-copper-top.gtl"));

    button(&mut window, "Show blink-copper-top.gtl");
    assert!(!is_shown(&window, "blink-copper-top.gtl"));
    assert!(is_shown(&window, "blink-outline.gko"));

    // A click on the name shows only this one, and a second one all.
    button(&mut window, "blink-outline.gko");
    assert_eq!(window.state().shown_plots(), ["blink-outline.gko"]);
    button(&mut window, "blink-outline.gko");
    assert!(window.state().shown_plots().len() > 8);

    // The board is there again after it.
    button(&mut window, "Close");
    assert!(shows(&window, "Show schematic"));
}

#[test]
fn files_of_others_are_opened_without_a_project() {
    let dir = TempDir::new();
    let mut made = board(&dir);
    made.state_mut()
        .export_fabrication(&dir.path("all.zip"), true);
    made.state_mut().export_fabrication(&dir.path("out"), false);

    for path in ["all.zip", "out", "out/blink-copper-top.gtl"] {
        let mut window = window(NovaApp::new(None));
        window.state_mut().open_plots(&[dir.path(path)]);
        window.run();
        assert!(shows(&window, "blink-copper-top.gtl"), "{path}");
        assert!(!is_dialog_open(&window), "{path}");
        button(&mut window, "Close");
        assert!(shows(&window, "New project…"));
    }
    std::fs::write(dir.path("note.txt"), "hello").unwrap();
    let mut window = window(NovaApp::new(None));
    for path in ["note.txt", "missing.gtl"] {
        window.state_mut().open_plots(&[dir.path(path)]);
        window.run();
        assert!(is_dialog_open(&window), "{path}");
        button(&mut window, "Close");
    }
}

/// Writes pictures of the window to look at, if `NOVA_PICTURES` names a
/// folder.
#[test]
fn pictures_of_the_files() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) else {
        return;
    };
    let dir = TempDir::new();
    let mut window = board(&dir);
    ask(&mut window);
    let save = |window: &mut Window, name: &str| {
        let picture = window.render().expect("a picture");
        picture.save(folder.join(name)).unwrap();
    };
    save(&mut window, "fab-export.png");
    button(&mut window, "Preview");
    save(&mut window, "fab-view.png");
    if let Some(files) = std::env::var_os("NOVA_PLOTS").map(PathBuf::from) {
        window.state_mut().open_plots(&[files]);
        window.run();
        save(&mut window, "fab-real.png");
    }
}
