//! Other projects that are put into the open one, and parts that are saved as
//! projects.

mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::TempDir;
use common::window::{Window, button, g, is_dialog_open, press, project, retype, shows};
use eframe::egui::{Key, Role};
use egui_kittest::kittest::Queryable;
use nova_app::Document;
use nova_core::{Board, Command, Contour, LabelKind, Object, Point, Project, Schematic, Track};
use nova_layout::{UpdateOptions, update_board};
use nova_parser::parser::project::open_project;

const MM: i64 = 1_000_000;

const R: &str = "parts/R";

const SYMBOLS: &str = r#"(symbols "parts"
  (format 1)
  (symbol "R" :prefix "R" :footprint "R_TEST"
    (pin 1 :passive :at 0mm -2.54mm :len 1.27mm :toward down)
    (pin 2 :passive :at 0mm 2.54mm :len 1.27mm :toward up)))
"#;

const FOOTPRINT: &str = r#"(footprint "R_TEST"
  (format 1)
  (land 1 :smd :rect :at -1mm 0mm :size 1mm 1mm)
  (land 2 :smd :rect :at 1mm 0mm :size 1mm 1mm)
  (solid "model.step"))
"#;

/// A saved project with two resistors between the port `IN` and ground, which
/// are joined by a track.
fn supply(dir: &TempDir) {
    let folder = dir.path("supply");
    drop(Document::create(&folder).unwrap());
    dir.write("supply/lib/parts.nva_sym", SYMBOLS);
    dir.write("supply/lib/R_TEST.nva_fp", FOOTPRINT);
    dir.write("supply/lib/model.step", "ISO-10303-21;");
    let mut document = Document::open(&folder).unwrap();
    let editor = &mut document.editor;
    editor.place_symbol(R, g(10, 10), 0, false).unwrap();
    editor.place_symbol(R, g(10, 14), 0, false).unwrap();
    editor.add_label("IN", LabelKind::Port, g(10, 8)).unwrap();
    editor
        .add_label("GND", LabelKind::Ground, g(10, 16))
        .unwrap();
    let step = update_board(editor.project(), UpdateOptions::default());
    editor
        .execute("Update", step.step.unwrap().commands)
        .unwrap();

    let parts = editor.project().board.parts.values();
    let first = parts.clone().find(|part| part.reference == "R1").unwrap();
    let (at, net) = (first.at, first.nets["2"].clone());
    let track = Track {
        from: Point { x: at.x + MM, ..at },
        to: Point {
            x: at.x + 3 * MM,
            ..at
        },
        width: MM / 4,
        net: Some(net),
        ..Track::default()
    };
    let outline = Contour::rectangle(Point::default(), Point { x: MM, y: MM });
    let commands = vec![
        Command::Add(nova_core::Id::from_u128(7), Object::Track(track)),
        Command::SetOutline(Some(outline)),
    ];
    editor.execute("Draw", commands).unwrap();
    document.save().unwrap();
}

fn design(window: &Window) -> &Project {
    window.state().editor().unwrap().project()
}

fn schematic(window: &Window) -> &Schematic {
    &design(window).schematic
}

fn board(window: &Window) -> &Board {
    &design(window).board
}

fn references(schematic: &Schematic) -> BTreeSet<&str> {
    let symbols = schematic.symbols.values();
    symbols.map(|symbol| &*symbol.reference).collect()
}

fn add_project(window: &mut Window, path: &Path) {
    window.state_mut().add_project(path);
    window.run();
}

fn save_picture(window: &mut Window, name: &str) {
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        let picture = window.render().unwrap();
        let path = Path::new(&folder).join(name);
        picture.save(path).unwrap();
    }
}

