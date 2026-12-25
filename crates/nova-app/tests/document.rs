mod common;

use std::collections::BTreeMap;

use common::{KICAD_SHEET, TempDir};
use nova_app::{Document, Recent};
use nova_core::{Board, Footprint, Id, Part, Point, SymbolInfo, Variant};
use nova_parser::parser::pcb_parser::{parse_pcb, save_pcb};
use nova_parser::parser::sym_parser::{parse_sym, save_sym};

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
fn a_design_of_another_program_becomes_a_new_project() {
    let dir = TempDir::new();
    let (file, folder) = (dir.path("old.kicad_sch"), dir.path("blink"));
    std::fs::write(&file, KICAD_SHEET).unwrap();
    let (document, notes) = Document::import(&file, &folder).unwrap();
    assert_eq!(document.name(), "blink");
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(document.editor.project().schematic.symbols.len(), 1);
    assert!(!document.editor.is_changed());
    assert!(folder.join("lib/std.nva_sym").exists());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), KICAD_SHEET);

    // Nothing is written over, and nothing is left of what cannot be read.
    assert!(Document::import(&file, &folder).is_err());
    std::fs::write(&file, "(kicad_sch (wire))").unwrap();
    let error = Document::import(&file, &dir.path("other")).unwrap_err();
    assert!(error.contains("old.kicad_sch"), "{error}");
    assert!(!dir.path("other").exists());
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
        reference: "R1".into(),
        ..Part::default()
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

fn symbol(name: &str) -> SymbolInfo {
    SymbolInfo {
        name: name.into(),
        about: Some("mine".into()),
        ..SymbolInfo::default()
    }
}

#[test]
fn a_symbol_is_saved_in_a_library_of_the_project() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    let mut document = Document::create(&folder).unwrap();
    let std = folder.join("lib/std.nva_sym");
    // Changed by another program in the meantime.
    let mut library = parse_sym(&std).unwrap();
    library.put("Other", symbol("Lamp")).unwrap();
    save_sym(&std, &library).unwrap();

    document.save_symbol("std", "Passive", symbol("R")).unwrap();
    document
        .save_symbol("std", "Sensor/Light", symbol("LDR"))
        .unwrap();
    document.save_symbol("own", "", symbol("Chip")).unwrap();
    let about = |document: &Document, lib: &str| {
        let info = document.editor.project().libraries.symbol(lib)?;
        info.about
    };
    let names = [
        "std/Passive/R",
        "std/Sensor/Light/LDR",
        "std/Other/Lamp",
        "own/Chip",
    ];
    for lib in names {
        assert_eq!(about(&document, lib).as_deref(), Some("mine"), "{lib}");
    }
    let libraries: Vec<&str> = document.symbol_libraries().collect();
    assert_eq!(libraries, ["std", "own"]);
    assert_eq!(document.library_folder("own"), Some(&*folder.join("lib")));
    assert!(!document.editor.is_changed());
    drop(document);

    let again = Document::open(&folder).unwrap();
    for lib in names.into_iter().chain(["std/Diode/LED"]) {
        assert!(about(&again, lib).is_some(), "{lib}");
    }
}

#[test]
fn a_symbol_that_cannot_be_saved_leaves_the_library_as_it_was() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    let mut document = Document::create(&folder).unwrap();
    let std = folder.join("lib/std.nva_sym");
    let before = std::fs::read_to_string(&std).unwrap();
    let mut error = |library: &str, group: &str, name: &str| {
        (document.save_symbol(library, group, symbol(name))).unwrap_err()
    };
    assert!(error("std", "", "Passive").contains("is a group"));
    assert!(error("std", "Passive/R", "0603").contains("is a symbol"));
    assert!(error("../out", "", "R").contains("not a usable library name"));
    assert!(error("new", "", "a/b").contains("cannot be a name"));
    assert_eq!(std::fs::read_to_string(&std).unwrap(), before);
    assert!(!folder.join("lib/new.nva_sym").exists());

    // Nor is a file written over that is no library of the project.
    std::fs::write(folder.join("lib/late.nva_sym"), "mine").unwrap();
    let error = document.save_symbol("late", "", symbol("R")).unwrap_err();
    assert!(error.contains("late.nva_sym"), "{error}");
}

