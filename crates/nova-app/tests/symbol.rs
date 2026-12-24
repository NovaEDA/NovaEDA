//! Making and changing symbols in the window.

mod common;

use common::TempDir;
use common::window::{
    Window, button, click_at, command, drag, g, is_dialog_open, press, project, retype, screen,
    shows, window,
};
use std::path::PathBuf;

use eframe::egui::{self, Key, Modifiers, Role};
use egui_kittest::kittest::Queryable;
use nova_app::NovaApp;
use nova_core::{Direction, PenKind, Pin, PinKind, Point, Shape, SymbolInfo};
use nova_parser::parser::sym_parser::parse_sym;
use nova_schematic::{FINE_GRID, SymbolEditor, SymbolTool, Tool};

fn drawing(window: &Window) -> &SymbolEditor {
    window.state().symbol_editor().expect("a symbol is open")
}

/// What the project says of a library symbol.
fn library_symbol(window: &Window, lib: &str) -> Option<SymbolInfo> {
    let editor = window.state().editor().unwrap();
    editor.project().libraries.symbol(lib)
}

fn pins(info: &[Shape]) -> Vec<&Pin> {
    (info.iter())
        .filter_map(|shape| match shape {
            Shape::Pin(pin) => Some(pin),
            _ => None,
        })
        .collect()
}

/// Opens an entry of a menu.
fn menu(window: &mut Window, title: &str, entry: &str) {
    button(window, title);
    button(window, entry);
}

/// Opens an empty symbol `mine/Sensor/LDR`.
fn new_symbol(window: &mut Window) {
    menu(window, "Design", "New symbol…");
    retype(window, "Library", "mine");
    retype(window, "Group", "Sensor");
    retype(window, "Name", "LDR");
    button(window, "Create");
}

/// Opens the resistor of the default library.
fn resistor(window: &mut Window) {
    let editor = window.state_mut().editor_mut().unwrap();
    let id = (editor.place_symbol("std/Passive/R", g(0, 0), 0, false)).unwrap();
    editor.mark_saved();
    editor.select([id]);
    window.run();
    menu(window, "Design", "Edit symbol…");
}

/// Whether the pen for this is in hand, with nothing begun.
fn has_pen(window: &Window, kind: PenKind) -> bool {
    let editor = drawing(window);
    *editor.tool() == editor.pen_tool(kind)
}

fn click(window: &mut Window, point: Point) {
    let at = screen(window, point);
    click_at(window, at);
}

#[test]
fn a_symbol_is_drawn_saved_and_placed() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_symbol(&mut window);
    assert!(!is_dialog_open(&window));
    // It takes the place of the sheet.
    assert!(window.query_by_label("Schematic").is_none());
    window.get_by_label("Symbol drawing");

    press(&mut window, Key::B);
    click(&mut window, g(-2, -2));
    click(&mut window, g(2, 2));
    press(&mut window, Key::P);
    click(&mut window, g(-4, 0));
    press(&mut window, Key::F);
    click(&mut window, g(4, 0));
    assert_eq!(drawing(&window).shapes().len(), 3);
    assert!(drawing(&window).steps().is_changed());
    command(&mut window, Key::S);
    assert!(
        !drawing(&window).steps().is_changed(),
        "{}",
        window.state().message()
    );

    let saved = parse_sym(dir.path("blink/lib/mine.nva_sym")).unwrap();
    let shapes = &saved.get("Sensor/LDR").unwrap().shapes;
    let ends: Vec<_> = (pins(shapes).iter())
        .map(|pin| (pin.number.as_str(), pin.at, pin.toward))
        .collect();
    let expected = [
        ("1", g(-4, 0), Direction::Right),
        ("2", g(4, 0), Direction::Left),
    ];
    assert_eq!(ends, expected);

    // Back on the sheet it is the symbol to place next.
    button(&mut window, "Close");
    window.get_by_label("Schematic");
    press(&mut window, Key::P);
    press(&mut window, Key::Enter);
    let tool = window.state().editor().unwrap().tool();
    assert!(matches!(tool, Tool::Place { lib, .. } if lib == "mine/Sensor/LDR"));
    click(&mut window, g(0, 0));
    let editor = window.state().editor().unwrap();
    assert!(editor.is_connection(g(4, 0)));
}

