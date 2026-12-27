//! The window, driven without a screen: clicks, keys and what they change.

mod common;

use common::window::{
    Window, button, click_at, command, drag, g, is_dialog_open, press, project, retype,
    right_click_at, screen, shows, window,
};
use common::{KICAD_SHEET, TempDir};
use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{self, Key, Modifiers, Pos2, Role};
use egui_kittest::kittest::{NodeT, Queryable};
use nova_app::{Export, NovaApp};
use nova_core::{Contour, Id, Ink, InkShape, LabelKind, Point};
use nova_schematic::Tool;

const R: &str = "std/Passive/R";

fn place(window: &mut Window, at: Point) -> Id {
    let editor = window.state_mut().editor_mut().unwrap();
    let id = editor.place_symbol(R, at, 0, false).unwrap();
    window.run();
    id
}

fn symbols(window: &Window) -> usize {
    let editor = window.state().editor().unwrap();
    editor.project().schematic.symbols.len()
}

fn tool(window: &Window) -> Tool {
    window.state().editor().unwrap().tool().clone()
}

#[test]
fn without_a_project_it_offers_to_make_or_open_one() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    drop(nova_app::Document::create(&folder).unwrap());
    // A project opened before is offered again.
    let config = dir.path("config");
    let mut first = NovaApp::new(Some(config.clone()));
    first.open(&folder);
    drop(first);

    let mut window = window(NovaApp::new(Some(config)));
    window.get_by_label("New project…");
    window.get_by_label("Open project…");
    window.get_by_label("No project is open");
    window.get_by_label_contains("blink (").click();
    window.run();
    assert!(window.state().editor().is_some());
    window.get_by_label("Show board");
    button(&mut window, "Show schematic");
    window.get_by_label("Wire");
}

/// Which library symbol is in hand.
fn in_hand(window: &Window) -> Option<String> {
    match tool(window) {
        Tool::Place { lib, .. } => Some(lib),
        _ => None,
    }
}

#[test]
fn a_symbol_is_chosen_in_a_popup_and_placed_on_the_sheet() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    // The list is not in the way until it is asked for.
    assert!(window.query_by_label("C_Polarized").is_none());
    button(&mut window, "Symbol");
    assert!(is_dialog_open(&window));
    button(&mut window, "R");
    assert!(shows(&window, "std/Passive/R"));
    button(&mut window, "Place");
    assert!(!is_dialog_open(&window));
    assert_eq!(in_hand(&window).as_deref(), Some(R));

    let at = screen(&window, g(4, -2));
    click_at(&mut window, at);
    assert_eq!(symbols(&window), 1);
    let editor = window.state().editor().unwrap();
    let symbol = editor.project().schematic.symbols.values().next().unwrap();
    assert_eq!((symbol.reference.as_str(), symbol.at), ("R1", g(4, -2)));
}

#[test]
fn a_symbol_is_found_by_typing() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::P);
    window.event(egui::Event::Text("led".into()));
    window.run();
    assert!(window.query_by_label("Crystal").is_none());
    press(&mut window, Key::Enter);
    assert!(!is_dialog_open(&window));
    assert_eq!(in_hand(&window).as_deref(), Some("std/Diode/LED"));

    // The arrows go through what was found.
    press(&mut window, Key::P);
    window.event(egui::Event::Text("passive c".into()));
    window.run();
    press(&mut window, Key::ArrowDown);
    press(&mut window, Key::Enter);
    assert_eq!(in_hand(&window).as_deref(), Some("std/Passive/C_Polarized"));
}

#[test]
fn choosing_a_symbol_can_be_given_up_and_a_double_click_takes_one() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::P);
    button(&mut window, "R");
    press(&mut window, Key::Escape);
    assert!(!is_dialog_open(&window));
    assert_eq!(tool(&window), Tool::Select);

    press(&mut window, Key::P);
    let at = window.get_by_label("C").rect().center();
    click_at(&mut window, at);
    click_at(&mut window, at);
    assert!(!is_dialog_open(&window));
    assert_eq!(in_hand(&window).as_deref(), Some("std/Passive/C"));
}

#[test]
fn a_group_of_symbols_can_be_folded() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::P);
    assert!(window.query_by_label("R").is_some());
    let group = window.get_by_label("Passive").rect().center();
    click_at(&mut window, group);
    assert!(window.query_by_label("R").is_none());
    assert!(window.query_by_label("Zener").is_some());
}

#[test]
fn the_tools_are_in_a_column_left_of_the_sheet() {
    let dir = TempDir::new();
    let window = project(&dir);
    let sheet = window.get_by_label("Schematic").rect();
    let names = [
        "Select",
        "Symbol",
        "Wire",
        "Label",
        "Power",
        "Ground",
        "No connect",
        "Highlight",
    ];
    let rects = names.map(|name| window.get_by_label(name).rect());
    for (name, rect) in names.iter().zip(&rects) {
        assert!(rect.right() <= sheet.left(), "{name}: {rect:?}");
        assert!(rect.top() >= sheet.top(), "{name}: {rect:?}");
    }
    assert!(rects.windows(2).all(|two| two[0].bottom() <= two[1].top()));
    // What acts on the design stays above it.
    let undo = window.get_by_label("Undo").rect();
    assert!(undo.bottom() <= sheet.top());
}

#[test]
fn keys_choose_tools_undo_and_redo() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::W);
    assert_eq!(tool(&window), Tool::Wire { from: None });
    press(&mut window, Key::Escape);
    assert_eq!(tool(&window), Tool::Select);

    place(&mut window, g(0, 0));
    command(&mut window, Key::Z);
    assert_eq!(symbols(&window), 0);
    window.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    window.run();
    assert_eq!(symbols(&window), 1);

    command(&mut window, Key::A);
    press(&mut window, Key::R);
    let editor = window.state().editor().unwrap();
    let symbol = editor.project().schematic.symbols.values().next().unwrap();
    assert_eq!(symbol.turn, 90_000);
    press(&mut window, Key::Delete);
    assert_eq!(symbols(&window), 0);
}