/// Makes the project look for symbols in `folder` alone.
fn look_in(project: &std::path::Path, folder: &str) {
    let manifest = project.join("blink.nva_prj");
    let text = std::fs::read_to_string(&manifest).unwrap();
    let line = (text.lines().find(|line| line.starts_with("symbols"))).unwrap();
    let text = text.replace(line, &format!("symbols = [\"{folder}\"]"));
    std::fs::write(&manifest, text).unwrap();
}

#[test]
fn nothing_is_written_outside_of_the_project() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    drop(Document::create(&folder).unwrap());
    let shared = dir.path("shared");
    std::fs::rename(folder.join("lib"), &shared).unwrap();
    let before = std::fs::read_to_string(shared.join("std.nva_sym")).unwrap();
    look_in(&folder, "../shared");

    // What is there is read, but neither changed nor added to.
    let mut document = Document::open(&folder).unwrap();
    let libraries = &document.editor.project().libraries;
    assert!(libraries.symbol("std/Passive/R").is_some());
    assert_eq!(document.symbol_libraries().count(), 0);
    for library in ["std", "new"] {
        let error = (document.save_symbol(library, "", symbol("Chip"))).unwrap_err();
        assert!(error.contains("outside of the project"), "{error}");
    }
    let after = std::fs::read_to_string(shared.join("std.nva_sym")).unwrap();
    assert_eq!(after, before);
    assert!(!shared.join("new.nva_sym").exists());
}

#[cfg(unix)]
#[test]
fn a_link_does_not_lead_out_of_the_project() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    drop(Document::create(&folder).unwrap());
    let shared = dir.path("shared");
    std::fs::rename(folder.join("lib"), &shared).unwrap();
    std::os::unix::fs::symlink(&shared, folder.join("lib")).unwrap();
    look_in(&folder, "lib/more");

    let mut document = Document::open(&folder).unwrap();
    let error = (document.save_symbol("new", "", symbol("Chip"))).unwrap_err();
    assert!(error.contains("outside of the project"), "{error}");
    assert!(!shared.join("more").exists());
}

#[test]
fn a_folder_that_is_not_there_does_not_lead_out_of_the_project() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    drop(Document::create(&folder).unwrap());
    let mut document = Document::open(&folder).unwrap();
    // A folder that is missing now, but may be made later.
    std::fs::remove_dir_all(folder.join("lib")).unwrap();
    document.save_symbol("new", "", symbol("Chip")).unwrap();
    assert!(folder.join("lib/new.nva_sym").exists());
    drop(document);

    look_in(&folder, "lib/none/../../../out");
    if let Ok(mut document) = Document::open(&folder) {
        let error = (document.save_symbol("new", "", symbol("Chip"))).unwrap_err();
        assert!(error.contains("outside of the project"), "{error}");
    }
    assert!(!dir.path("out").exists());
}