#[test]
fn the_drawing_tools_are_in_the_column_and_have_keys() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_symbol(&mut window);
    let sheet = window.get_by_label("Symbol drawing").rect();
    let tools = [
        "Select", "Pin", "Line", "Arc", "Circle", "Box", "Polygon", "Text",
    ];
    for name in tools {
        let tool = window.get_by_label(name).rect();
        assert!(tool.right() <= sheet.left(), "{name}");
    }
    // Those of the sheet are away with it.
    assert!(window.query_by_label("Wire").is_none());
    button(&mut window, "Line");
    assert!(has_pen(&window, PenKind::Line));
    press(&mut window, Key::Escape);
    assert_eq!(*drawing(&window).tool(), SymbolTool::Select);
    for (key, kind) in [
        (Key::L, PenKind::Line),
        (Key::A, PenKind::Arc),
        (Key::C, PenKind::Circle),
        (Key::B, PenKind::Box),
        (Key::G, PenKind::Polygon),
        (Key::X, PenKind::Text),
    ] {
        press(&mut window, key);
        assert!(has_pen(&window, kind), "{key:?}");
    }
    // W is the wire on the sheet and nothing here.
    press(&mut window, Key::W);
    let sheet_tool = window.state().editor().unwrap().tool();
    assert_eq!(*sheet_tool, Tool::Select);
}

#[test]
fn boxes_and_lines_can_be_dragged() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_symbol(&mut window);
    press(&mut window, Key::B);
    let (from, to) = (screen(&window, g(-2, -2)), screen(&window, g(2, 2)));
    drag(&mut window, from, to);
    let expected = Shape::Box {
        from: g(-2, -2),
        to: g(2, 2),
    };
    assert_eq!(drawing(&window).shapes(), [expected]);

    press(&mut window, Key::L);
    let (from, to) = (screen(&window, g(-4, 4)), screen(&window, g(4, 4)));
    drag(&mut window, from, to);
    assert_eq!(drawing(&window).shapes().len(), 2);
    // A dragged line ends where it is let go.
    assert!(has_pen(&window, PenKind::Line));
    // Given up on the way, nothing is drawn.
    let (from, on) = (screen(&window, g(-4, 6)), screen(&window, g(4, 6)));
    window.hover_at(from);
    window.drag_at(from);
    window.step();
    window.hover_at(on);
    window.step();
    press(&mut window, Key::Escape);
    window.drop_at(on);
    window.run();
    assert_eq!(drawing(&window).shapes().len(), 2);
    assert!(has_pen(&window, PenKind::Line));
}

#[test]
fn a_value_that_cannot_be_is_said_before_the_window_closes() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_symbol(&mut window);
    press(&mut window, Key::P);
    click(&mut window, g(0, 0));
    button(&mut window, "Save");
    retype(&mut window, "Length", "long");
    let viewports = &mut window.input_mut().viewports;
    let info = viewports.entry(egui::ViewportId::ROOT).or_default();
    info.events.push(egui::ViewportEvent::Close);
    window.run();
    // There is nothing to save, only something to look at again.
    assert!(!is_dialog_open(&window));
    assert!(shows(&window, "long: not a length"));
    assert!(window.state().symbol_editor().is_some());
}

#[test]
fn shapes_are_dragged_and_a_box_selects_them() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    resistor(&mut window);
    let count = drawing(&window).shapes().len();
    let end = pins(drawing(&window).shapes())[0].at;
    let to = Point {
        x: end.x + g(2, 0).x,
        ..end
    };
    let (from_screen, to_screen) = (screen(&window, end), screen(&window, to));
    drag(&mut window, from_screen, to_screen);
    assert_eq!(pins(drawing(&window).shapes())[0].at, to);
    press(&mut window, Key::Escape);

    let (from, to) = (screen(&window, g(-10, -10)), screen(&window, g(10, 10)));
    drag(&mut window, from, to);
    assert_eq!(drawing(&window).selection().len(), count);
    press(&mut window, Key::Delete);
    assert!(drawing(&window).shapes().is_empty());
}

#[test]
fn a_changed_symbol_shows_on_the_sheet_once_it_is_saved() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    resistor(&mut window);
    assert!(shows(&window, "std/Passive/R"));
    let pin = pins(drawing(&window).shapes())[0].clone();
    let there = |window: &Window, at| window.state().editor().unwrap().is_connection(at);
    let farther = Point {
        y: 2 * pin.at.y,
        ..pin.at
    };
    click(&mut window, pin.at);
    let y = nova_core::units::format_mm(farther.y);
    retype(&mut window, "Y", &y);
    press(&mut window, Key::Enter);
    assert_eq!(pins(drawing(&window).shapes())[0].at, farther);
    assert!(there(&window, pin.at) && !there(&window, farther));
    button(&mut window, "Save");
    assert!(!there(&window, pin.at) && there(&window, farther));
    // The sheet itself was not changed.
    assert!(!window.state().editor().unwrap().is_changed());
}