#[test]
fn wires_are_drawn_by_clicking() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    button(&mut window, "Wire");
    let (from, to) = (screen(&window, g(0, 0)), screen(&window, g(8, 4)));
    click_at(&mut window, from);
    click_at(&mut window, to);
    let editor = window.state().editor().unwrap();
    assert_eq!(editor.project().schematic.wires.len(), 2);
}

/// What is drawn on the sheet, in the order of its IDs.
fn sketches(window: &Window) -> Vec<Ink> {
    let editor = window.state().editor().unwrap();
    let sketches = editor.project().schematic.sketches.values();
    sketches.map(|sketch| sketch.ink.clone()).collect()
}

#[test]
fn figures_are_drawn_on_the_sheet() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    for (key, name) in [
        (Key::I, "line"),
        (Key::A, "arc"),
        (Key::C, "circle"),
        (Key::B, "polygon"),
        (Key::G, "polygon"),
        (Key::T, "text"),
    ] {
        press(&mut window, key);
        let corners = [g(0, 0), g(4, 0), g(4, 4), g(0, 0)];
        for corner in corners {
            let at = screen(&window, corner);
            click_at(&mut window, at);
            if !sketches(&window).is_empty() {
                break;
            }
        }
        let known: Vec<&str> = sketches(&window)
            .iter()
            .map(|ink| ink.shape.name())
            .collect();
        assert_eq!(known, [name], "{key:?}");
        press(&mut window, Key::Escape);
        press(&mut window, Key::Escape);
        command(&mut window, Key::Z);
        assert!(sketches(&window).is_empty());
    }
    // One button for each, and a box can be dragged.
    button(&mut window, "Box");
    let (from, to) = (screen(&window, g(-6, -6)), screen(&window, g(-2, -4)));
    drag(&mut window, from, to);
    let around = Contour::rectangle(g(-6, -6), g(-2, -4));
    let shape = InkShape::Polygon {
        contour: around,
        filled: false,
    };
    assert_eq!(sketches(&window), [Ink { shape, width: 0 }]);
}

#[test]
fn a_text_on_the_sheet_is_typed_in_the_panel() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::T);
    let at = screen(&window, g(4, 4));
    click_at(&mut window, at);
    press(&mut window, Key::Escape);
    // It is selected, so that it can be typed at once.
    retype(&mut window, "Text", "Charger");
    window.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    window.run();
    window.event(egui::Event::Text("5 V".into()));
    window.run();
    press(&mut window, Key::Enter);
    retype(&mut window, "Size", "2");
    press(&mut window, Key::Enter);
    let inks = sketches(&window);
    let [
        Ink {
            shape: InkShape::Text(text),
            ..
        },
    ] = &inks[..]
    else {
        panic!("{inks:?}");
    };
    assert_eq!(
        (&*text.text, text.size, text.at),
        ("Charger\n5 V", 2_000_000, g(4, 4))
    );
    let editor = window.state().editor().unwrap();
    assert_eq!(editor.history().undo_names().next(), Some("Change text"));

    // A text that says nothing is not taken.
    retype(&mut window, "Text", " ");
    press(&mut window, Key::Enter);
    assert!(shows(&window, "The text is empty"));
    assert_eq!(sketches(&window), inks);
    // What is typed is there also if something else is selected next.
    retype(&mut window, "Rotation", "90");
    let away = screen(&window, g(-8, -8));
    click_at(&mut window, away);
    let inks = sketches(&window);
    assert!(matches!(&inks[0].shape, InkShape::Text(text) if text.turn == 90_000));
}

#[test]
fn a_new_text_is_typed_with_the_pen_still_in_hand() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    // What was selected before does not take part.
    let symbol = place(&mut window, g(-8, 0));
    window.state_mut().editor_mut().unwrap().select([symbol]);
    window.run();
    press(&mut window, Key::T);
    for (at, text) in [(g(4, 4), "Lamp"), (g(4, 8), "Fan")] {
        let at = screen(&window, at);
        click_at(&mut window, at);
        retype(&mut window, "Text", text);
        press(&mut window, Key::Enter);
    }
    let mut written: Vec<String> = (sketches(&window).into_iter())
        .filter_map(|ink| match ink.shape {
            InkShape::Text(text) => Some(text.text),
            _ => None,
        })
        .collect();
    written.sort();
    assert_eq!(written, ["Fan", "Lamp"]);
}

#[test]
fn a_line_on_the_sheet_can_be_as_wide_as_others() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::I);
    let (from, to) = (screen(&window, g(0, 0)), screen(&window, g(6, 0)));
    drag(&mut window, from, to);
    press(&mut window, Key::Escape);
    let middle = screen(&window, g(3, 0));
    click_at(&mut window, middle);
    retype(&mut window, "Line width", "0.5");
    press(&mut window, Key::Enter);
    assert_eq!(sketches(&window)[0].width, 500_000);
    retype(&mut window, "Line width", "0");
    press(&mut window, Key::Enter);
    assert_eq!(sketches(&window)[0].width, 0);
}

#[test]
fn dragging_moves_what_is_under_the_pointer_and_a_box_selects() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let id = place(&mut window, g(0, 0));
    let (from, to) = (screen(&window, g(0, 0)), screen(&window, g(6, 2)));
    drag(&mut window, from, to);
    let at = |window: &Window| {
        let editor = window.state().editor().unwrap();
        editor.project().schematic.symbols[&id].at
    };
    assert_eq!(at(&window), g(6, 2));

    press(&mut window, Key::Escape);
    let (from, to) = (screen(&window, g(-12, -12)), screen(&window, g(20, 16)));
    drag(&mut window, from, to);
    assert!(window.state().editor().unwrap().selection().contains(&id));
}

