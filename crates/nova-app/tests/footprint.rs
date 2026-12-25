//! Making and changing footprints in the window.

mod common;

use common::TempDir;
use common::window::{
    Window, button, click_at, command, drag, is_dialog_open, press, project, retype, screen, shows,
    window,
};
use std::path::PathBuf;

use eframe::egui::{Key, Role};
use egui_kittest::kittest::Queryable;
use nova_app::NovaApp;
use nova_core::{Footprint, InkShape, Land, LandKind, LandShape, Point, Size};
use nova_layout::{FootprintEditor, FootprintTool};
use nova_parser::parser::fp_parser::{parse_fp, save_fp};

const MM: i64 = 1_000_000;

/// A point so many tenths of a millimeter right of and below the origin.
fn t(x: i64, y: i64) -> Point {
    Point {
        x: x * MM / 10,
        y: y * MM / 10,
    }
}

fn size(width: i64, height: i64) -> Size {
    let Point { x, y } = t(width, height);
    Size {
        width: x,
        height: y,
    }
}

fn drawing(window: &Window) -> &FootprintEditor {
    (window.state().footprint_editor()).expect("a footprint is open")
}

fn click(window: &mut Window, point: Point) {
    let at = screen(window, point);
    click_at(window, at);
}

fn menu(window: &mut Window, title: &str, entry: &str) {
    button(window, title);
    button(window, entry);
}

/// Opens an empty footprint `CHIP`.
fn new_footprint(window: &mut Window) {
    menu(window, "Design", "New footprint…");
    retype(window, "Name", "CHIP");
    button(window, "Create");
}

/// Clicks a button of the popup that is open.
fn answer(window: &mut Window, label: &str) {
    let dialog = window.get_by_role(Role::Dialog);
    dialog.get_by_label(label).click();
    window.run();
}

fn answer_repeat(window: &mut Window) {
    // The title is called the same.
    let dialog = window.get_by_role(Role::Dialog);
    (dialog.get_by_role_and_label(Role::Button, "Repeat")).click();
    window.run();
}

/// Chooses one of the entries of a list of the panel.
fn choose(window: &mut Window, field: &str, choice: &str) {
    (window.get_by_role_and_label(Role::ComboBox, field)).click();
    window.run();
    // A tool can be called the same; the list was opened last.
    let mut choices = window.get_all_by_label(choice);
    choices.next_back().unwrap().click();
    drop(choices);
    window.run();
}

/// Types a value in the panel and leaves the field.
fn enter(window: &mut Window, field: &str, text: &str) {
    retype(window, field, text);
    press(window, Key::Enter);
}

/// What the design knows of a footprint.
fn known<'w>(window: &'w Window, name: &str) -> Option<&'w Footprint> {
    let libraries = &window.state().editor()?.project().libraries;
    (libraries.footprints.iter()).find(|footprint| footprint.name == name)
}

#[test]
fn a_footprint_is_drawn_and_saved() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_footprint(&mut window);
    assert!(!is_dialog_open(&window), "{}", window.state().message());
    // It takes the place of the sheet.
    assert!(window.query_by_label("Schematic").is_none());
    window.get_by_label("Footprint drawing");
    assert!(window.state().title().starts_with("CHIP - blink"));

    press(&mut window, Key::P);
    click(&mut window, t(-10, 0));
    click(&mut window, t(10, 0));
    assert!(drawing(&window).steps().is_changed());
    command(&mut window, Key::S);
    let message = window.state().message();
    assert!(!drawing(&window).steps().is_changed(), "{message}");

    let saved = parse_fp(dir.path("blink/lib/CHIP.nva_fp")).unwrap();
    let pads: Vec<_> = (saved.lands.iter())
        .map(|land| (&*land.number, land.at))
        .collect();
    assert_eq!(pads, [("1", t(-10, 0)), ("2", t(10, 0))]);
    assert_eq!(known(&window, "CHIP"), Some(&saved));
    // The sheet itself was not changed.
    assert!(!window.state().editor().unwrap().is_changed());
    button(&mut window, "Close");
    window.get_by_label("Schematic");
}