#[test]
fn the_values_of_a_pin_are_typed() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_symbol(&mut window);
    press(&mut window, Key::P);
    click(&mut window, g(-4, 0));
    click(&mut window, g(-4, 2));
    // The one just placed is there to be named.
    for (field, text) in [
        ("Number", "A7"),
        ("Name", "SDA"),
        ("Length", "5.08"),
        ("X", "-200mil"),
    ] {
        retype(&mut window, field, text);
        press(&mut window, Key::Enter);
    }
    for (field, choice) in [("Type", "Open drain"), ("Direction", "Up")] {
        (window.get_by_role_and_label(Role::ComboBox, field)).click();
        window.run();
        button(&mut window, choice);
    }
    let pin = pins(drawing(&window).shapes())[1].clone();
    let expected = Pin {
        number: "A7".into(),
        kind: PinKind::OpenDrain,
        name: Some("SDA".into()),
        at: Point {
            x: -5_080_000,
            ..g(0, 2)
        },
        length: 5_080_000,
        toward: Direction::Up,
    };
    assert_eq!(pin, expected);

    // What cannot be is refused, and what was there stays.
    for (field, text, reason) in [
        ("Number", "1", "there is a pin 1 already"),
        ("Number", "a b", "cannot be the number of a pin"),
        ("Length", "long", "not a length"),
        ("Length", "-1mm", "must not be negative"),
    ] {
        retype(&mut window, field, text);
        press(&mut window, Key::Enter);
        assert!(shows(&window, reason), "{}", window.state().message());
        assert_eq!(pins(drawing(&window).shapes())[1], &expected);
    }

    // The list of pins leads to them.
    button(&mut window, "1  Passive");
    assert!(drawing(&window).selection().contains(&0));
}

#[test]
fn the_properties_of_a_symbol_are_typed() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_symbol(&mut window);
    for (field, text) in [
        ("Prefix", "R"),
        ("Description", "Light \"sensor\""),
        ("Footprint", "R_0603"),
        ("Keywords", "light, sensor ,"),
        ("Data sheet", "https://example.com/ldr.pdf"),
        ("Maker", "Acme"),
        ("Order code", "LDR-5"),
    ] {
        retype(&mut window, field, text);
    }
    // What is still being typed is saved too.
    command(&mut window, Key::S);
    let symbol = library_symbol(&window, "mine/Sensor/LDR").unwrap();
    assert_eq!(symbol.prefix.as_deref(), Some("R"));
    assert_eq!(symbol.about.as_deref(), Some("Light \"sensor\""));
    assert_eq!(symbol.footprint.as_deref(), Some("R_0603"));
    assert_eq!(symbol.tags, ["light", "sensor"]);
    assert_eq!(symbol.links[0].target, "https://example.com/ldr.pdf");
    let order = symbol.order.unwrap();
    assert_eq!((&*order.maker, &*order.code), ("Acme", "LDR-5"));

    // A file can only be named by where it is from the library.
    retype(&mut window, "Data sheet", "/tmp/ldr.pdf");
    press(&mut window, Key::Enter);
    assert!(shows(&window, "absolute paths are not allowed"));
    let links = &drawing(&window).symbol().links;
    assert_eq!(links[0].target, "https://example.com/ldr.pdf");
    // Emptied, it is no longer there.
    retype(&mut window, "Data sheet", "");
    retype(&mut window, "Prefix", "");
    press(&mut window, Key::Enter);
    let symbol = drawing(&window).symbol();
    assert!(symbol.links.is_empty() && symbol.prefix.is_none());
}