#[test]
fn the_whole_drawing_stays_in_sight_when_the_window_is_resized() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    place(&mut window, g(0, 0));
    place(&mut window, g(60, 0));
    let resize = |window: &mut Window, width| {
        window.set_size(egui::Vec2::new(width, 800.0));
        window.run();
    };
    let ends = |window: &Window| (screen(window, g(0, 0)).x, screen(window, g(60, 0)).x);
    press(&mut window, Key::Home);
    let (left, right) = ends(&window);
    resize(&mut window, 800.0);
    let (new_left, new_right) = ends(&window);
    assert!(new_right - new_left < right - left && new_right < 800.0);
    resize(&mut window, 1280.0);
    assert_eq!(ends(&window), (left, right));

    // What the user looks at is left as large as it is.
    press(&mut window, Key::Escape);
    command(&mut window, Key::Plus);
    let (left, right) = ends(&window);
    resize(&mut window, 800.0);
    let (new_left, new_right) = ends(&window);
    assert!(((new_right - new_left) - (right - left)).abs() < 0.01);
}

#[test]
fn what_is_copied_can_be_pasted() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let id = place(&mut window, g(0, 0));
    window.state_mut().editor_mut().unwrap().select([id]);
    window.event(egui::Event::Copy);
    window.run();
    let at = screen(&window, g(10, 0));
    window.hover_at(at);
    window.event(egui::Event::Paste("from the system".into()));
    window.run();
    assert_eq!(symbols(&window), 2);
}

#[test]
fn the_value_is_changed_in_the_properties_panel() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let id = place(&mut window, g(0, 0));
    window.state_mut().editor_mut().unwrap().select([id]);
    window.run();
    let value = || "Value".to_string();
    window
        .get_by_role_and_label(Role::TextInput, &value())
        .focus();
    window.run();
    command(&mut window, Key::A);
    window
        .get_by_role_and_label(Role::TextInput, &value())
        .type_text("330");
    window.run();
    press(&mut window, Key::Enter);
    let editor = window.state().editor().unwrap();
    assert_eq!(editor.project().schematic.symbols[&id].value, "330");
    let last = editor.history().undo_names().next().unwrap();
    assert_eq!(last, "Change value of R1");
}

/// A library of one symbol that says everything a symbol can.
const REGULATOR: &str = r#"(symbols "mine"
  (format 1)
  (symbol "LDO" :prefix "U" :about "A small regulator" :footprint "SOT-23"
    (tags "ldo" "3v3")
    (link :datasheet "https://example.com/ldo.pdf")
    (link :note "notes/ldo.md" :about "Layout advice")
    (order :maker "Acme" :code "LDO-33")
    (field "Voltage" "3.3V")
    (box :from -2.54mm -2.54mm :to 2.54mm 2.54mm)
    (pin 1 :power-in :name "IN" :at -5.08mm 0mm :len 2.54mm :toward right)
    (pin 2 :power-out :name "OUT" :at 5.08mm 0mm :len 2.54mm :toward left)
    (pin 3 :passive :name "EN" :at 0mm 5.08mm :len 2.54mm :toward up)))
"#;

/// A window with an `LDO` at the origin, its input on `VIN`.
fn regulator(dir: &TempDir) -> (Window, Id) {
    let folder = dir.path("blink");
    drop(nova_app::Document::create(&folder).unwrap());
    std::fs::write(folder.join("lib/mine.nva_sym"), REGULATOR).unwrap();
    let mut app = NovaApp::new(None);
    app.open(&folder);
    assert!(app.editor().is_some(), "{}", app.message());
    let mut window = window(app);
    let editor = window.state_mut().editor_mut().unwrap();
    let id = editor.place_symbol("mine/LDO", g(0, 0), 0, false).unwrap();
    let power = nova_core::LabelKind::Power;
    editor.add_label("VIN", power, g(-4, 0)).unwrap();
    editor.add_no_connect(g(0, 4)).unwrap();
    window.run();
    (window, id)
}

fn double_click(window: &mut Window, point: Point) {
    let at = screen(window, point);
    click_at(window, at);
    click_at(window, at);
}

#[test]
fn a_double_click_on_a_symbol_shows_everything_about_it() {
    let dir = TempDir::new();
    let (mut window, _) = regulator(&dir);
    assert!(!is_dialog_open(&window));
    double_click(&mut window, g(0, 0));

    let dialog = window.get_by_role(Role::Dialog);
    let shown: Vec<String> = dialog
        .children_recursive()
        .filter_map(|node| node.accesskit_node().label().or(node.value()))
        .collect();
    for text in [
        "U1",
        "mine/LDO",
        "0mm, 0mm",
        "A small regulator",
        "ldo, 3v3",
        "SOT-23",
        "Manufacturer",
        "Acme",
        "Part number",
        "LDO-33",
        "Voltage",
        "3.3V",
        "https://example.com/ldo.pdf",
        "Layout advice (notes/ldo.md)",
        "IN",
        "Power input",
        "VIN",
        "OUT",
        "Not connected",
        "EN",
        "Marked no-connect",
    ] {
        assert!(shown.iter().any(|found| found == text), "{text}: {shown:?}");
    }
}