#[test]
fn the_drawing_tools_are_in_the_column_and_have_keys() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_footprint(&mut window);
    let sheet = window.get_by_label("Footprint drawing").rect();
    for name in [
        "Select",
        "Pad",
        "Through pad",
        "Hole",
        "Line",
        "Arc",
        "Circle",
        "Box",
        "Polygon",
        "Text",
        "Courtyard",
    ] {
        let tool = window.get_by_label(name).rect();
        assert!(tool.right() <= sheet.left(), "{name}");
    }
    button(&mut window, "Hole");
    assert_eq!(*drawing(&window).tool(), FootprintTool::Hole);
    press(&mut window, Key::Escape);
    assert_eq!(*drawing(&window).tool(), FootprintTool::Select);

    press(&mut window, Key::T);
    click(&mut window, t(0, 0));
    let land = &drawing(&window).footprint().lands[0];
    assert!(land.kind == LandKind::Thru && land.drill.is_some());
    press(&mut window, Key::K);
    click(&mut window, t(-20, -20));
    click(&mut window, t(20, 20));
    let area = drawing(&window).footprint().keepout.as_ref().unwrap();
    assert_eq!(area.corners.len(), 4);
}

#[test]
fn every_figure_can_be_drawn() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_footprint(&mut window);
    for (key, clicks) in [
        (Key::L, &[(-20, -20), (20, -20), (20, -20)][..]),
        (Key::A, &[(-10, 10), (10, 10), (0, 20)]),
        (Key::C, &[(0, 0), (5, 0)]),
        (Key::B, &[(-10, -10), (10, 10)]),
        (Key::G, &[(-30, 0), (-25, 5), (-30, 5), (-30, 0)]),
        (Key::X, &[(0, -30)]),
    ] {
        press(&mut window, key);
        for &(x, y) in clicks {
            click(&mut window, t(x, y));
        }
    }
    let shapes = drawing(&window).footprint().ink.iter();
    let kinds: Vec<u8> = shapes
        .map(|ink| match &ink.shape {
            InkShape::Line { .. } => 0,
            InkShape::Arc { .. } => 1,
            InkShape::Circle { .. } => 2,
            InkShape::Polygon { contour, .. } => contour.corners.len() as u8,
            InkShape::Text(_) => 5,
        })
        .collect();
    assert_eq!(kinds, [0, 1, 2, 4, 3, 5]);
    command(&mut window, Key::S);
    assert!(!drawing(&window).steps().is_changed());
}

#[test]
fn boxes_and_lines_can_be_dragged() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_footprint(&mut window);
    for (key, from, to) in [
        (Key::B, t(-10, -10), t(10, 10)),
        (Key::L, t(-20, 20), t(20, 20)),
    ] {
        press(&mut window, key);
        let (from, to) = (screen(&window, from), screen(&window, to));
        drag(&mut window, from, to);
        // Nothing goes on from where it was let go.
        let tool = drawing(&window).tool();
        assert!(matches!(tool, FootprintTool::Draw { pen, .. } if pen.begun().is_empty()));
    }
    assert_eq!(drawing(&window).footprint().ink.len(), 2);
}

#[test]
fn the_values_of_a_pad_are_typed() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_footprint(&mut window);
    press(&mut window, Key::P);
    click(&mut window, t(0, 0));
    // The one just placed is there to be changed.
    for (field, text) in [
        ("Number", "A7"),
        ("Width", "1.6"),
        ("Height", "0.9mm"),
        ("X", "-1"),
        ("Corner radius", "0.2"),
        ("Rotation", "45"),
    ] {
        enter(&mut window, field, text);
    }
    let land = |window: &Window| drawing(window).footprint().lands[0].clone();
    let pad = land(&window);
    assert_eq!((&*pad.number, pad.at, pad.turn), ("A7", t(-10, 0), 45_000));
    assert_eq!((pad.size, pad.corner), (size(16, 9), 2 * MM / 10));

    for (field, text, reason) in [
        ("Number", "a b", "cannot be the number of a pad"),
        ("Width", "wide", "not a length"),
        ("Height", "0", "a size must be more than zero"),
        (
            "Corner radius",
            "3",
            "must not be larger than half of the pad",
        ),
    ] {
        enter(&mut window, field, text);
        assert!(shows(&window, reason), "{}", window.state().message());
        assert_eq!(land(&window), pad);
    }

    // What goes with the kind and the shape comes and goes with them.
    assert!(window.query_by_label("Hole width").is_none());
    choose(&mut window, "Type", "Through hole");
    enter(&mut window, "Hole width", "0.5");
    choose(&mut window, "Shape", "Oval");
    assert!(window.query_by_label("Corner radius").is_none());
    let pad = land(&window);
    assert_eq!((pad.kind, pad.shape), (LandKind::Thru, LandShape::Oval));
    assert_eq!(pad.drill.unwrap().width, MM / 2);
    choose(&mut window, "Shape", "Polygon");
    enter(&mut window, "X1", "-0.9");
    let outline = &land(&window).outline;
    assert_eq!(outline.corners[0].at.x, -9 * MM / 10);
}