#[test]
fn a_footprint_is_written_only_into_the_project() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    let mut document = Document::create(&folder).unwrap();
    let footprint = |name: &str| Footprint {
        name: name.into(),
        ..Footprint::default()
    };
    document.save_footprint(footprint("CHIP"), None).unwrap();
    assert!(folder.join("lib/CHIP.nva_fp").exists());
    let error = (document.save_footprint(footprint("../out"), None)).unwrap_err();
    assert!(error.contains("not a usable footprint name"), "{error}");
    // A file that is no footprint of the project is not written over.
    std::fs::write(folder.join("lib/late.nva_fp"), "mine").unwrap();
    let error = (document.save_footprint(footprint("late"), None)).unwrap_err();
    assert!(error.contains("late.nva_fp"), "{error}");
    drop(document);

    let shared = dir.path("shared");
    std::fs::remove_file(folder.join("lib/late.nva_fp")).unwrap();
    std::fs::rename(folder.join("lib"), &shared).unwrap();
    let manifest = folder.join("blink.nva_prj");
    let text = std::fs::read_to_string(&manifest).unwrap();
    let line = (text.lines().find(|line| line.starts_with("footprints"))).unwrap();
    let text = text.replace(line, "footprints = [\"../shared\"]");
    std::fs::write(&manifest, text).unwrap();
    let mut document = Document::open(&folder).unwrap();
    assert_eq!(document.editor.project().libraries.footprints.len(), 1);
    for name in ["CHIP", "new"] {
        let error = (document.save_footprint(footprint(name), None)).unwrap_err();
        assert!(error.contains("outside of the project"), "{error}");
        let error = document.check_footprint(name).unwrap_err();
        assert!(error.contains("outside of the project"), "{error}");
    }
    assert!(!shared.join("new.nva_fp").exists());
}

/// What the files of the project `blink` say.
fn on_disk(dir: &TempDir) -> (String, String) {
    let read = |name| std::fs::read_to_string(dir.path(name)).unwrap();
    (read("blink/blink.nva_sch"), read("blink/blink.nva_pcb"))
}

fn copies(dir: &TempDir) -> usize {
    let entries = std::fs::read_dir(dir.path("blink")).unwrap();
    let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    names.filter(|name| name.ends_with(".autosave")).count()
}

#[test]
fn a_copy_of_what_is_not_saved_is_kept_beside_the_files_until_it_is() {
    let dir = TempDir::new();
    let mut document = Document::create(&dir.path("blink")).unwrap();
    let saved = on_disk(&dir);
    document.keep_copy().unwrap();
    assert_eq!(copies(&dir), 0, "there is nothing to lose yet");

    let editor = &mut document.editor;
    editor.place_symbol(R, Point::default(), 0, false).unwrap();
    assert!(document.lacks_copy());
    document.keep_copy().unwrap();
    assert!(!document.lacks_copy());
    assert_eq!(copies(&dir), 1, "the board is as it was");
    assert_eq!(on_disk(&dir), saved);

    document.save().unwrap();
    assert_eq!(copies(&dir), 0);
    assert!(!document.lacks_copy());

    // One of steps that were taken back is of no use.
    let editor = &mut document.editor;
    editor.place_symbol(R, Point::default(), 0, false).unwrap();
    document.keep_copy().unwrap();
    document.editor.undo();
    assert!(document.lacks_copy());
    document.keep_copy().unwrap();
    assert_eq!(copies(&dir), 0);
}

#[test]
fn what_was_not_saved_is_found_again_and_is_one_step() {
    let dir = TempDir::new();
    let mut document = Document::create(&dir.path("blink")).unwrap();
    assert!(document.lost().is_none());
    let editor = &mut document.editor;
    editor.place_symbol(R, Point::default(), 0, false).unwrap();
    document.keep_copy().unwrap();
    // As if the program was ended by something else.
    drop(document);

    let mut document = Document::open(&dir.path("blink")).unwrap();
    assert!(!document.editor.is_changed());
    assert_eq!(document.lost().unwrap().changes, 1);
    document.recover("Recover").unwrap();
    assert!(document.lost().is_none());
    assert_eq!(document.editor.project().schematic.symbols.len(), 1);
    assert!(document.editor.is_changed());
    assert_eq!(copies(&dir), 1, "it is not saved yet");
    assert_eq!(
        document.editor.history().undo_names().next(),
        Some("Recover")
    );
    drop(document);

    let mut document = Document::open(&dir.path("blink")).unwrap();
    assert!(document.lost().is_some());
    document.forget_copy();
    assert_eq!(copies(&dir), 0);
    assert!(document.lost().is_none());
}