#[test]
fn the_details_of_a_symbol_are_changed_with_ok_and_kept_with_cancel() {
    let dir = TempDir::new();
    let (mut window, id) = regulator(&dir);
    let retype = |window: &mut Window, label: &str, text: &str| {
        let field = |window: &Window| {
            let dialog = window.get_by_role(Role::Dialog);
            dialog.get_by_role_and_label(Role::TextInput, label).focus();
        };
        field(window);
        window.run();
        command(window, Key::A);
        window
            .get_by_role(Role::Dialog)
            .get_by_role_and_label(Role::TextInput, label)
            .type_text(text);
        window.run();
    };
    let read = |window: &Window| {
        let editor = window.state().editor().unwrap();
        let symbol = &editor.project().schematic.symbols[&id];
        (symbol.reference.clone(), symbol.value.clone())
    };

    double_click(&mut window, g(0, 0));
    retype(&mut window, "Value", "lost");
    button(&mut window, "Cancel");
    assert!(!is_dialog_open(&window));
    assert_eq!(read(&window), ("U1".into(), "LDO".into()));

    double_click(&mut window, g(0, 0));
    retype(&mut window, "Reference", "U9");
    retype(&mut window, "Value", "LDO-33");
    button(&mut window, "OK");
    assert!(!is_dialog_open(&window));
    assert_eq!(read(&window), ("U9".into(), "LDO-33".into()));
    // Both are taken back together.
    command(&mut window, Key::Z);
    assert_eq!(read(&window), ("U1".into(), "LDO".into()));
}

#[test]
fn a_reference_that_cannot_be_used_keeps_the_details_open() {
    let dir = TempDir::new();
    let (mut window, _) = regulator(&dir);
    double_click(&mut window, g(0, 0));
    window
        .get_by_role(Role::Dialog)
        .get_by_role_and_label(Role::TextInput, "Reference")
        .focus();
    window.run();
    command(&mut window, Key::A);
    press(&mut window, Key::Backspace);
    button(&mut window, "OK");
    assert!(is_dialog_open(&window));
    assert!(shows(&window, "the name must not be empty"));
}

#[test]
fn a_double_click_beside_symbols_or_with_another_tool_shows_nothing() {
    let dir = TempDir::new();
    let (mut window, _) = regulator(&dir);
    double_click(&mut window, g(12, 12));
    assert!(!is_dialog_open(&window));
    press(&mut window, Key::W);
    double_click(&mut window, g(0, 0));
    assert!(!is_dialog_open(&window));
}

#[test]
fn importing_opens_the_design_and_says_what_was_left_out() {
    let dir = TempDir::new();
    let file = dir.path("old.kicad_sch");
    std::fs::write(&file, KICAD_SHEET).unwrap();
    let mut window = window(NovaApp::new(None));
    assert!(shows(&window, "Import design…"));
    window.state_mut().import(&file, &dir.path("blink"));
    window.run();
    assert_eq!(symbols(&window), 1);
    assert!(is_dialog_open(&window));
    assert!(shows(&window, "left out 1 picture"));
    button(&mut window, "Close");
    assert!(!is_dialog_open(&window));

    // The menu has it too, and a file that cannot be read changes nothing.
    button(&mut window, "File");
    assert!(shows(&window, "Import…"));
    std::fs::write(&file, "(kicad_sch (wire))").unwrap();
    window.state_mut().import(&file, &dir.path("other"));
    window.run();
    assert!(shows(&window, "old.kicad_sch"));
    assert_eq!(symbols(&window), 1);
}

/// What the window for finding lists, from the top.
fn found(window: &Window) -> Vec<String> {
    let lines = window.get_all_by_role(Role::Button);
    let lines = lines.filter_map(|line| line.accesskit_node().label());
    let lines = lines.filter(|text| text.contains("  "));
    lines
        .map(|text| text.split("  ").next().unwrap().to_string())
        .collect()
}

fn look_for(window: &mut Window, text: &str) {
    command(window, Key::F);
    retype(window, "Look for", text);
    window.run();
}

#[test]
fn parts_and_nets_are_found_and_gone_to() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let ids = [0, 10, 200].map(|x| place(&mut window, g(x, 0)));
    let editor = window.state_mut().editor_mut().unwrap();
    editor.set_values([ids[0], ids[2]], "4k7").unwrap();
    editor.add_wire(g(0, 3), g(10, 3)).unwrap();
    editor
        .add_label("R2_IN", LabelKind::Signal, g(5, 3))
        .unwrap();
    window.run();

    look_for(&mut window, "r2");
    assert_eq!(found(&window), ["R2", "R2_IN"], "the best name comes first");
    look_for(&mut window, "4k7");
    assert_eq!(found(&window), ["R1", "R3"]);
    let selected = |window: &Window| -> Vec<Id> {
        let editor = window.state().editor().unwrap();
        editor.selection().iter().copied().collect()
    };
    press(&mut window, Key::Enter);
    assert_eq!(selected(&window), [ids[0]]);
    press(&mut window, Key::Enter);
    assert_eq!(selected(&window), [ids[2]]);
    let canvas = window.get_by_label("Schematic").rect();
    assert!(canvas.contains(screen(&window, g(200, 0))));
    press(&mut window, Key::Enter);
    assert_eq!(selected(&window), [ids[0]], "it goes around");

    look_for(&mut window, "r2_in");
    window.get_by_label_contains("R2_IN  ").click();
    window.run();
    assert_eq!(highlighted(&window), Some("R2_IN"));
    press(&mut window, Key::Escape);
    assert!(window.query_by_label("Look for").is_none());
    assert_eq!(highlighted(&window), Some("R2_IN"));
}

