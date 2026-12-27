//! Parts in units, drawn and placed in the window.

mod common;

use std::path::PathBuf;

use common::TempDir;
use common::window::{
    Window, button, click_at, command, g, press, project, retype, right_click_at, screen, shows,
};
use eframe::egui::Key;
use egui_kittest::kittest::Queryable;
use nova_core::{Id, NoConnect, Object, Point, Shape};
use nova_parser::parser::sym_parser::parse_sym;
use nova_schematic::{Editor, SymbolEditor, Tool};

fn click(window: &mut Window, point: Point) {
    let at = screen(window, point);
    click_at(window, at);
}

fn drawing(window: &Window) -> &SymbolEditor {
    window.state().symbol_editor().expect("a symbol is open")
}

fn editor(window: &Window) -> &Editor {
    window.state().editor().unwrap()
}

/// The names of the units that are drawn, with the numbers of their pins.
fn units(editor: &SymbolEditor) -> Vec<String> {
    let units = editor.units().iter();
    let units = units.map(|unit| {
        let numbers = unit.shapes.iter().filter_map(Shape::pin);
        let numbers: Vec<&str> = numbers.map(|pin| &*pin.number).collect();
        format!("{} {}", unit.name, numbers.join(" "))
    });
    units.collect()
}

/// Draws an amplifier in two units and saves it as `mine/DUAL`. Its pins are
/// four steps beside the origin.
fn draw_dual(window: &mut Window) {
    button(window, "Design");
    button(window, "New symbol…");
    retype(window, "Library", "mine");
    retype(window, "Group", "");
    retype(window, "Name", "DUAL");
    button(window, "Create");
    press(window, Key::B);
    click(window, g(-2, -2));
    click(window, g(2, 2));
    press(window, Key::P);
    click(window, g(-4, 0));
    press(window, Key::F);
    click(window, g(4, 0));
    press(window, Key::Escape);
    press(window, Key::Escape);
    button(window, "Copy unit");
    command(window, Key::S);
}

/// Places `U1` with its units at 0 and at 20, and leaves the tool in hand.
fn place_dual(window: &mut Window) {
    draw_dual(window);
    button(window, "Close");
    press(window, Key::P);
    press(window, Key::Enter);
    click(window, g(0, 0));
    click(window, g(20, 0));
}

/// Puts the tool away. The next click is not one of two that are close.
fn put_away(window: &mut Window) {
    press(window, Key::Escape);
    click(window, g(0, -30));
}

/// The units of `U1`, each with what shows it.
fn placed(window: &Window) -> Vec<(String, Option<Id>)> {
    let editor = editor(window);
    let (id, _) = editor.project().schematic.symbols.iter().next().unwrap();
    let units = editor.units_of(*id).into_iter();
    units.map(|unit| (unit.name, unit.shown_by)).collect()
}

#[test]
fn a_symbol_is_drawn_in_units() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    draw_dual(&mut window);
    assert_eq!(units(drawing(&window)), ["A 1 2", "B 3 4"]);
    let saved = parse_sym(dir.path("blink/lib/mine.nva_sym")).unwrap();
    assert_eq!(saved.get("DUAL").unwrap().units.len(), 2);

    // The name of the one that is drawn is typed beside it.
    retype(&mut window, "Unit", "PWR");
    press(&mut window, Key::Enter);
    assert_eq!(units(drawing(&window)), ["A 1 2", "PWR 3 4"]);
    // What is typed belongs to the unit that is left.
    retype(&mut window, "Unit", "IO");
    button(&mut window, "A");
    assert_eq!(units(drawing(&window)), ["A 1 2", "IO 3 4"]);
    assert_eq!(drawing(&window).unit(), Some(0));
    retype(&mut window, "Unit", "IO");
    button(&mut window, "All units");
    assert!(window.state().message().contains("a unit IO already"));
    assert_eq!(units(drawing(&window)), ["A 1 2", "IO 3 4"]);
    assert_eq!(drawing(&window).unit(), None);
    assert!(window.query_by_label("Delete unit").is_none());

    button(&mut window, "IO");
    button(&mut window, "Delete unit");
    assert!(drawing(&window).units().is_empty());
    assert_eq!(drawing(&window).shapes().len(), 3);
    button(&mut window, "Add unit");
    assert_eq!(units(drawing(&window)), ["A 1 2", "B "]);
}