#[test]
fn a_project_is_added_as_a_block_with_its_board_and_its_parts() {
    let dir = TempDir::new();
    supply(&dir);
    let mut window = project(&dir);
    add_project(&mut window, &dir.path("supply"));
    assert!(shows(&window, "Add supply"));
    assert!(shows(&window, "Parts: 2, sheets: 1"));
    retype(&mut window, "Name", "");
    button(&mut window, "Add");
    assert!(shows(&window, "the name must not be empty"));
    // Nothing was copied for it.
    assert!(!dir.path("blink/lib/parts.nva_sym").exists());
    retype(&mut window, "Name", "Supply");
    assert!(!shows(&window, "the name must not be empty"));
    save_picture(&mut window, "piece-dialog.png");
    button(&mut window, "Add");
    assert!(!is_dialog_open(&window), "{}", window.state().message());

    let all = schematic(&window);
    assert_eq!((all.sheets.len(), all.blocks.len()), (2, 1));
    assert_eq!(references(all), ["R1", "R2"].into());
    let block = all.blocks.values().next().unwrap();
    assert_eq!((&*block.name, block.pins.len()), ("Supply", 1));
    let selected = window.state().editor().unwrap().selection().clone();
    assert_eq!(selected, all.blocks.keys().copied().collect());

    // The parts came along with the footprint and its model.
    let libraries = &design(&window).libraries;
    assert!(libraries.symbol(R).is_some());
    let footprint = libraries.footprint("R_TEST").unwrap();
    assert_eq!(footprint.solid.as_deref(), Some("R_TEST.step"));
    assert!(dir.path("blink/lib/R_TEST.step").is_file());

    // The board is as the schematic says, and has no outline.
    assert_eq!(board(&window).parts.len(), 2);
    assert_eq!(board(&window).tracks.len(), 1);
    assert_eq!(board(&window).outline, None);
    let update = update_board(design(&window), UpdateOptions::default());
    assert_eq!(update.changes, []);
    save_picture(&mut window, "piece.png");
    button(&mut window, "Show board");
    save_picture(&mut window, "piece-board.png");

    // It is one step, and it is written with the project.
    window.state_mut().save();
    let saved = open_project(dir.path("blink")).unwrap().project;
    assert_eq!(saved.schematic, *schematic(&window));
    assert_eq!(saved.board, *board(&window));
    assert!(window.state_mut().editor_mut().unwrap().undo());
    assert_eq!(schematic(&window).sheets.len(), 1);
    assert!(board(&window).parts.is_empty());
}

#[test]
fn a_project_goes_on_the_shown_sheet_alone() {
    let dir = TempDir::new();
    supply(&dir);
    let mut window = project(&dir);
    let other = SYMBOLS.replace("2.54mm", "3.81mm");
    dir.write("blink/lib/parts.nva_sym", &other);
    window.state_mut().open(&dir.path("blink"));
    window.run();
    add_project(&mut window, &dir.path("supply/supply.nva_prj"));
    // What has the same name here is told of.
    assert!(shows(&window, "These are something else in this project"));
    assert!(window.query_by_label("parts/R").is_some());
    let list = window.get_by_role_and_label(Role::ComboBox, "Its first sheet");
    list.click();
    window.run();
    button(&mut window, "Goes on the shown sheet");
    assert!(shows(&window, "Labels are joined"));
    button(&mut window, "Put what is on its board beside this one");
    save_picture(&mut window, "piece-others.png");
    press(&mut window, Key::Enter);
    assert!(!is_dialog_open(&window), "{}", window.state().message());
    let all = schematic(&window);
    assert_eq!((all.sheets.len(), all.blocks.len()), (1, 0));
    assert_eq!((all.symbols.len(), all.groups.len()), (2, 1));
    assert!(board(&window).parts.is_empty());

    // Giving up and a file that is not there change nothing.
    add_project(&mut window, &dir.path("supply"));
    press(&mut window, Key::Escape);
    assert!(!is_dialog_open(&window));
    add_project(&mut window, &dir.path("nowhere"));
    assert!(is_dialog_open(&window));
    assert_eq!(schematic(&window).symbols.len(), 2);
}