#[test]
fn the_right_button_opens_a_menu_of_what_is_there() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let ids = [g(0, 0), g(12, 0), g(24, 0)].map(|at| place(&mut window, at));
    let editor = window.state_mut().editor_mut().unwrap();
    editor.set_values(vec![ids[0], ids[2]], "10k").unwrap();
    editor.select([ids[1]]);
    window.run();
    let selected = |window: &Window| -> Vec<Id> {
        let editor = window.state().editor().unwrap();
        editor.selection().iter().copied().collect()
    };
    let at = screen(&window, g(0, 0));
    right_click_at(&mut window, at);
    // It is about what is under the pointer, and not what was selected.
    assert_eq!(selected(&window), [ids[0]]);
    window
        .get_by_role_and_label(Role::Button, "Select alike")
        .click();
    window.run();
    window.get_by_label("Same value").click();
    window.run();
    assert_eq!(selected(&window).len(), 2);
    assert!(!selected(&window).contains(&ids[1]));

    // One of several that are selected stays with the others.
    right_click_at(&mut window, at);
    assert_eq!(selected(&window).len(), 2);
    window.get_by_label_contains("Delete").click();
    window.run();
    assert_eq!(symbols(&window), 1);

    right_click_at(&mut window, at);
    assert!(selected(&window).is_empty());
    window.get_by_label_contains("Select all").click();
    window.run();
    assert_eq!(selected(&window), [ids[1]]);

    let at = screen(&window, g(12, 0));
    right_click_at(&mut window, at);
    window.get_by_label("Properties…").click();
    window.run();
    assert!(is_dialog_open(&window));
}

#[test]
fn pins_are_led_out_with_wires_and_labels() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::O);
    assert!(shows(&window, "Nothing that is selected has a free pin"));
    let first = place(&mut window, g(0, 0));
    place(&mut window, g(12, 0));
    let schematic = |window: &Window| {
        let editor = window.state().editor().unwrap();
        editor.project().schematic.clone()
    };
    command(&mut window, Key::A);
    press(&mut window, Key::O);
    assert!(shows(&window, "4 free pins are selected"));
    retype(&mut window, "Length of the wires", "-1");
    button(&mut window, "OK");
    assert!(is_dialog_open(&window));
    retype(&mut window, "Length of the wires", "2.54");
    press(&mut window, Key::Enter);
    assert!(!is_dialog_open(&window));
    let mut names: Vec<String> = (schematic(&window).labels.into_values())
        .map(|label| label.name)
        .collect();
    names.sort();
    assert_eq!(names, ["R1_1", "R1_2", "R2_1", "R2_2"]);
    assert_eq!(schematic(&window).wires.len(), 4);

    // The menu is there for what is under the pointer, and leaves out a pin
    // with something in its way.
    command(&mut window, Key::Z);
    let editor = window.state_mut().editor_mut().unwrap();
    editor.add_wire(g(0, 4), g(5, 4)).unwrap();
    editor.select([]);
    window.run();
    let at = screen(&window, g(0, 0));
    right_click_at(&mut window, at);
    window.get_by_label_contains("Lead pins out…").click();
    window.run();
    let editor = window.state().editor().unwrap();
    assert_eq!(editor.selection().iter().collect::<Vec<_>>(), [&first]);
    button(&mut window, "OK");
    let left = "Pins left out, as something is in the way of their wires: 1";
    assert!(shows(&window, left));
    assert_eq!(schematic(&window).labels.len(), 1);
}

#[test]
fn the_right_button_puts_a_tool_away_without_a_menu() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::W);
    let at = screen(&window, g(0, 0));
    right_click_at(&mut window, at);
    assert_eq!(tool(&window), Tool::Select);
    // The buttons beside the sheet are the only ones.
    assert_eq!(window.query_all_by_label_contains("Select all").count(), 0);
}

#[test]
fn what_was_copied_is_put_where_the_menu_was_opened() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let id = place(&mut window, g(0, 0));
    let at = screen(&window, g(0, 0));
    right_click_at(&mut window, at);
    window.get_by_label_contains("Copy").click();
    window.run();
    let at = screen(&window, g(9, 6));
    right_click_at(&mut window, at);
    window.get_by_label_contains("Paste").click();
    window.run();
    let symbols = &window.state().editor().unwrap().project().schematic.symbols;
    let copy = symbols.iter().find(|(other, _)| **other != id).unwrap().1;
    assert_eq!(copy.at, g(9, 6));
}

#[test]
fn a_distance_is_measured_by_two_clicks_or_a_drag() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let steps = window.state().editor().unwrap().history().len();
    press(&mut window, Key::M);
    let (from, to) = (screen(&window, g(0, 0)), screen(&window, g(4, -3)));
    click_at(&mut window, from);
    click_at(&mut window, to);
    // Four and three steps of the grid are five.
    assert!(shows(&window, "6.35 mm, x 5.08 mm, y 3.81 mm, 36.9\u{b0}"));
    drag(&mut window, from, screen_right(from, to));
    assert!(shows(&window, "5.08 mm, x 5.08 mm, y 0 mm, 0\u{b0}"));

    // Escape first takes away what was measured, and then the ruler.
    press(&mut window, Key::Escape);
    assert!(!shows(&window, "5.08 mm, x 5.08 mm, y 0 mm, 0\u{b0}"));
    click_at(&mut window, from);
    press(&mut window, Key::Escape);
    press(&mut window, Key::Escape);
    let resistor = place(&mut window, g(4, -3));
    window.run();
    click_at(&mut window, to);
    let editor = window.state().editor().unwrap();
    assert!(editor.selection().contains(&resistor));
    assert_eq!(
        editor.history().len(),
        steps + 1,
        "measuring changes nothing"
    );

    press(&mut window, Key::M);
    press(&mut window, Key::W);
    click_at(&mut window, from);
    let editor = window.state().editor().unwrap();
    assert!(matches!(editor.tool(), Tool::Wire { from: Some(_) }));
}

/// As far right as `to`, and as high as `from`.
fn screen_right(from: Pos2, to: Pos2) -> Pos2 {
    Pos2::new(to.x, from.y)
}

#[test]
fn symbols_are_lined_up_by_the_menu() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let ids = [g(0, 0), g(10, 2), g(30, 5)].map(|at| place(&mut window, at));
    window.state_mut().editor_mut().unwrap().select(ids);
    window.run();
    for name in ["Top edges", "Spread horizontally"] {
        window.get_by_label("Edit").click();
        window.run();
        window.get_by_role_and_label(Role::Button, "Align").click();
        window.run();
        window.get_by_label(name).click();
        window.run();
    }
    let symbols = &window.state().editor().unwrap().project().schematic.symbols;
    assert_eq!(ids.map(|id| symbols[&id].at), [g(0, 0), g(15, 0), g(30, 0)]);
}