#[test]
fn shapes_are_moved_to_another_unit_by_the_menu() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    draw_dual(&mut window);
    let at = screen(&window, g(4, 0));
    click_at(&mut window, at);
    right_click_at(&mut window, at);
    button(&mut window, "Move to unit");
    let entries = window.query_all_by_label("A");
    let entry = entries.last().expect("the menu has the other unit");
    entry.click();
    window.run();
    assert_eq!(units(drawing(&window)), ["A 1 2 4", "B 3"]);
}

#[test]
fn the_table_of_pins_goes_on_from_all_units() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    draw_dual(&mut window);
    button(&mut window, "A");
    button(&mut window, "Edit pins…");
    button(&mut window, "New pin");
    button(&mut window, "OK");
    assert_eq!(units(drawing(&window)), ["A 1 2 5", "B 3 4"]);
}

#[test]
fn the_units_of_a_part_are_placed_one_after_the_other() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    place_dual(&mut window);
    let units = placed(&window);
    assert_eq!(units.len(), 2);
    assert!(units.iter().all(|(_, shown_by)| shown_by.is_some()));
    // It goes on with the next part, still as the tool for symbols.
    assert!(matches!(editor(&window).tool(), Tool::Place { .. }));
    put_away(&mut window);

    // The panel leads from one to the other.
    click(&mut window, g(20, 0));
    let second = units[1].1.unwrap();
    assert!(editor(&window).selection().contains(&second));
    button(&mut window, "U1A");
    assert!(editor(&window).selection().contains(&units[0].1.unwrap()));

    // One that is deleted can be placed again.
    button(&mut window, "U1B");
    press(&mut window, Key::Delete);
    assert_eq!(placed(&window)[1].1, None);
    click(&mut window, g(0, 0));
    button(&mut window, "Place unit B");
    click(&mut window, g(0, 20));
    assert!(placed(&window)[1].1.is_some());
    assert_eq!(*editor(&window).tool(), Tool::Select);
}

#[test]
fn a_unit_has_the_properties_of_its_part() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    place_dual(&mut window);
    put_away(&mut window);
    click(&mut window, g(20, 0));
    retype(&mut window, "Value", "LM358");
    press(&mut window, Key::Enter);
    let symbols = &editor(&window).project().schematic.symbols;
    assert_eq!(symbols.values().next().unwrap().value, "LM358");

    // The popup knows the pins of all units, and the marks at them.
    let mark = NoConnect {
        sheet: editor(&window).sheet(),
        at: g(24, 0),
    };
    let add = nova_core::Command::Add(Id::new_v4(), Object::NoConnect(mark));
    let design = window.state_mut().editor_mut().unwrap();
    design.execute("Mark", vec![add]).unwrap();
    window.run();
    let at = screen(&window, g(20, 0));
    click_at(&mut window, at);
    click_at(&mut window, at);
    assert!(shows(&window, "Pins (4)"));
    assert_eq!(window.query_all_by_label("Marked no-connect").count(), 1);
    assert_eq!(window.query_all_by_label("Not connected").count(), 3);
    button(&mut window, "Cancel");

    right_click_at(&mut window, at);
    button(&mut window, "Change unit");
    let entries = window.query_all_by_label("A");
    entries.last().expect("the menu has the other unit").click();
    window.run();
    let symbol = editor(&window).project().schematic.symbols.values().next();
    assert_eq!(symbol.unwrap().unit.as_deref(), Some("B"));
}

#[test]
fn a_unit_is_found_by_its_name() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    place_dual(&mut window);
    press(&mut window, Key::Escape);
    command(&mut window, Key::F);
    window.get_by_label("Find").type_text("u1b");
    window.run();
    press(&mut window, Key::Enter);
    let second = placed(&window)[1].1.unwrap();
    let selection = editor(&window).selection();
    assert_eq!(selection.iter().collect::<Vec<_>>(), [&second]);
}

/// Writes pictures of the window to look at, if `NOVA_PICTURES` names a
/// folder for them.
#[test]
fn pictures_of_units() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) else {
        return;
    };
    let write = |window: &mut Window, name: &str| {
        window.render().unwrap().save(folder.join(name)).unwrap();
    };
    let dir = TempDir::new();
    let mut window = project(&dir);
    draw_dual(&mut window);
    write(&mut window, "units-drawn.png");
    button(&mut window, "Close");
    press(&mut window, Key::P);
    write(&mut window, "units-chosen.png");
    press(&mut window, Key::Enter);
    click(&mut window, g(0, 0));
    let next = screen(&window, g(20, 0));
    window.hover_at(next);
    window.run();
    write(&mut window, "units-next.png");
    press(&mut window, Key::Escape);
    click(&mut window, g(0, 0));
    write(&mut window, "units-placed.png");
}
