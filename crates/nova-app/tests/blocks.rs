//! Blocks that show a sheet inside of another one, and buses, in the window.

mod common;

use std::collections::BTreeMap;

use common::TempDir;
use common::window::{
    Window, button, click_at, command, g, press, project, retype, right_click_at, screen, shows,
};
use eframe::egui::{Key, Modifiers, Role};
use egui_kittest::kittest::Queryable;
use nova_core::{
    Block, Command, FIRST_SHEET, Footprint, Id, LabelKind, Land, Object, Part, Point, Size, id_in,
};
use nova_schematic::Editor;

const R: &str = "std/Passive/R";

fn editor(window: &mut Window) -> &mut Editor {
    window.state_mut().editor_mut().unwrap()
}

/// What the shown sheet is called where it is.
fn shown(window: &Window) -> &str {
    let editor = window.state().editor().unwrap();
    let mut places = editor.places().iter();
    let place = places.find(|(place, _)| place == editor.place());
    &place.unwrap().1
}

fn last_step(window: &Window) -> &str {
    let history = window.state().editor().unwrap().history();
    history.undo_names().next().unwrap()
}

fn click(window: &mut Window, point: Point) {
    let at = screen(window, point);
    click_at(window, at);
}

fn double_click(window: &mut Window, point: Point) {
    let at = screen(window, point);
    click_at(window, at);
    click_at(window, at);
}

/// Asks for something in the menu of what is at a point.
fn menu(window: &mut Window, point: Point, entry: &str) {
    let at = screen(window, point);
    right_click_at(window, at);
    // The panel can have a button for the same.
    let entries = window.get_all_by_label_contains(entry);
    entries.last().unwrap().click();
    window.run();
}

fn tab<'a>(window: &'a Window, name: &'a str) -> egui_kittest::Node<'a> {
    window.get_by_role_and_label(Role::Button, name)
}

fn go_out(window: &mut Window) {
    window.key_press_modifiers(Modifiers::ALT, Key::ArrowUp);
    window.run();
}

/// A sheet `Filter`, on which `R1` is between the ports `IN` and `OUT`, and
/// the blocks `Left` and `Right` on the first sheet, which is shown.
fn blocks(dir: &TempDir) -> (Window, [Id; 2], Id) {
    let mut window = project(dir);
    let editor = editor(&mut window);
    editor.add_sheet("Filter", |_| false).unwrap();
    let part = editor.place_symbol(R, g(0, 0), 90_000, false).unwrap();
    editor.add_label("IN", LabelKind::Port, g(-3, 0)).unwrap();
    editor.add_label("OUT", LabelKind::Port, g(3, 0)).unwrap();
    editor.show_sheet(FIRST_SHEET);
    let sheet = editor.project().schematic.sheets[1].clone();
    let blocks = [("Left", 0), ("Right", 20)]
        .map(|(name, x)| (editor.add_block(name, sheet.clone(), g(x, 0), g(x + 12, 10))).unwrap());
    window.run();
    command(&mut window, Key::Num0);
    press(&mut window, Key::Home);
    (window, blocks, part)
}

fn block(window: &mut Window, id: Id) -> &Block {
    &editor(window).project().schematic.blocks[&id]
}

fn pins(window: &mut Window, id: Id) -> Vec<(String, Point)> {
    let pins = block(window, id).pins.iter();
    pins.map(|pin| (pin.name.clone(), pin.at)).collect()
}

#[test]
fn a_block_is_drawn_with_a_new_sheet_and_gone_into() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    button(&mut window, "Block");
    // Without a name there is nothing to call the sheet.
    button(&mut window, "Draw");
    assert!(shows(&window, "must not be empty"));
    retype(&mut window, "Name", "Supply");
    button(&mut window, "Draw");
    click(&mut window, g(0, 0));
    click(&mut window, g(10, 8));
    assert_eq!(last_step(&window), "Add block Supply");
    let schematic = &editor(&mut window).project().schematic;
    assert_eq!(schematic.sheets[1].title(), "Supply");
    assert_eq!(schematic.sheets[1].file, "sheets/Supply.nva_sch");
    let id = *schematic.blocks.keys().next().unwrap();
    assert_eq!(shown(&window), "blink");
    double_click(&mut window, g(5, 4));
    assert_eq!(shown(&window), "Supply");
    go_out(&mut window);
    assert_eq!(shown(&window), "blink");
    assert_eq!(*editor(&mut window).selection(), [id].into());
    // The other way there.
    window.key_press_modifiers(Modifiers::ALT, Key::ArrowDown);
    window.run();
    assert_eq!(shown(&window), "Supply");
}