#[test]
fn the_value_of_all_that_was_found_is_changed_at_once() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let ids = [0, 10, 20].map(|x| place(&mut window, g(x, 0)));
    let editor = window.state_mut().editor_mut().unwrap();
    editor.set_values([ids[0], ids[2]], "4k7").unwrap();
    look_for(&mut window, "4k7");
    button(&mut window, "Select all");
    retype(&mut window, "Value", "10k");
    press(&mut window, Key::Enter);
    let values = |window: &Window| {
        let symbols = &window.state().editor().unwrap().project().schematic.symbols;
        ids.map(|id| symbols[&id].value.clone())
    };
    assert_eq!(values(&window), ["10k", "R", "10k"]);

    // What was typed is for those that were selected then.
    retype(&mut window, "Value", "22k");
    let empty = screen(&window, g(-10, 10));
    click_at(&mut window, empty);
    assert_eq!(values(&window), ["22k", "R", "22k"]);
    let editor = window.state().editor().unwrap();
    assert!(editor.selection().is_empty());
}

#[test]
fn a_group_on_the_sheet_is_made_named_and_found() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let parts = [g(0, 0), g(10, 0), g(20, 0)].map(|at| place(&mut window, at));
    let editor = window.state_mut().editor_mut().unwrap();
    editor.select([parts[0], parts[1]]);
    window.run();
    let at = screen(&window, g(0, 0));
    right_click_at(&mut window, at);
    let entries = window.get_all_by_role(Role::Button);
    let mut entries = entries.filter(|entry| {
        let label = entry.accesskit_node().label();
        label.is_some_and(|label| label.starts_with("Group"))
    });
    entries.next().expect("it is in the menu").click();
    drop(entries);
    window.run();
    retype(&mut window, "Group", "Divider");
    press(&mut window, Key::Enter);
    let selected = |window: &Window| {
        let editor = window.state().editor().unwrap();
        editor.selection().clone()
    };
    let at = screen(&window, g(20, 0));
    click_at(&mut window, at);
    assert_eq!(selected(&window), [parts[2]].into());
    look_for(&mut window, "divid");
    assert_eq!(found(&window), ["Divider"]);
    press(&mut window, Key::Enter);
    assert_eq!(selected(&window), [parts[0], parts[1]].into());
    press(&mut window, Key::Escape);

    // Labels and symbols can be passed over.
    window.get_by_label("What can be picked").click();
    window.run();
    window
        .get_by_role_and_label(Role::CheckBox, "Symbols")
        .click();
    window.run();
    let at = screen(&window, g(20, 0));
    click_at(&mut window, at);
    assert!(selected(&window).is_empty());
}

#[test]
fn closing_with_unsaved_changes_asks_first() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    place(&mut window, g(0, 0));
    let close = |window: &mut Window| {
        let viewports = &mut window.input_mut().viewports;
        let info = viewports.entry(egui::ViewportId::ROOT).or_default();
        info.events.push(egui::ViewportEvent::Close);
        window.run();
    };
    close(&mut window);
    assert!(shows(&window, "Save the changes to blink?"));
    button(&mut window, "Cancel");
    assert!(!shows(&window, "Save the changes to blink?"));
    assert!(window.state().editor().unwrap().is_changed());

    close(&mut window);
    button(&mut window, "Save");
    let saved = std::fs::read_to_string(dir.path("blink/blink.nva_sch")).unwrap();
    assert!(saved.contains(":ref \"R1\""), "{saved}");
}

#[test]
fn unsaved_changes_are_kept_and_offered_when_the_project_is_opened_again() {
    let dir = TempDir::new();
    let copy = dir.path("blink/blink.nva_sch.autosave");
    let mut window = project(&dir);
    window.state_mut().set_autosave(Some(Duration::ZERO));
    window.run();
    assert!(!copy.exists());
    place(&mut window, g(0, 0));
    window.run();
    assert!(copy.exists());
    drop(window);

    let open = || {
        let mut app = NovaApp::new(None);
        app.open(&dir.path("blink"));
        common::window::window(app)
    };
    let mut window = open();
    assert!(shows(&window, "blink was not closed properly"));
    assert!(shows(&window, "less than a minute ago"));
    assert_eq!(symbols(&window), 0);
    button(&mut window, "Recover");
    assert_eq!(symbols(&window), 1);
    assert!(!is_dialog_open(&window));
    drop(window);

    let mut window = open();
    button(&mut window, "Discard");
    assert_eq!(symbols(&window), 0);
    assert!(!copy.exists());
    assert!(!is_dialog_open(&open_again(window, &dir)));
}

/// The project once more, after the window was let go.
fn open_again(window: Window, dir: &TempDir) -> Window {
    drop(window);
    let mut app = NovaApp::new(None);
    app.open(&dir.path("blink"));
    common::window::window(app)
}

#[test]
fn changes_that_are_given_up_leave_no_copy() {
    let dir = TempDir::new();
    let copy = dir.path("blink/blink.nva_sch.autosave");
    for (menu, name) in [("File", "Close project"), ("File", "Quit")] {
        if !dir.path("blink").exists() {
            drop(project(&dir));
        }
        let mut app = NovaApp::new(None);
        app.open(&dir.path("blink"));
        let mut window = common::window::window(app);
        window.state_mut().set_autosave(Some(Duration::ZERO));
        place(&mut window, g(0, 0));
        window.run();
        assert!(copy.exists());
        button(&mut window, menu);
        window.get_by_label_contains(name).click();
        window.run();
        button(&mut window, "Discard");
        assert!(!copy.exists(), "{name}");
    }
}