#[test]
fn a_copy_that_is_of_no_use_is_not_offered() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    drop(Document::create(&folder).unwrap());
    let copy = folder.join("blink.nva_sch.autosave");
    // The same as what is saved.
    std::fs::copy(folder.join("blink.nva_sch"), &copy).unwrap();
    assert!(Document::open(&folder).unwrap().lost().is_none());
    // Something that cannot be read is left alone.
    std::fs::write(&copy, "(schem").unwrap();
    assert!(Document::open(&folder).unwrap().lost().is_none());
    assert!(copy.exists());
}

#[test]
fn a_copy_of_a_new_sheet_brings_it_back() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    let mut document = Document::create(&folder).unwrap();
    let before = on_disk(&dir);
    let power = document.add_sheet("Power").unwrap();
    (document.editor)
        .place_symbol(R, Point::default(), 0, false)
        .unwrap();
    document.keep_copy().unwrap();
    // Nothing says that there is another sheet but the copies.
    assert_eq!(on_disk(&dir), before);
    let manifest = std::fs::read_to_string(folder.join("blink.nva_prj")).unwrap();
    assert!(!manifest.contains("Power"));
    assert!(folder.join("sheets/Power.nva_sch.autosave").exists());
    assert!(!folder.join("sheets/Power.nva_sch").exists());
    let design = document.editor.project().schematic.clone();
    drop(document);

    let mut document = Document::open(&folder).unwrap();
    assert_eq!(document.lost().unwrap().changes, 2);
    document.recover("Recover").unwrap();
    assert_eq!(document.editor.project().schematic, design);
    assert!(design.sheet(power).is_some());
    document.save().unwrap();
    assert_eq!(copies(&dir), 0);
    assert!(!folder.join("sheets/Power.nva_sch.autosave").exists());
    assert!(folder.join("sheets/Power.nva_sch").exists());
    drop(document);

    // A sheet that is not changed needs no copy.
    let mut document = Document::open(&folder).unwrap();
    assert_eq!(document.editor.project().schematic, design);
    (document.editor)
        .place_symbol(R, Point::default(), 0, false)
        .unwrap();
    document.keep_copy().unwrap();
    assert_eq!(copies(&dir), 1);
    assert!(!folder.join("sheets/Power.nva_sch.autosave").exists());
    // Nor does one on which everything was undone.
    document.editor.undo();
    document.add_sheet("Audio").unwrap();
    document.keep_copy().unwrap();
    assert!(!folder.join("blink.nva_sch.autosave").exists());
    assert!(folder.join("sheets/Audio.nva_sch.autosave").exists());
    drop(document);
    let mut document = Document::open(&folder).unwrap();
    document.forget_copy();
    assert_eq!(copies(&dir), 0);
    assert!(!folder.join("sheets/Audio.nva_sch.autosave").exists());
}

#[test]
fn a_new_sheet_does_not_take_a_file_that_is_there() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    let mut document = Document::create(&folder).unwrap();
    std::fs::create_dir(folder.join("sheets")).unwrap();
    std::fs::write(folder.join("sheets/Power.nva_sch"), "mine").unwrap();
    let id = document.add_sheet("Power").unwrap();
    let schematic = &document.editor.project().schematic;
    assert_eq!(schematic.sheet(id).unwrap().file, "sheets/Power_2.nva_sch");
}

#[test]
fn a_copy_knows_the_variants() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    let mut document = Document::create(&folder).unwrap();
    let lite = Variant {
        name: "Lite".into(),
        about: "Small".into(),
    };
    let wanted = [(lite, None)];
    document.editor.set_variants(&wanted).unwrap();
    document.keep_copy().unwrap();
    drop(document);
    let mut document = Document::open(&folder).unwrap();
    assert!(document.editor.project().schematic.variants.is_empty());
    document.recover("Recover").unwrap();
    assert_eq!(
        document.editor.project().schematic.variants,
        [wanted[0].0.clone()]
    );
    document.save().unwrap();
    assert_eq!(copies(&dir), 0);
    drop(document);
    let document = Document::open(&folder).unwrap();
    assert_eq!(document.editor.project().schematic.variants[0], wanted[0].0);
}