#[test]
fn a_sheet_that_is_there_is_shown_by_another_block() {
    let dir = TempDir::new();
    let (mut window, [left, _], _) = blocks(&dir);
    press(&mut window, Key::S);
    (window.get_by_role_and_label(Role::ComboBox, "Sheet")).click();
    window.run();
    let choices = window.get_all_by_label("Filter");
    choices.last().unwrap().click();
    window.run();
    retype(&mut window, "Name", "left");
    button(&mut window, "Draw");
    // Which names are taken is said before anything is drawn.
    assert!(shows(&window, "another block"));
    retype(&mut window, "Name", "Third");
    button(&mut window, "Draw");
    click(&mut window, g(0, 14));
    click(&mut window, g(12, 22));
    let schematic = &editor(&mut window).project().schematic;
    assert_eq!(schematic.sheets.len(), 2);
    let mut blocks = schematic.blocks.iter();
    let (third, block) = blocks.find(|(_, block)| block.name == "Third").unwrap();
    assert_eq!(block.pins.len(), 2);
    assert_ne!(*third, left);
    assert!(tab(&window, "Third").rect().is_positive());
    // The symbol on it has another reference there.
    tab(&window, "Third").click();
    window.run();
    let references: Vec<String> = (editor(&mut window).page().symbols.values())
        .map(|symbol| symbol.reference.clone())
        .collect();
    assert_eq!(references, ["R3"]);
}

#[test]
fn ports_become_pins_of_the_block() {
    let dir = TempDir::new();
    let (mut window, [left, _], _) = blocks(&dir);
    double_click(&mut window, g(5, 6));
    assert_eq!(shown(&window), "Left");
    button(&mut window, "Port");
    retype(&mut window, "Net name", "EN");
    click(&mut window, g(-3, 3));
    press(&mut window, Key::Escape);
    press(&mut window, Key::Escape);
    go_out(&mut window);
    assert_eq!(pins(&mut window, left).len(), 2);
    menu(&mut window, g(5, 6), "Update pins");
    let names: Vec<String> = (pins(&mut window, left).into_iter())
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["IN", "OUT", "EN"]);
    menu(&mut window, g(5, 6), "Go in");
    assert_eq!(shown(&window), "Left");
}

#[test]
fn the_panel_changes_a_block() {
    let dir = TempDir::new();
    let (mut window, [left, _], _) = blocks(&dir);
    click(&mut window, g(5, 6));
    retype(&mut window, "Name", "Input");
    press(&mut window, Key::Enter);
    assert_eq!(block(&mut window, left).name, "Input");
    retype(&mut window, "Height", "25.4");
    press(&mut window, Key::Enter);
    assert_eq!(block(&mut window, left).end(), g(12, 20));
    assert_eq!(pins(&mut window, left)[0], ("IN".to_string(), g(0, 2)));
    button(&mut window, "Move IN down");
    assert_eq!(pins(&mut window, left)[0].1, g(0, 3));
    button(&mut window, "Move IN up");
    assert_eq!(pins(&mut window, left)[0].1, g(0, 2));
    button(&mut window, "Move IN to the other side");
    assert_eq!(pins(&mut window, left)[0].1.x, g(12, 0).x);
    // A name that is taken is said.
    retype(&mut window, "Name", "Right");
    press(&mut window, Key::Enter);
    assert!(window.state().message().contains("another block"));
    assert_eq!(block(&mut window, left).name, "Input");
}

#[test]
fn a_tab_of_a_block_renames_the_block() {
    let dir = TempDir::new();
    let (mut window, [left, _], _) = blocks(&dir);
    let at = tab(&window, "Left").rect().center();
    right_click_at(&mut window, at);
    assert!(window.query_by_label("Delete sheet").is_none());
    button(&mut window, "Rename block…");
    retype(&mut window, "Name", "Input");
    button(&mut window, "OK");
    assert_eq!(block(&mut window, left).name, "Input");
    assert_eq!(last_step(&window), "Change block Input");
    let sheets = &editor(&mut window).project().schematic.sheets;
    assert_eq!(sheets[1].title(), "Filter");
    // The next one goes through all of them.
    for name in ["Input", "Right", "blink"] {
        press(&mut window, Key::PageDown);
        assert_eq!(shown(&window), name);
    }
}