#[test]
fn the_properties_of_a_footprint_are_typed() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_footprint(&mut window);
    retype(&mut window, "Description", "A \"small\" chip");
    retype(&mut window, "3D model", "models/chip.step");
    // What is still being typed is saved too.
    command(&mut window, Key::S);
    let saved = known(&window, "CHIP").unwrap();
    assert_eq!(saved.about.as_deref(), Some("A \"small\" chip"));
    assert_eq!(saved.solid.as_deref(), Some("models/chip.step"));

    enter(&mut window, "3D model", "/tmp/chip.step");
    assert!(shows(&window, "absolute paths are not allowed"));
    let solid = &drawing(&window).footprint().solid;
    assert_eq!(solid.as_deref(), Some("models/chip.step"));
}

#[test]
fn pads_are_repeated() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_footprint(&mut window);
    press(&mut window, Key::P);
    click(&mut window, t(0, 0));
    button(&mut window, "Repeat…");
    assert!(is_dialog_open(&window));
    for (field, text) in [
        ("Columns", "4"),
        ("Rows", "2"),
        ("Column pitch", "1.27"),
        ("Row pitch", "many"),
    ] {
        retype(&mut window, field, text);
    }
    answer_repeat(&mut window);
    assert!(is_dialog_open(&window) && shows(&window, "many: not a length"));
    retype(&mut window, "Row pitch", "5");
    answer_repeat(&mut window);
    assert!(!is_dialog_open(&window));
    let lands = &drawing(&window).footprint().lands;
    let last = lands.last().unwrap();
    let there = Point {
        x: 3 * 1_270_000,
        y: 5 * MM,
    };
    assert_eq!((lands.len(), &*last.number, last.at), (8, "8", there));
}

#[test]
fn the_grid_can_be_chosen() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_footprint(&mut window);
    choose(&mut window, "Grid", "0.5 mm");
    press(&mut window, Key::P);
    click(&mut window, t(8, 2));
    assert_eq!(drawing(&window).footprint().lands[0].at, t(10, 0));
}

#[test]
fn unsaved_changes_of_a_footprint_are_asked_about() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_footprint(&mut window);
    press(&mut window, Key::P);
    click(&mut window, t(0, 0));
    command(&mut window, Key::Q);
    assert!(shows(&window, "Save the changes to CHIP?"));
    button(&mut window, "Cancel");
    assert!(window.state().title().starts_with("CHIP* - blink"));
    button(&mut window, "Close");
    button(&mut window, "Discard");
    assert!(window.state().footprint_editor().is_none());
    assert!(known(&window, "CHIP").is_none());
    assert!(!dir.path("blink/lib/CHIP.nva_fp").exists());
}

/// A project with a footprint in a folder of its own, and one in a module.
fn with_footprints(dir: &TempDir) -> Window {
    const MODULE: &str = r#"{
      "format_version": "1.0.0",
      "modules": [
        {
          "name": "chips",
          "sym": ["(symbols \"chips\" (format 1) (symbol \"X\" :prefix \"U\" :footprint \"chips\"))"],
          "fp": ["(footprint \"chips\" (format 1))"]
        }
      ]
    }"#;
    let folder = dir.path("blink");
    drop(nova_app::Document::create(&folder).unwrap());
    std::fs::create_dir(folder.join("lib/small")).unwrap();
    let footprint = Footprint {
        name: "R_0603".into(),
        about: Some("Small".into()),
        solid: Some("r.step".into()),
        ..Footprint::default()
    };
    save_fp(folder.join("lib/small/any.nva_fp"), &footprint).unwrap();
    std::fs::write(folder.join("lib/chips.nva_mod"), MODULE).unwrap();
    let mut app = NovaApp::new(None);
    app.open(&folder);
    assert!(app.editor().is_some(), "{}", app.message());
    window(app)
}