#[test]
fn steps_of_a_symbol_are_its_own() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    resistor(&mut window);
    command(&mut window, Key::A);
    press(&mut window, Key::R);
    press(&mut window, Key::R);
    let turned = drawing(&window).shapes().to_vec();
    command(&mut window, Key::Z);
    command(&mut window, Key::Z);
    // There is nothing more to take back, on the sheet neither.
    command(&mut window, Key::Z);
    assert_eq!(drawing(&window).steps().position(), 0);
    let editor = window.state().editor().unwrap();
    assert_eq!(editor.history().position(), 1);
    window.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    window.run();
    assert_eq!(drawing(&window).steps().position(), 1);

    // The arrow beside the buttons shows them by name.
    button(&mut window, "Redo history");
    let mut steps = window.query_all_by_label_contains("Rotate ");
    let last = steps.next_back().unwrap().rect().center();
    drop(steps);
    click_at(&mut window, last);
    assert_eq!(drawing(&window).steps().position(), 2);
    assert_eq!(drawing(&window).shapes(), turned);
}

#[test]
fn unsaved_changes_of_a_symbol_are_asked_about() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_symbol(&mut window);
    let question = "Save the changes to mine/Sensor/LDR?";
    press(&mut window, Key::P);
    click(&mut window, g(0, 0));
    button(&mut window, "Close");
    assert!(shows(&window, question));
    button(&mut window, "Cancel");
    assert!(window.state().symbol_editor().is_some());

    // Quitting asks about the symbol first and then about the sheet.
    let editor = window.state_mut().editor_mut().unwrap();
    (editor.place_symbol("std/Passive/R", g(0, 0), 0, false)).unwrap();
    command(&mut window, Key::Q);
    assert!(shows(&window, question));
    button(&mut window, "Discard");
    assert!(shows(&window, "Save the changes to blink?"));
    button(&mut window, "Cancel");
    assert!(window.state().symbol_editor().is_none());
    assert!(library_symbol(&window, "mine/Sensor/LDR").is_none());

    new_symbol(&mut window);
    press(&mut window, Key::P);
    click(&mut window, g(0, 0));
    button(&mut window, "Close");
    let dialog = window.get_by_role(Role::Dialog);
    dialog.get_by_label("Save").click();
    window.run();
    assert!(window.state().symbol_editor().is_none());
    assert!(library_symbol(&window, "mine/Sensor/LDR").is_some());
}

#[test]
fn a_symbol_never_takes_the_place_of_another_unasked() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    menu(&mut window, "Design", "New symbol…");
    retype(&mut window, "Library", "std");
    retype(&mut window, "Group", "Passive");
    for (name, reason) in [
        ("R", "there is a symbol std/Passive/R already"),
        ("", "cannot be a name"),
        ("a/b", "cannot be a name"),
    ] {
        retype(&mut window, "Name", name);
        button(&mut window, "Create");
        assert!(is_dialog_open(&window) && shows(&window, reason), "{name}");
    }
    retype(&mut window, "Library", "../out");
    retype(&mut window, "Name", "R");
    button(&mut window, "Create");
    assert!(shows(&window, "not a usable library name"));
    press(&mut window, Key::Escape);
    assert!(!is_dialog_open(&window));
    assert!(window.state().symbol_editor().is_none());
}

#[test]
fn a_symbol_can_be_saved_under_another_name() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    resistor(&mut window);
    button(&mut window, "Save as…");
    let dialog = window.get_by_role(Role::Dialog);
    // It starts with where the symbol is.
    let name = dialog.get_by_role_and_label(Role::TextInput, "Name");
    assert_eq!(name.value().as_deref(), Some("R"));
    retype(&mut window, "Library", "mine");
    retype(&mut window, "Group", "");
    retype(&mut window, "Name", "Resistor");
    let dialog = window.get_by_role(Role::Dialog);
    dialog.get_by_label("Save").click();
    window.run();
    assert!(!is_dialog_open(&window), "{}", window.state().message());
    assert!(!drawing(&window).steps().is_changed());
    let (old, new) = (
        library_symbol(&window, "std/Passive/R").unwrap(),
        library_symbol(&window, "mine/Resistor").unwrap(),
    );
    assert_eq!((&old.shapes, &old.prefix), (&new.shapes, &new.prefix));
    assert!(shows(&window, "mine/Resistor"));
}

/// A module, whose symbols come with their footprints.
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

