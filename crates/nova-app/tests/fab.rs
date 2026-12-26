//! Files for the factory: making them and looking at them.

mod common;

use std::path::PathBuf;

use common::TempDir;
use common::window::{Window, button, is_dialog_open, press, project, shows, window};
use eframe::egui::accesskit::Toggled;
use eframe::egui::{Key, Role};
use egui_kittest::kittest::{NodeT, Queryable};
use nova_app::NovaApp;
use nova_core::{
    Command, Contour, Drawing, Id, Ink, InkShape, Layer, Object, Part, Plane, Point, Side, Text,
    Track, Via,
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
fn all_of_the_board_can_be_written_into_one_file() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    for (format, name) in [("IPC-2581", "all.xml"), ("ODB++", "all.tgz")] {
        ask(&mut window);
        let is_chosen = |window: &Window, format: &str| {
            let choice = window.get_by_role_and_label(Role::RadioButton, format);
            choice.accesskit_node().toggled() == Some(Toggled::True)
        };
        assert!(is_chosen(&window, "Gerber and drill files"));
        let place = |window: &Window| {
            let choice = window.get_by_role_and_label(Role::RadioButton, format);
            choice.rect().min
        };
        let before = place(&window);
        window
            .get_by_role_and_label(Role::RadioButton, format)
            .click();
        window.run();
        assert!(is_chosen(&window, format));
        // The popup stays as it is, so that the mouse is still on the choice.
        assert!((place(&window) - before).length() < 1.0);
        // There is nothing to choose from any more.
        for gone in ["Copper, Top", "Save as ZIP", "Preview"] {
            assert!(!shows(&window, gone), "{format}: {gone}");
        }
        assert!(shows(&window, "No errors against the rules"));
        assert!(shows(&window, "Save as…"));
        let path = dir.path(name);
        window.state_mut().export_fabrication(&path, true);
        window.run();
        assert!(!is_dialog_open(&window));
        assert!(shows(&window, "Wrote"), "{}", window.state().message());
        assert!(window.state().message().ends_with(name));
    }
    let xml = std::fs::read_to_string(dir.path("all.xml")).unwrap();
    assert!(xml.contains("<Step name=\"blink\""), "{xml}");
    let packed = std::fs::read(dir.path("all.tgz")).unwrap();
    assert_eq!(packed[..2], [0x1f, 0x8b]);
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

#[test]
fn the_settings_open_while_files_are_looked_at() {
    let dir = TempDir::new();
    let mut made = board(&dir);
    made.state_mut().export_fabrication(&dir.path("out"), false);
    let mut window = window(NovaApp::new(None));
    window.state_mut().open_plots(&[dir.path("out")]);
    window.run();
    button(&mut window, "File");
    window.get_by_label_contains("Settings…").click();
    window.run();
    assert!(is_dialog_open(&window));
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
    button(&mut window, "ODB++");
    save(&mut window, "fab-odb.png");
    button(&mut window, "Gerber and drill files");
    button(&mut window, "Preview");
    save(&mut window, "fab-view.png");
    if let Some(files) = std::env::var_os("NOVA_PLOTS").map(PathBuf::from) {
        window.state_mut().open_plots(&[files]);
        window.run();
        save(&mut window, "fab-real.png");
    }
}

fn ask_for_drawing(window: &mut Window) {
    button(window, "File");
    button(window, "Export drawing of the board…");
}

fn choose(window: &mut Window, role: Role, name: &str) {
    window.get_by_role_and_label(role, name).click();
    window.run();
}

#[test]
fn the_board_is_drawn_as_a_document() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    ask_for_drawing(&mut window);
    // What has something on it is chosen at first.
    let is_chosen = |window: &Window, name: &str| {
        let choice = window.get_by_role_and_label(Role::CheckBox, name);
        choice.accesskit_node().toggled() == Some(Toggled::True)
    };
    assert!(is_chosen(&window, "Copper, Top") && is_chosen(&window, "Board edge"));
    assert!(!is_chosen(&window, "Solder paste, top") && !is_chosen(&window, "Notes"));
    choose(&mut window, Role::CheckBox, "Copper, Bottom");
    let file = dir.path("board.pdf");
    window.state_mut().export_board(&file);
    window.run();
    assert!(!is_dialog_open(&window));
    assert!(window.state().message().ends_with("board.pdf"));
    let pdf = std::fs::read_to_string(&file).unwrap();
    assert!(pdf.contains("(blink: Copper, Top, 1:1) Tj"), "{pdf}");
    assert!(pdf.contains("(blink: Print, top, 1:1) Tj"), "{pdf}");
    assert_eq!(pdf.matches("/Type /Page ").count(), 2);

    ask_for_drawing(&mut window);
    choose(&mut window, Role::RadioButton, "All on one page");
    choose(&mut window, Role::CheckBox, "All in black");
    window.state_mut().export_board(&file);
    let pdf = std::fs::read_to_string(&file).unwrap();
    assert!(pdf.contains("(blink, 1:1) Tj"), "{pdf}");
    assert_eq!(pdf.matches("/Type /Page ").count(), 1);
    assert!(!pdf.contains("0.784"), "{pdf}");
}