#[test]
fn the_quit_key_asks_about_unsaved_changes_too() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    place(&mut window, g(0, 0));
    command(&mut window, Key::Q);
    assert!(shows(&window, "Save the changes to blink?"));
    assert_eq!(tool(&window), Tool::Select, "Q alone is a tool");
}

#[test]
fn the_rules_check_lists_problems_and_selects_what_they_are_about() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let id = place(&mut window, g(0, 0));
    button(&mut window, "Check");
    assert!(shows(&window, "R1: pin 1 is not connected"));
    window.get_by_label("R1: pin 1 is not connected").click();
    window.run();
    assert!(window.state().editor().unwrap().selection().contains(&id));
}

#[test]
fn a_problem_of_the_sheet_can_be_fine() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    place(&mut window, g(0, 0));
    button(&mut window, "Check");
    button(&mut window, "R1: pin 1 is not connected");
    let reason = window.get_by_role_and_label(Role::TextInput, "Reason");
    reason.focus();
    window.run();
    window.event(egui::Event::Text("For a probe".into()));
    window.run();
    press(&mut window, Key::Enter);
    let schematic = |window: &Window| {
        let editor = window.state().editor().unwrap();
        editor.project().schematic.clone()
    };
    let exceptions = schematic(&window).exceptions;
    let exception = exceptions.values().next().unwrap();
    assert_eq!(exception.says, "{1}: pin 1 is not connected");
    assert_eq!(exception.note, "For a probe");
    assert_eq!(exceptions.len(), 1);
    assert!(shows(&window, "Problems (1)") && shows(&window, "Accepted (1)"));

    // It is saved with the design, and still there when that is opened.
    command(&mut window, Key::S);
    let text = std::fs::read_to_string(dir.path("blink/blink.nva_sch")).unwrap();
    assert!(text.contains(":note \"For a probe\""), "{text}");
}

#[test]
fn the_history_names_every_step_and_goes_back_to_it() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    place(&mut window, g(0, 0));
    place(&mut window, g(10, 0));
    button(&mut window, "Place R1");
    assert_eq!(symbols(&window), 1);
    button(&mut window, "Place R2");
    assert_eq!(symbols(&window), 2);
}

/// Two resistors with their lower pins joined.
fn divider(window: &mut Window) {
    place(window, g(0, 0));
    place(window, g(10, 0));
    let editor = window.state_mut().editor_mut().unwrap();
    for (from, to) in [
        (g(0, 3), g(0, 6)),
        (g(0, 6), g(10, 6)),
        (g(10, 6), g(10, 3)),
    ] {
        editor.add_wire(from, to).unwrap();
    }
    window.run();
}

fn highlighted(window: &Window) -> Option<&str> {
    let shown = window.state().editor().unwrap().highlight()?;
    Some(&shown.net().name)
}

#[test]
fn a_key_highlights_the_net_under_the_pointer() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    divider(&mut window);
    let wire = screen(&window, g(5, 6));
    window.hover_at(wire);
    window.run();
    press(&mut window, Key::Backtick);
    assert_eq!(highlighted(&window), Some("N_R1_2"));
    // Its pins are listed on the right, and lead to their symbols.
    assert!(shows(&window, "Net N_R1_2"));
    button(&mut window, "R2.2");
    let editor = window.state().editor().unwrap();
    let selected = editor.selection().iter().next().unwrap();
    let symbol = &editor.project().schematic.symbols[selected];
    assert_eq!(symbol.reference, "R2");
    assert!(highlighted(&window).is_some());

    press(&mut window, Key::Escape);
    assert_eq!(highlighted(&window), None);
    assert!(!shows(&window, "Net N_R1_2"));
}

#[test]
fn a_tool_highlights_one_net_after_the_other() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    divider(&mut window);
    button(&mut window, "Highlight");
    assert_eq!(tool(&window), Tool::Highlight);
    let (wire, pin) = (screen(&window, g(5, 6)), screen(&window, g(10, -3)));
    click_at(&mut window, wire);
    assert_eq!(highlighted(&window), Some("N_R1_2"));
    click_at(&mut window, pin);
    assert_eq!(highlighted(&window), Some("N_R2_1"));
    // Beside everything there is no net.
    let empty = screen(&window, g(5, -8));
    click_at(&mut window, empty);
    assert_eq!(highlighted(&window), None);
}

/// The widgets with this text that are in the popup below the arrows, and not
/// in the panel on the right.
fn in_popup(window: &Window, label: &str) -> Option<egui::Rect> {
    let mut rects = window.query_all_by_label(label).map(|node| node.rect());
    rects.find(|rect| rect.right() < 600.0)
}

#[test]
fn an_arrow_beside_undo_and_redo_opens_the_history() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    place(&mut window, g(0, 0));
    place(&mut window, g(10, 0));
    place(&mut window, g(20, 0));
    command(&mut window, Key::Z);
    assert_eq!(symbols(&window), 2);

    for (name, arrow, step, count) in [
        ("Undo", "Undo history", "Place R1", 1),
        ("Redo", "Redo history", "Place R3", 3),
    ] {
        assert_eq!(in_popup(&window, "Opened"), None);
        let (button_rect, arrow_rect) = (
            window.get_by_label(name).rect(),
            window.get_by_label(arrow).rect(),
        );
        let gap = arrow_rect.left() - button_rect.right();
        assert!((0.0..4.0).contains(&gap), "{gap}");

        button(&mut window, arrow);
        // All of it, what was undone too.
        for step in ["Opened", "Place R1", "Place R2", "Place R3"] {
            assert!(in_popup(&window, step).is_some(), "{step}");
        }
        let at = in_popup(&window, step).unwrap().center();
        click_at(&mut window, at);
        assert_eq!(symbols(&window), count);
    }
    assert_eq!(in_popup(&window, "Opened"), None);
}