#[test]
fn a_symbol_of_a_module_is_not_changed() {
    let dir = TempDir::new();
    let folder = dir.path("blink");
    drop(nova_app::Document::create(&folder).unwrap());
    std::fs::write(folder.join("lib/chips.nva_mod"), MODULE).unwrap();
    let mut app = NovaApp::new(None);
    app.open(&folder);
    assert!(app.editor().is_some(), "{}", app.message());
    let mut window = window(app);
    let editor = window.state_mut().editor_mut().unwrap();
    let id = editor.place_symbol("chips/X", g(0, 0), 0, false).unwrap();
    editor.select([id]);
    window.run();
    menu(&mut window, "Design", "Edit symbol…");
    assert!(shows(&window, "symbols of a module cannot be changed"));
    assert!(window.state().symbol_editor().is_none());
}

#[test]
fn the_popup_for_choosing_leads_to_the_drawing() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    press(&mut window, Key::P);
    window.event(egui::Event::Text("zener".into()));
    window.run();
    button(&mut window, "Edit symbol…");
    assert!(!is_dialog_open(&window));
    assert_eq!(drawing(&window).symbol().name, "Zener");
    button(&mut window, "Close");

    press(&mut window, Key::P);
    button(&mut window, "New symbol…");
    // The libraries and groups that are there can be picked.
    button(&mut window, "Known libraries");
    button(&mut window, "std");
    button(&mut window, "Known groups");
    button(&mut window, "Diode");
    retype(&mut window, "Name", "Tunnel");
    press(&mut window, Key::Enter);
    assert!(shows(&window, "std/Diode/Tunnel"));
    assert_eq!(drawing(&window).symbol().name, "Tunnel");
}

#[test]
fn the_details_of_a_placed_symbol_lead_to_its_drawing() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let editor = window.state_mut().editor_mut().unwrap();
    (editor.place_symbol("std/Passive/R", g(0, 0), 0, false)).unwrap();
    window.run();
    click(&mut window, g(0, 0));
    click(&mut window, g(0, 0));
    assert!(is_dialog_open(&window));
    button(&mut window, "Edit symbol…");
    assert_eq!(drawing(&window).symbol().name, "R");
}

/// Writes pictures of the window to look at, if `NOVA_PICTURES` names a
/// folder for them.
#[test]
fn pictures_of_the_symbol_editor() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) else {
        return;
    };
    let write = |window: &mut Window, name: &str| {
        window.render().unwrap().save(folder.join(name)).unwrap();
    };
    let dir = TempDir::new();
    let mut window = project(&dir);
    menu(&mut window, "Design", "New symbol…");
    retype(&mut window, "Library", "mine");
    retype(&mut window, "Group", "Power");
    retype(&mut window, "Name", "LDO");
    write(&mut window, "symbol-new.png");
    button(&mut window, "Create");
    write(&mut window, "symbol-empty.png");
    press(&mut window, Key::B);
    click(&mut window, g(-4, -3));
    click(&mut window, g(4, 3));
    press(&mut window, Key::P);
    for (at, name) in [(g(-6, -1), "IN"), (g(-6, 1), "EN"), (g(6, -1), "OUT")] {
        if at.x > 0 {
            press(&mut window, Key::F);
        }
        click(&mut window, at);
        retype(&mut window, "Name", name);
        press(&mut window, Key::Enter);
    }
    write(&mut window, "symbol-pin.png");
    press(&mut window, Key::Escape);
    press(&mut window, Key::Escape);
    write(&mut window, "symbol.png");
    button(&mut window, "Edit pins…");
    paste(
        &mut window,
        "4\tGND\tPower input\tBottom\n5\tPG\tOpen drain\tRight",
    );
    write(&mut window, "symbol-pins.png");
    answer(&mut window, "OK");
    press(&mut window, Key::Home);
    write(&mut window, "symbol-from-pins.png");
}

#[test]
fn lines_lie_on_a_finer_grid_than_pins() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_symbol(&mut window);
    let near = Point {
        x: 3 * FINE_GRID,
        y: 0,
    };
    press(&mut window, Key::L);
    click(&mut window, near);
    let SymbolTool::Draw(pen) = drawing(&window).tool() else {
        panic!("{:?}", drawing(&window).tool());
    };
    assert_eq!(pen.begun(), [near]);
}