#[test]
fn the_board_is_drawn_as_a_picture() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    ask_for_drawing(&mut window);
    let place = |window: &Window| {
        let choice = window.get_by_role_and_label(Role::RadioButton, "SVG, one picture");
        choice.rect().min
    };
    let before = place(&window);
    choose(&mut window, Role::RadioButton, "SVG, one picture");
    assert!((place(&window) - before).length() < 1.0);
    choose(&mut window, Role::CheckBox, "Copper, Top");
    choose(&mut window, Role::RadioButton, "from the back");
    let file = dir.path("board.svg");
    window.state_mut().export_board(&file);
    let svg = std::fs::read_to_string(&file).unwrap();
    assert!(
        svg.starts_with("<svg ") && svg.contains("matrix(-1"),
        "{svg}"
    );
    assert!(svg.contains("id=\"print-top\"") && !svg.contains("id=\"copper-top\""));

    // Not over a part of the design, and nothing without a layer.
    let design = dir.path("blink/blink.nva_pcb");
    let before = std::fs::read(&design).unwrap();
    window.state_mut().export_board(&design);
    window.run();
    assert!(is_dialog_open(&window));
    assert_eq!(std::fs::read(&design).unwrap(), before);
}

fn ask_for_body(window: &mut Window) {
    button(window, "File");
    button(window, "Export 3D model of the board…");
}

#[test]
fn the_board_is_written_as_a_solid_body() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    ask_for_body(&mut window);
    assert!(is_dialog_open(&window));
    press(&mut window, Key::Escape);
    assert!(!is_dialog_open(&window));

    let file = dir.path("board.step");
    ask_for_body(&mut window);
    window.state_mut().export_body(&file);
    window.run();
    assert!(!is_dialog_open(&window));
    assert!(window.state().message().ends_with("board.step"));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("(20.,-20.,1.6)"), "{text}");

    // The model of a part is in the folder of its footprint.
    let library = dir.path("blink/lib");
    std::fs::create_dir_all(&library).unwrap();
    std::fs::copy(&file, library.join("whole.step")).unwrap();
    let lands = "(land 1 :smd :rect :at 0mm 0mm :size 1mm 1mm)";
    for (name, solid) in [("ONE", "whole.step"), ("TWO", "two.wrl")] {
        let text =
            format!("(footprint \"{name}\"\n  (format 1)\n  (solid \"{solid}\")\n  {lands})\n");
        std::fs::write(library.join(format!("{name}.nva_fp")), text).unwrap();
    }
    window.state_mut().open(&dir.path("blink"));
    let parts = ["ONE", "ONE", "TWO"].into_iter().zip(1..);
    let parts = parts.map(|(name, number)| {
        let part = Part {
            footprint: Some(name.into()),
            reference: format!("U{number}"),
            at: mm(5 * number, 10),
            ..Part::default()
        };
        Command::Add(Id::from_u128(100 + number as u128), Object::Part(part))
    });
    let outline = Contour::rectangle(mm(0, 0), mm(20, 20));
    let commands = parts.chain([Command::SetOutline(Some(outline))]).collect();
    let editor = window.state_mut().editor_mut().unwrap();
    editor.execute("Parts", commands).unwrap();
    window.run();
    ask_for_body(&mut window);
    choose(
        &mut window,
        Role::CheckBox,
        "Put the middle of the board at the origin",
    );
    window.state_mut().export_body(&file);
    window.run();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("(10.,-10.,1.6)"), "{text}");
    assert_eq!(text.matches("=MANIFOLD_SOLID_BREP(").count(), 2);
    // What is not there is told.
    assert!(shows(&window, "Not everything is in the file"));
    let notes = window.query_by_label_contains("Parts without a STEP model are left out: U3");
    assert!(notes.is_some());

    let design = dir.path("blink/blink.nva_pcb");
    window.state_mut().export_body(&design);
    window.run();
    assert!(window.state().message().contains("over a design file"));
}

/// Writes pictures of the popup to look at. Does nothing unless the variable
/// `NOVA_PICTURES` names a folder for them.
#[test]
fn pictures_of_the_popup() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) else {
        return;
    };
    let dir = TempDir::new();
    let mut window = board(&dir);
    ask_for_drawing(&mut window);
    let picture = window.render().unwrap();
    picture.save(folder.join("paper.png")).unwrap();
    button(&mut window, "Cancel");
    ask_for_body(&mut window);
    let picture = window.render().unwrap();
    picture.save(folder.join("body.png")).unwrap();
}