#[test]
fn escape_closes_the_history_and_nothing_else() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let id = place(&mut window, g(10, 0));
    window.state_mut().editor_mut().unwrap().select([id]);
    button(&mut window, "Undo history");
    assert!(in_popup(&window, "Opened").is_some());
    press(&mut window, Key::Escape);
    assert_eq!(in_popup(&window, "Opened"), None);
    assert!(window.state().editor().unwrap().selection().contains(&id));
}

#[test]
fn a_long_history_opens_where_the_design_is() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    for number in 0..60 {
        let editor = window.state_mut().editor_mut().unwrap();
        editor.place_symbol(R, g(number * 10, 0), 0, false).unwrap();
    }
    window.run();
    button(&mut window, "Undo history");
    let last = in_popup(&window, "Place R60").unwrap();
    assert!(last.bottom() < 500.0, "{last}");
}

#[test]
fn writes_drawings_and_the_netlist() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    place(&mut window, g(0, 0));
    let app = window.state_mut();
    for (kind, name, start) in [
        (Export::Svg, "out.svg", "<svg"),
        (Export::Pdf, "out.pdf", "%PDF"),
        (Export::Netlist, "out.net", "(netlist"),
    ] {
        app.export(kind, &dir.path(name));
        let written = std::fs::read_to_string(dir.path(name)).unwrap();
        assert!(written.contains(start), "{name}: {}", app.message());
    }
    // A design file is never the target of an export.
    let sheet = dir.path("blink/blink.nva_sch");
    let before = std::fs::read_to_string(&sheet).unwrap();
    app.export(Export::Svg, &sheet);
    assert_eq!(std::fs::read_to_string(&sheet).unwrap(), before);
}

#[test]
fn the_window_title_says_what_is_open_and_whether_it_is_saved() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    assert_eq!(window.state().title(), "blink - Schematic - Nova");
    place(&mut window, g(0, 0));
    assert_eq!(window.state().title(), "blink* - Schematic - Nova");
    command(&mut window, Key::S);
    assert_eq!(window.state().title(), "blink - Schematic - Nova");
    command(&mut window, Key::B);
    assert_eq!(window.state().title(), "blink - Board - Nova");
}

/// Writes pictures of the window and its popups to look at, if
/// `NOVA_PICTURES` names a folder for them.
#[test]
fn pictures_of_the_window() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) else {
        return;
    };
    let write = |window: &mut Window, name: &str| {
        window.render().unwrap().save(folder.join(name)).unwrap();
    };
    let dir = TempDir::new();
    let mut window = project(&dir);
    for (lib, at) in [
        ("std/Power/Battery", g(-12, 4)),
        ("std/Passive/R", g(8, -4)),
        ("std/Diode/LED", g(8, 8)),
        ("std/Amplifier/OpAmp", g(24, 2)),
    ] {
        let editor = window.state_mut().editor_mut().unwrap();
        editor.place_symbol(lib, at, 0, false).unwrap();
    }
    let editor = window.state_mut().editor_mut().unwrap();
    // Each corner is given, so that no wire crosses a symbol.
    for (from, to) in [
        (g(-12, 1), g(-12, -7)),
        (g(-12, -7), g(8, -7)),
        (g(8, -1), g(8, 5)),
        (g(-12, 7), g(-12, 11)),
        (g(-12, 11), g(8, 11)),
    ] {
        editor.add_wire(from, to).unwrap();
    }
    editor
        .add_label("VCC", nova_core::LabelKind::Power, g(-2, -7))
        .unwrap();
    editor
        .add_label("GND", nova_core::LabelKind::Ground, g(-2, 11))
        .unwrap();
    let first = *editor.project().schematic.symbols.keys().next().unwrap();
    editor.select([first]);
    window.run();
    look_for(&mut window, "r");
    button(&mut window, "Select all");
    write(&mut window, "find.png");
    press(&mut window, Key::Escape);
    let editor = window.state_mut().editor_mut().unwrap();
    editor.select([first]);
    window.run();
    button(&mut window, "Check");
    press(&mut window, Key::Home);
    write(&mut window, "window.png");
    let editor = window.state_mut().editor_mut().unwrap();
    let chip = (editor.place_symbol("std/Logic/ShiftRegister", g(48, 2), 0, false)).unwrap();
    editor.select([chip]);
    window.run();
    press(&mut window, Key::O);
    write(&mut window, "leads.png");
    press(&mut window, Key::Enter);
    press(&mut window, Key::Home);
    write(&mut window, "leads-done.png");
    command(&mut window, Key::Z);
    command(&mut window, Key::Z);
    command(&mut window, Key::Z);
    command(&mut window, Key::Z);
    button(&mut window, "Undo history");
    write(&mut window, "history.png");
    press(&mut window, Key::Escape);
    let wire = screen(&window, g(8, 4));
    window.hover_at(wire);
    window.run();
    press(&mut window, Key::Backtick);
    write(&mut window, "highlight.png");
    double_click(&mut window, g(8, -4));
    write(&mut window, "details.png");
    button(&mut window, "Cancel");
    press(&mut window, Key::Home);
    press(&mut window, Key::B);
    for corner in [g(4, -10), g(14, 14)] {
        let at = screen(&window, corner);
        click_at(&mut window, at);
    }
    press(&mut window, Key::T);
    let at = screen(&window, g(5, -8));
    click_at(&mut window, at);
    retype(&mut window, "Text", "Lamp");
    window.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    window.run();
    window.event(egui::Event::Text("2 V, 20 mA".into()));
    window.run();
    write(&mut window, "drawn.png");
    // Letters go into the field until it is left.
    press(&mut window, Key::Escape);
    press(&mut window, Key::P);
    press(&mut window, Key::ArrowDown);
    write(&mut window, "choose.png");
}
