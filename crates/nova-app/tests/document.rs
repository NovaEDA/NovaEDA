mod common;

use std::collections::BTreeMap;

use common::TempDir;
use nova_app::{Document, Recent};
use nova_core::{Board, Id, Part, Point, Side};
use nova_parser::parser::pcb_parser::{parse_pcb, save_pcb};

const R: &str = "std/Passive/R";

#[test]
fn a_new_project_has_the_default_symbols_and_is_saved_to_its_files() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    let mut document = Document::create(&folder).unwrap();
    assert_eq!(document.name(), "blink");
    assert!(folder.join("lib/std.nva_sym").exists());

    let editor = &mut document.editor;
    editor.place_symbol(R, Point::default(), 0, false).unwrap();
    assert!(document.editor.is_changed());
    document.save().unwrap();
    assert!(!document.editor.is_changed());
    drop(document);

    // A folder or its project file can be opened.
    let again = Document::open(&folder.join("blink.nva_prj")).unwrap();
    assert_eq!(again.editor.project().schematic.symbols.len(), 1);
    assert!(!again.editor.is_changed());
}

#[test]
fn a_project_is_open_only_once() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    let first = Document::create(&folder).unwrap();
    let error = Document::open(&folder).unwrap_err();
    assert!(error.contains("already open"), "{error}");
    drop(first);
    assert!(Document::open(&folder).is_ok());
}

#[test]
fn nothing_is_created_over_what_is_there_or_with_a_bad_name() {
    let dir = TempDir::new();
    std::fs::create_dir(dir.path("taken")).unwrap();
    assert!(Document::create(&dir.path("taken")).is_err());
    assert!(Document::create(&dir.path("  ")).is_err());
    assert!(Document::open(&dir.path("taken")).is_err());
}

#[test]
fn renaming_a_symbol_saves_the_part_on_the_board_too() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    let mut document = Document::create(&folder).unwrap();
    let id = (document.editor)
        .place_symbol(R, Point::default(), 0, false)
        .unwrap();
    document.save().unwrap();
    drop(document);

    let board_file = folder.join("blink.nva_pcb");
    let part = Part {
        symbol: Some(id),
        footprint: None,
        reference: "R1".into(),
        at: Point::default(),
        turn: 0,
        side: Side::Top,
    };
    let board = Board {
        parts: BTreeMap::from([(Id::new_v4(), part)]),
        ..Board::default()
    };
    save_pcb(&board_file, &board).unwrap();

    let mut document = Document::open(&folder).unwrap();
    document.editor.set_reference(id, "R7").unwrap();
    document.save().unwrap();
    let saved = parse_pcb(&board_file).unwrap();
    assert_eq!(saved.parts.values().next().unwrap().reference, "R7");
}

#[test]
fn the_recent_list_keeps_the_newest_first_and_is_stored() {
    let dir = TempDir::new();
    let file = dir.path("config/recent");
    let mut recent = Recent::load(Some(file.clone()));
    assert!(recent.paths().is_empty());
    let (one, two) = (dir.path("one"), dir.path("two"));
    recent.add(&one);
    recent.add(&two);
    recent.add(&one);
    assert_eq!(recent.paths(), [one.clone(), two]);
    assert_eq!(Recent::load(Some(file.clone())).paths(), recent.paths());

    for number in 0..20 {
        recent.add(&dir.path(&number.to_string()));
    }
    assert_eq!(recent.paths().len(), 10);
    assert_eq!(recent.paths()[0], dir.path("19"));

    // Without a file the list is only kept while the program runs.
    let mut unsaved = Recent::load(None);
    unsaved.add(&one);
    assert_eq!(unsaved.paths(), [one]);
}