#[test]
fn a_symbol_has_the_reference_of_its_place() {
    let dir = TempDir::new();
    let (mut window, _, part) = blocks(&dir);
    tab(&window, "Right").click();
    window.run();
    click(&mut window, g(0, 0));
    assert_eq!(*editor(&mut window).selection(), [part].into());
    let field = window.get_by_role_and_label(Role::TextInput, "Reference");
    assert_eq!(field.value().as_deref(), Some("R2"));
    retype(&mut window, "Reference", "R9");
    press(&mut window, Key::Enter);
    assert_eq!(editor(&mut window).page().symbols[&part].reference, "R9");
    double_click(&mut window, g(0, 0));
    assert!(shows(&window, "R9"));
    // Its pins say the nets of this place.
    assert!(shows(&window, "Right/IN"), "the nets are named");
    press(&mut window, Key::Escape);
    tab(&window, "Left").click();
    window.run();
    assert_eq!(editor(&mut window).page().symbols[&part].reference, "R1");
}

#[test]
fn what_is_found_in_a_block_is_shown_there() {
    let dir = TempDir::new();
    let (mut window, _, part) = blocks(&dir);
    command(&mut window, Key::F);
    retype(&mut window, "Look for", "R2");
    window.run();
    assert!(shows(&window, "Right"));
    press(&mut window, Key::Enter);
    assert_eq!(shown(&window), "Right");
    assert_eq!(*editor(&mut window).selection(), [part].into());
    let at = screen(&window, g(0, 0));
    assert!(at.x > 110.0 && at.x < 1000.0 && at.y > 60.0, "{at}");
}

#[test]
fn a_net_that_goes_through_blocks_lists_its_pins() {
    let dir = TempDir::new();
    let (mut window, _, _) = blocks(&dir);
    let drawn = editor(&mut window);
    // From the end of the one to the beginning of the other.
    drawn.add_wire(g(12, 2), g(20, 2)).unwrap();
    drawn.add_label("MID", LabelKind::Signal, g(16, 2)).unwrap();
    drawn.show_net("MID");
    window.run();
    assert!(shows(&window, "R1.") && shows(&window, "R2."));
    (window.get_by_label_contains("R2.")).click();
    window.run();
    assert_eq!(shown(&window), "Right");
}

#[test]
fn wires_are_taken_out_of_a_bus() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    button(&mut window, "Bus");
    click(&mut window, g(0, 0));
    click(&mut window, g(0, 10));
    press(&mut window, Key::Escape);
    press(&mut window, Key::Escape);
    assert_eq!(last_step(&window), "Draw bus");
    let drawn = editor(&mut window);
    drawn
        .add_label("D[0..2]", LabelKind::Signal, g(0, 1))
        .unwrap();
    window.run();
    let at = screen(&window, g(0, 5));
    right_click_at(&mut window, at);
    window.get_by_label_contains("Take out").click();
    window.run();
    button(&mut window, "D1");
    click(&mut window, g(0, 6));
    click(&mut window, g(4, 6));
    // The next one is in hand then.
    click(&mut window, g(0, 8));
    click(&mut window, g(4, 8));
    let schematic = &editor(&mut window).project().schematic;
    let names: BTreeMap<i64, &str> = (schematic.labels.values())
        .map(|label| (label.at.y / g(0, 1).y, label.name.as_str()))
        .collect();
    let wanted = [(1, "D[0..2]"), (6, "D1"), (8, "D2")];
    assert_eq!(names, BTreeMap::from(wanted));
    assert_eq!(schematic.wires.len(), 2);
}

#[test]
fn a_bus_says_which_nets_it_has() {
    let dir = TempDir::new();
    let mut window = project(&dir);
    let drawn = editor(&mut window);
    let bus = drawn.add_bus(g(0, 0), g(0, 10)).unwrap()[0];
    drawn
        .add_label("D[0..2]", LabelKind::Signal, g(0, 1))
        .unwrap();
    drawn.select([bus]);
    window.run();
    assert!(shows(&window, "12.70 mm"));
    assert!(shows(&window, "D0 D1 D2"));
}