#[test]
fn the_drawing_stays_where_it_is_whatever_is_selected() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_symbol(&mut window);
    let before = window.get_by_label("Symbol drawing").rect();
    press(&mut window, Key::P);
    click(&mut window, g(-4, 0));
    let name = "a name that is far longer than the panel on the right is wide";
    retype(&mut window, "Name", name);
    press(&mut window, Key::Enter);
    press(&mut window, Key::L);
    click(&mut window, g(0, 4));
    click(&mut window, g(4, 4));
    press(&mut window, Key::Escape);
    press(&mut window, Key::Escape);
    for at in [g(2, 4), g(-4, 0), g(9, 9), g(2, 4), g(9, 9)] {
        click(&mut window, at);
        let now = window.get_by_label("Symbol drawing").rect();
        assert_eq!(now, before, "{at:?}");
    }
    command(&mut window, Key::A);
    let now = window.get_by_label("Symbol drawing").rect();
    assert_eq!(now, before);
}

/// Clicks a button of the popup that is open.
fn answer(window: &mut Window, label: &str) {
    let dialog = window.get_by_role(Role::Dialog);
    (dialog.get_by_role_and_label(Role::Button, label)).click();
    window.run();
}

fn paste(window: &mut Window, text: &str) {
    window.event(egui::Event::Paste(text.to_string()));
    window.run();
}

#[test]
fn circles_polygons_and_texts_are_drawn_in_the_window() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_symbol(&mut window);
    press(&mut window, Key::C);
    let (from, to) = (screen(&window, g(0, 0)), screen(&window, g(3, 0)));
    drag(&mut window, from, to);
    press(&mut window, Key::G);
    for at in [g(-2, 5), g(2, 5), g(0, 7), g(-2, 5)] {
        click(&mut window, at);
    }
    press(&mut window, Key::X);
    click(&mut window, g(0, -5));
    // What it says is typed right away.
    retype(&mut window, "Text", "LDO");
    press(&mut window, Key::Enter);
    let shapes = drawing(&window).shapes();
    assert!(matches!(shapes[0], Shape::Circle { radius, .. } if radius == g(3, 0).x));
    assert!(matches!(&shapes[1], Shape::Polygon { contour, .. } if contour.corners.len() == 3));
    assert!(matches!(&shapes[2], Shape::Text(text) if text.text == "LDO"));

    // All of it is in the file.
    command(&mut window, Key::S);
    let saved = parse_sym(dir.path("blink/lib/mine.nva_sym")).unwrap();
    let saved = &saved.get("Sensor/LDR").unwrap().shapes;
    assert_eq!(saved, drawing(&window).shapes());
}

#[test]
fn pins_are_duplicated_and_repeated() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_symbol(&mut window);
    press(&mut window, Key::P);
    click(&mut window, g(-4, 0));
    retype(&mut window, "Name", "D0");
    press(&mut window, Key::Enter);
    button(&mut window, "Repeat…");
    retype(&mut window, "Rows", "3");
    answer(&mut window, "Repeat");
    assert!(!is_dialog_open(&window));
    let names = |window: &Window| -> Vec<(String, Point)> {
        let pins = pins(drawing(window).shapes()).into_iter();
        pins.map(|pin| (pin.name.clone().unwrap_or_default(), pin.at))
            .collect()
    };
    let expected = [("D0", 0), ("D1", 2), ("D2", 4)];
    let expected = expected.map(|(name, y)| (name.to_string(), g(-4, y)));
    assert_eq!(names(&window), expected);

    command(&mut window, Key::A);
    button(&mut window, "Edit");
    // Its key is a part of what it is called.
    window.get_by_label_contains("Duplicate").click();
    window.run();
    assert_eq!(names(&window).len(), 6);
    assert_eq!(names(&window)[5].0, "D5");
    command(&mut window, Key::D);
    assert_eq!(names(&window).len(), 9);
}