#[test]
fn a_board_of_more_layers_is_not_added() {
    let dir = TempDir::new();
    supply(&dir);
    let mut document = Document::open(&dir.path("supply")).unwrap();
    let editor = &mut document.editor;
    let (id, track) = editor.project().board.tracks.iter().next().unwrap();
    let (id, mut track) = (*id, track.clone());
    track.layer = nova_core::Layer::Inner(2);
    let commands = vec![
        Command::SetLayers(4),
        Command::Replace(id, Object::Track(track)),
    ];
    editor.execute("Draw", commands).unwrap();
    document.save().unwrap();
    drop(document);

    let mut window = project(&dir);
    let outline = Contour::rectangle(Point::default(), Point { x: MM, y: MM });
    let editor = window.state_mut().editor_mut().unwrap();
    let outline = vec![Command::SetOutline(Some(outline))];
    editor.execute("Draw", outline).unwrap();
    add_project(&mut window, &dir.path("supply"));
    button(&mut window, "Add");
    assert!(shows(&window, "it needs 4 layers of copper"));
    assert!(schematic(&window).blocks.is_empty());
    assert!(!dir.path("blink/lib/parts.nva_sym").exists());
    button(&mut window, "Put what is on its board beside this one");
    button(&mut window, "Add");
    assert!(!is_dialog_open(&window));
    assert_eq!(schematic(&window).blocks.len(), 1);
}

#[test]
fn the_selection_is_saved_as_a_project() {
    let dir = TempDir::new();
    supply(&dir);
    let mut window = project(&dir);
    add_project(&mut window, &dir.path("supply"));
    button(&mut window, "Add");
    // The block is selected.
    button(&mut window, "File");
    assert!(shows(&window, "Save the selection as a project…"));
    press(&mut window, Key::Escape);
    window.state_mut().save_selected(&dir.path("part"));
    window.run();
    assert!(!is_dialog_open(&window), "{}", window.state().message());
    let part = open_project(dir.path("part")).unwrap().project;
    assert_eq!(
        (part.schematic.sheets.len(), part.board.parts.len()),
        (2, 2)
    );
    assert_eq!((part.board.tracks.len(), part.board.outline), (1, None));
    assert_eq!(references(&part.schematic), ["R1", "R2"].into());
    assert!(part.libraries.footprint("R_TEST").is_some());
    assert!(dir.path("part/lib/R_TEST.step").is_file());

    // It can be added again, and is not written over.
    add_project(&mut window, &dir.path("part"));
    button(&mut window, "Add");
    assert_eq!(schematic(&window).symbols.len(), 4);
    window.state_mut().save_selected(&dir.path("part"));
    window.run();
    assert!(shows(&window, "already exists"));
    button(&mut window, "Close");
    window.state_mut().editor_mut().unwrap().select([]);
    window.state_mut().save_selected(&dir.path("nothing"));
    window.run();
    assert!(shows(&window, "nothing is selected"));
    assert!(!dir.path("nothing").exists());
}

#[test]
fn parts_of_modules_come_along_with_the_module() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let modules = include_str!("../../../example/files/chips.nva_mod");
    dir.write("blink/lib/chips.nva_mod", modules);
    window.state_mut().open(&dir.path("blink"));
    let editor = window.state_mut().editor_mut().unwrap();
    let part = "R_0603/Resistor/0603";
    editor.place_symbol(part, g(10, 10), 0, false).unwrap();
    let ids: Vec<_> = editor.project().schematic.symbols.keys().copied().collect();
    editor.select(ids);
    window.state_mut().save_selected(&dir.path("part"));
    window.run();
    assert!(!is_dialog_open(&window), "{}", window.state().message());
    let saved = open_project(dir.path("part")).unwrap().project;
    assert!(saved.libraries.symbol(part).is_some());
    assert!(saved.libraries.footprint("R_0603").is_some());
    // It was not on the board.
    assert_eq!(
        (saved.schematic.symbols.len(), saved.board.parts.len()),
        (1, 0)
    );
}