#[test]
fn a_footprint_is_chosen_and_saved_where_it_was() {
    let dir = TempDir::new();
    let mut window = with_footprints(&dir);
    menu(&mut window, "Design", "Edit footprint…");
    button(&mut window, "R_0603");
    assert!(shows(&window, "Small"));
    answer(&mut window, "Edit");
    press(&mut window, Key::P);
    click(&mut window, t(0, 0));
    command(&mut window, Key::S);
    let file = dir.path("blink/lib/small/any.nva_fp");
    assert_eq!(parse_fp(&file).unwrap().lands.len(), 1);

    // Under another name it goes beside it, so that its model is still found.
    button(&mut window, "Save as…");
    for (name, reason) in [
        ("R_0603", "there is a footprint R_0603 already"),
        ("chips", "there is a footprint chips already"),
        ("a/b", "not a usable footprint name"),
        ("", "not a usable footprint name"),
    ] {
        retype(&mut window, "Name", name);
        press(&mut window, Key::Enter);
        assert!(is_dialog_open(&window) && shows(&window, reason), "{name}");
    }
    retype(&mut window, "Name", "R_big");
    press(&mut window, Key::Enter);
    assert!(!is_dialog_open(&window));
    let copy = parse_fp(dir.path("blink/lib/small/R_big.nva_fp")).unwrap();
    assert_eq!((&*copy.name, copy.lands.len()), ("R_big", 1));
    assert!(parse_fp(&file).is_ok());
    assert!(known(&window, "R_big").is_some() && known(&window, "R_0603").is_some());
}

#[test]
fn a_footprint_as_large_as_a_file_can_say_is_shown() {
    let dir = TempDir::new();
    let mut window = with_footprints(&dir);
    let far = |number: &str, x, y| Land {
        number: number.into(),
        at: Point { x, y },
        size: size(10, 10),
        ..Land::default()
    };
    let (low, high) = (i64::MIN + MM, i64::MAX - MM);
    let footprint = Footprint {
        name: "R_0603".into(),
        lands: vec![far("1", low, low), far("2", high, high)],
        ..Footprint::default()
    };
    save_fp(dir.path("blink/lib/small/any.nva_fp"), &footprint).unwrap();
    let path = dir.path("blink/blink.nva_prj");
    window.state_mut().open(&path);
    window.run();
    menu(&mut window, "Design", "Edit footprint…");
    button(&mut window, "R_0603");
    answer(&mut window, "Edit");
    assert_eq!(drawing(&window).footprint().lands.len(), 2);
    for key in [Key::Minus, Key::Minus, Key::Plus, Key::Home] {
        press(&mut window, key);
    }
    button(&mut window, "Fit");
}

#[test]
fn a_footprint_of_a_module_is_not_changed() {
    let dir = TempDir::new();
    let mut window = with_footprints(&dir);
    menu(&mut window, "Design", "Edit footprint…");
    button(&mut window, "chips");
    answer(&mut window, "Edit");
    assert!(shows(&window, "footprints of a module cannot be changed"));
    assert!(window.state().footprint_editor().is_none());
}

#[test]
fn the_list_of_pads_leads_to_them() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_footprint(&mut window);
    press(&mut window, Key::P);
    for x in [-20, 0, 20] {
        click(&mut window, t(x, 0));
    }
    press(&mut window, Key::Escape);
    button(&mut window, "2  Surface");
    let selected: Vec<_> = drawing(&window).selection().iter().collect();
    assert_eq!(selected, [&nova_layout::PieceId::Land(1)]);
    press(&mut window, Key::Delete);
    assert_eq!(drawing(&window).footprint().lands.len(), 2);
    command(&mut window, Key::Z);
    assert_eq!(drawing(&window).footprint().lands.len(), 3);
}

#[test]
fn a_footprint_that_comes_along_is_added_to_the_project() {
    let dir = TempDir::new();
    let mut window = with_footprints(&dir);
    menu(&mut window, "Design", "Edit footprint…");
    // Those of the project are listed before.
    window.get_by_label("Built-in");
    window.get_by_role(Role::TextInput).type_text("soic-8");
    window.run();
    assert!(shows(
        &window,
        "SOIC with 8 pins, 3.9 x 4.9 mm, 1.27 mm pitch"
    ));
    let file = dir.path("blink/lib/SOIC-8.nva_fp");
    assert!(!file.exists());
    answer(&mut window, "Edit");
    assert_eq!(drawing(&window).footprint().lands.len(), 8);
    assert_eq!(parse_fp(&file).unwrap().lands.len(), 8);
    assert!(known(&window, "SOIC-8").is_some());

    // It is one of the project from now on, and listed once.
    button(&mut window, "Close");
    menu(&mut window, "Design", "Edit footprint…");
    window.get_by_role(Role::TextInput).type_text("soic-8");
    window.run();
    let dialog = window.get_by_role(Role::Dialog);
    assert_eq!(
        dialog
            .get_all_by_role_and_label(Role::Button, "SOIC-8")
            .count(),
        1
    );
}