#[test]
fn the_pins_of_a_symbol_are_typed_in_a_table() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_symbol(&mut window);
    button(&mut window, "Edit pins…");
    assert!(is_dialog_open(&window));
    button(&mut window, "New pin");
    // It is there to be named.
    retype(&mut window, "Name", "VIN");
    button(&mut window, "New pin");
    let field = |window: &Window, title: &str, line: usize| {
        let mut fields = window.get_all_by_role_and_label(Role::TextInput, title);
        fields.nth(line).unwrap().focus();
    };
    field(&window, "Number", 1);
    window.run();
    command(&mut window, Key::A);
    let mut fields = window.get_all_by_role_and_label(Role::TextInput, "Number");
    fields.nth(1).unwrap().type_text("1");
    drop(fields);
    window.run();
    answer(&mut window, "OK");
    assert!(is_dialog_open(&window) && shows(&window, "there is a pin 1 already"));

    // Lines of a table that are pasted change the pins of their numbers and
    // are added to the others.
    button(&mut window, "Cancel");
    assert!(pins(drawing(&window).shapes()).is_empty());
    button(&mut window, "Edit pins…");
    paste(
        &mut window,
        "Pin\tName\tType\tSide\n1\tVIN\tPower input\tLeft\n2\tGND\tP\tBottom",
    );
    paste(
        &mut window,
        "2\tVSS\tP\tBottom\n3\tVOUT\tPower output\tRight\n",
    );
    answer(&mut window, "OK");
    assert!(!is_dialog_open(&window), "{}", window.state().message());
    let shapes = drawing(&window).shapes();
    assert!(matches!(shapes[0], Shape::Box { .. }));
    let found: Vec<_> = (pins(shapes).iter())
        .map(|pin| {
            (
                &*pin.number,
                pin.name.as_deref().unwrap(),
                pin.kind,
                pin.toward,
            )
        })
        .collect();
    let expected = [
        ("1", "VIN", PinKind::PowerIn, Direction::Right),
        ("2", "VSS", PinKind::PowerIn, Direction::Up),
        ("3", "VOUT", PinKind::PowerOut, Direction::Left),
    ];
    assert_eq!(found, expected);

    // One is taken away again.
    button(&mut window, "Edit pins…");
    let mut buttons = window.get_all_by_role_and_label(Role::Button, "Remove");
    buttons.nth(1).unwrap().click();
    drop(buttons);
    window.run();
    answer(&mut window, "OK");
    assert_eq!(pins(drawing(&window).shapes()).len(), 2);
    assert_eq!(drawing(&window).steps().position(), 2);
}

#[test]
fn keys_in_a_list_of_the_table_leave_it_open() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_symbol(&mut window);
    button(&mut window, "Edit pins…");
    button(&mut window, "New pin");
    for key in [Key::Escape, Key::Enter] {
        (window.get_by_role_and_label(Role::ComboBox, "Type")).click();
        window.run();
        assert!(window.query_by_label("Open drain").is_some());
        press(&mut window, key);
        assert!(is_dialog_open(&window), "{key:?}");
        if window.query_by_label("Open drain").is_some() {
            press(&mut window, Key::Escape);
        }
        assert!(is_dialog_open(&window) && window.query_by_label("Open drain").is_none());
    }
    // Without a list in the way they close it.
    press(&mut window, Key::Escape);
    assert!(!is_dialog_open(&window));
    assert!(drawing(&window).shapes().is_empty());
}

/// Makes a footprint with one pad.
fn new_footprint(window: &mut Window, name: &str) {
    menu(window, "Design", "New footprint…");
    retype(window, "Name", name);
    button(window, "Create");
    press(window, Key::P);
    click(window, g(0, 0));
    command(window, Key::S);
    button(window, "Close");
}

#[test]
fn a_footprint_is_chosen_from_the_libraries() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    new_footprint(&mut window, "R_0402");
    new_footprint(&mut window, "R_0603");
    new_symbol(&mut window);
    button(&mut window, "Choose footprint…");
    // What is drawn is not left for another drawing.
    let dialog = window.get_by_role(Role::Dialog);
    assert!(dialog.query_by_label("New footprint…").is_none());
    button(&mut window, "R_0603");
    answer(&mut window, "Choose");
    let symbol = drawing(&window).symbol();
    assert_eq!(symbol.footprint.as_deref(), Some("R_0603"));
    button(&mut window, "Close");
    button(&mut window, "Discard");

    // On the sheet every selected part gets it at once.
    let editor = window.state_mut().editor_mut().unwrap();
    let ids = [0, 10].map(|x| {
        let placed = editor.place_symbol("std/Passive/R", g(x, 0), 0, false);
        placed.unwrap()
    });
    window.run();
    assert!(window.query_by_label("Choose footprint…").is_none());
    let editor = window.state_mut().editor_mut().unwrap();
    editor.select([ids[0]]);
    window.run();
    assert!(window.query_by_label("Choose footprint…").is_some());
    let editor = window.state_mut().editor_mut().unwrap();
    editor.select(ids);
    window.run();
    button(&mut window, "Choose footprint…");
    button(&mut window, "R_0402");
    answer(&mut window, "Choose");
    let symbols = &window.state().editor().unwrap().project().schematic.symbols;
    for id in ids {
        assert_eq!(symbols[&id].footprint.as_deref(), Some("R_0402"));
    }
}