/// The parts of both blocks on a board, two of each. Those of the left one are
/// below one another, and those of the right one beside one another.
fn board(dir: &TempDir) -> (Window, [Id; 4]) {
    let (mut window, blocks, part) = blocks(dir);
    let editor = editor(&mut window);
    editor.enter(blocks[0]);
    let more = editor.place_symbol(R, g(10, 0), 0, false).unwrap();
    editor.leave();
    let pad = |number: &str, x| Land {
        number: number.into(),
        at: Point { x, y: 0 },
        size: Size {
            width: 1_000_000,
            height: 1_000_000,
        },
        ..Land::default()
    };
    editor.set_library_footprint(Footprint {
        name: "CHIP".into(),
        lands: vec![pad("1", -1_000_000), pad("2", 1_000_000)],
        ..Footprint::default()
    });
    let ids = [1, 2, 3, 4].map(Id::from_u128);
    let [left, right] = blocks;
    let commands = [
        (left, part, g(0, 0)),
        (right, part, g(20, 0)),
        (left, more, g(0, 5)),
        (right, more, g(25, 0)),
    ];
    let commands = ids.into_iter().zip(commands).enumerate();
    let commands = commands.map(|(number, (id, (block, symbol, at)))| {
        let part = Part {
            symbol: Some(id_in(&[block], symbol)),
            reference: format!("R{}", number + 1),
            footprint: Some("CHIP".into()),
            at,
            ..Part::default()
        };
        Command::Add(id, Object::Part(part))
    });
    let commands = commands.collect();
    editor.execute("Put parts", commands).unwrap();
    window.run();
    (window, ids)
}

#[test]
fn a_part_on_the_board_leads_to_the_place_of_its_symbol() {
    let dir = TempDir::new();
    let (mut window, _) = board(&dir);
    command(&mut window, Key::B);
    command(&mut window, Key::F);
    retype(&mut window, "Look for", "R2");
    window.run();
    press(&mut window, Key::Enter);
    press(&mut window, Key::Escape);
    window.run();
    assert_eq!(shown(&window), "Right");
    // And back from another place.
    command(&mut window, Key::B);
    tab(&window, "Left").click();
    window.run();
    click(&mut window, g(0, 0));
    command(&mut window, Key::B);
    let selected = window.state().board_editor().unwrap().selection();
    let selected: Vec<Id> = selected.iter().filter_map(|item| item.id()).collect();
    assert_eq!(selected, [Id::from_u128(1)]);
}

#[test]
fn the_layout_of_a_block_is_copied_to_the_others() {
    let dir = TempDir::new();
    let (mut window, [_, two, _, four]) = board(&dir);
    command(&mut window, Key::B);
    let at = window.state().board_position(g(0, 0)).unwrap();
    click_at(&mut window, at);
    let at = window.state().board_position(g(0, 0)).unwrap();
    right_click_at(&mut window, at);
    button(&mut window, "Copy the layout of Left to Right");
    assert_eq!(last_step(&window), "Copy the layout of Left to Right");
    let parts = &editor(&mut window).project().board.parts;
    // The one that was clicked stays where it is in the other block.
    assert_eq!((parts[&two].at, parts[&four].at), (g(20, 0), g(20, 5)));
}

/// Writes pictures of the window to look at. Does nothing unless the variable
/// `NOVA_PICTURES` names a folder for them.
#[test]
fn pictures_of_blocks() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else {
        return;
    };
    let dir = TempDir::new();
    let (mut window, _, _) = blocks(&dir);
    let drawn = editor(&mut window);
    drawn.add_wire(g(12, 2), g(20, 2)).unwrap();
    drawn.add_bus(g(0, 14), g(30, 14)).unwrap();
    drawn
        .add_label("D[0..7]", LabelKind::Signal, g(2, 14))
        .unwrap();
    window.run();
    press(&mut window, Key::Home);
    click(&mut window, g(5, 6));
    let picture = |window: &mut Window, name: &str| {
        let picture = window.render().unwrap();
        picture.save(folder.join(name)).unwrap();
    };
    picture(&mut window, "blocks.png");
    press(&mut window, Key::S);
    picture(&mut window, "block-question.png");
    press(&mut window, Key::Escape);
    double_click(&mut window, g(5, 6));
    picture(&mut window, "block-inside.png");
}