#[test]
fn a_footprint_is_made_from_numbers() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    menu(&mut window, "Design", "Generate footprint…");
    retype(&mut window, "Name", "X-10");
    retype(&mut window, "Pins on each side", "5");
    retype(&mut window, "Pitch", "0.3");
    // Why it cannot be made is said at once.
    assert!(shows(&window, "the pitch must be larger than the pads"));
    answer(&mut window, "Create");
    assert!(is_dialog_open(&window));
    retype(&mut window, "Pitch", "0.8");
    retype(&mut window, "Left out", "2, 4 9");
    answer(&mut window, "Create");
    assert!(!is_dialog_open(&window), "{}", window.state().message());
    let made = drawing(&window).footprint();
    assert_eq!((&*made.name, made.lands.len()), ("X-10", 7));
    assert_eq!(made.lands[1].at.y, 0);
    let saved = parse_fp(dir.path("blink/lib/X-10.nva_fp")).unwrap();
    assert_eq!(known(&window, "X-10"), Some(&saved));

    // The same name cannot be used again; other packages have other numbers.
    button(&mut window, "Close");
    menu(&mut window, "Design", "Generate footprint…");
    choose(&mut window, "Package", "Pin header");
    assert!(window.query_by_label("Pins on each side").is_none());
    retype(&mut window, "Name", "X-10");
    answer(&mut window, "Create");
    assert!(shows(&window, "there is a footprint X-10 already"));
    retype(&mut window, "Name", "Y");
    retype(&mut window, "Rows", "3");
    retype(&mut window, "Columns", "2");
    press(&mut window, Key::Enter);
    assert_eq!(drawing(&window).footprint().lands.len(), 6);
}

/// Writes pictures of the window to look at, if `NOVA_PICTURES` names a
/// folder for them.
#[test]
fn pictures_of_the_footprint_editor() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) else {
        return;
    };
    let write = |window: &mut Window, name: &str| {
        window.render().unwrap().save(folder.join(name)).unwrap();
    };
    let dir = TempDir::new();
    let mut window = with_footprints(&dir);
    menu(&mut window, "Design", "Edit footprint…");
    window.get_by_role(Role::TextInput).type_text("qf");
    window.run();
    write(&mut window, "footprint-choose.png");
    press(&mut window, Key::Escape);
    for (at, name) in [
        "Chip",
        "Pins on two sides",
        "Pins and a tab",
        "Pins on four sides",
    ]
    .into_iter()
    .chain(["Pin header", "Balls"])
    .enumerate()
    {
        menu(&mut window, "Design", "Generate footprint…");
        choose(&mut window, "Package", name);
        write(&mut window, &format!("footprint-make-{at}.png"));
        press(&mut window, Key::Escape);
    }
    new_footprint(&mut window);
    write(&mut window, "footprint-empty.png");
    press(&mut window, Key::P);
    click(&mut window, t(-19, -27));
    enter(&mut window, "Width", "0.6");
    enter(&mut window, "Height", "1.55");
    enter(&mut window, "Corner radius", "0.15");
    button(&mut window, "Repeat…");
    write(&mut window, "footprint-repeat.png");
    for (field, text) in [("Columns", "4"), ("Rows", "2"), ("Row pitch", "5.4")] {
        retype(&mut window, field, text);
    }
    press(&mut window, Key::Enter);
    press(&mut window, Key::T);
    click(&mut window, t(-35, 0));
    press(&mut window, Key::H);
    click(&mut window, t(35, 0));
    press(&mut window, Key::B);
    click(&mut window, t(-25, -15));
    click(&mut window, t(25, 15));
    press(&mut window, Key::C);
    click(&mut window, t(-20, 10));
    click(&mut window, t(-18, 10));
    press(&mut window, Key::X);
    click(&mut window, t(0, -42));
    press(&mut window, Key::K);
    click(&mut window, t(-45, -37));
    click(&mut window, t(45, 37));
    press(&mut window, Key::Escape);
    click(&mut window, t(-35, 0));
    write(&mut window, "footprint.png");
}
