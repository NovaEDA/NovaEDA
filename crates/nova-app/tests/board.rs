//! The board in the window.

mod common;

use std::collections::BTreeSet;
use std::path::PathBuf;

use common::TempDir;
use common::window::{
    Window, button, click_at, command, drag, is_dialog_open, press, retype, right_click_at, screen,
    shows, window,
};
use eframe::egui::{Event, Key, Modifiers, Role, Vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use nova_app::NovaApp;
use nova_core::{
    Barred, Command, Contour, CustomRule, Dimension, Drawing, FIRST_SHEET, Footprint, Id, Ink,
    InkShape, Joint, Keepout, Kind, LabelKind, Land, Layer, Level, Making, Measure, NetClass,
    Object, Part, PlacedSymbol, Plane, Point, Project, Quantity, Rules, Side, Size, Sizes, Span,
    Teardrops, Text, Track, Via, Which, Zone,
};
use nova_layout::{BoardEditor, BoardItem, BoardTool, Film, RouteMode, Tuning};
use nova_parser::parser::fp_parser::save_fp;
use nova_parser::parser::pcb_parser::parse_pcb;
use nova_schematic::{Editor, GRID};

const MM: i64 = 1_000_000;

fn mm(x: i64, y: i64) -> Point {
    Point {
        x: x * MM,
        y: y * MM,
    }
}

fn id(number: u128) -> Id {
    Id::from_u128(number)
}

const ONE: u128 = 1;
const TWO: u128 = 2;
const TRACK: u128 = 3;
const ZONE: u128 = 4;

fn item(number: u128) -> BoardItem {
    BoardItem::Object(id(number))
}

/// The commands for a board of 40 by 40 millimeters with two parts, a track
/// at the front and a zone at the back.
fn layout() -> Vec<Command> {
    let part = |reference: &str, at| {
        let nets = [("1", "IN"), ("2", "OUT")];
        Object::Part(Part {
            footprint: Some("CHIP".into()),
            reference: reference.into(),
            at,
            nets: (nets.map(|(land, net)| (land.to_string(), net.to_string()))).into(),
            ..Part::default()
        })
    };
    let track = Track {
        from: mm(5, 30),
        to: mm(35, 30),
        width: MM,
        layer: Layer::Top,
        net: None,
    };
    let zone = Zone {
        net: Some("OUT".into()),
        layers: BTreeSet::from([Layer::Bottom]),
        contour: Contour::rectangle(mm(2, 2), mm(38, 38)),
        clearance: MM / 5,
        width: MM / 5,
        ..Zone::default()
    };
    vec![
        Command::SetOutline(Some(Contour::rectangle(mm(0, 0), mm(40, 40)))),
        Command::Add(id(ONE), part("R1", mm(10, 10))),
        Command::Add(id(TWO), part("R2", mm(30, 10))),
        Command::Add(id(TRACK), Object::Track(track)),
        Command::Add(id(ZONE), Object::Zone(zone)),
    ]
}

/// A window with a project that has the board, and the sheet in front.
fn design(dir: &TempDir) -> Window {
    let mut app = NovaApp::new(None);
    app.create(&dir.path("blink"));
    let pad = |number: &str, at| Land {
        number: number.into(),
        at,
        size: Size {
            width: MM,
            height: MM,
        },
        ..Land::default()
    };
    let chip = Footprint {
        name: "CHIP".into(),
        lands: vec![pad("1", mm(-2, 0)), pad("2", mm(2, 0))],
        ..Footprint::default()
    };
    save_fp(dir.path("blink/lib/CHIP.nva_fp"), &chip).unwrap();
    app.open(&dir.path("blink"));
    let editor = app.editor_mut().expect("the project opens");
    editor.execute("Lay out", layout()).unwrap();
    window(app)
}

/// The same with the board in front.
fn board(dir: &TempDir) -> Window {
    let mut window = design(dir);
    button(&mut window, "Show board");
    window
}

/// Changes the design as if it had been done by hand.
fn execute(window: &mut Window, command: Command) {
    let editor = window.state_mut().editor_mut().unwrap();
    editor.execute("Change", vec![command]).unwrap();
    window.run();
}

fn add(window: &mut Window, number: u128, object: Object) {
    execute(window, Command::Add(id(number), object));
}

fn editor(window: &Window) -> &BoardEditor {
    window.state().board_editor().expect("the board is shown")
}

fn part(window: &Window, number: u128) -> &Part {
    &window.state().editor().unwrap().project().board.parts[&id(number)]
}

fn select(window: &mut Window, numbers: &[u128]) {
    let page = window.state_mut().board_editor_mut().unwrap();
    page.select(numbers.iter().map(|number| item(*number)));
    window.run();
}

fn selected(window: &Window) -> Vec<BoardItem> {
    editor(window).selection().iter().copied().collect()
}

fn click(window: &mut Window, point: Point) {
    let at = screen(window, point);
    click_at(window, at);
}

fn last_step(window: &Window) -> Option<&str> {
    let history = window.state().editor().unwrap().history();
    history.undo_names().next()
}

#[test]
fn the_board_takes_the_place_of_the_sheet_and_back() {
    let dir = TempDir::new();
    let mut window = design(&dir);
    assert!(window.state().board_editor().is_none());
    button(&mut window, "Show board");
    window.get_by_label("Board drawing");
    assert!(window.query_by_label("Schematic").is_none());
    // The whole board is in sight.
    let canvas = window.get_by_label("Board drawing").rect();
    for corner in [mm(0, 0), mm(40, 40)] {
        assert!(canvas.contains(screen(&window, corner)));
    }
    button(&mut window, "Show schematic");
    window.get_by_label("Schematic");
    assert!(window.state().board_editor().is_none());
    command(&mut window, Key::B);
    window.get_by_label("Board drawing");
    command(&mut window, Key::B);
    window.get_by_label("Schematic");
}

#[test]
fn parts_are_moved_turned_and_flipped() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    click(&mut window, mm(10, 10));
    assert_eq!(selected(&window), [item(ONE)]);
    let (from, to) = (screen(&window, mm(10, 10)), screen(&window, mm(15, 14)));
    drag(&mut window, from, to);
    let moved = part(&window, ONE).at;
    assert!((moved.x - 15 * MM).abs() < MM / 4 && (moved.y - 14 * MM).abs() < MM / 4);
    // It is on the grid.
    assert_eq!((moved.x % 100_000, moved.y % 100_000), (0, 0));
    assert_eq!(last_step(&window), Some("Move R1"));
    press(&mut window, Key::R);
    assert_eq!(part(&window, ONE).turn, 90_000);
    press(&mut window, Key::F);
    assert_eq!(part(&window, ONE).side, Side::Bottom);
    assert_eq!(part(&window, ONE).at, moved);
    for _ in 0..3 {
        command(&mut window, Key::Z);
    }
    assert_eq!(part(&window, ONE).at, mm(10, 10));
    assert_eq!(last_step(&window), Some("Lay out"));
    press(&mut window, Key::Delete);
    let parts = &window.state().editor().unwrap().project().board.parts;
    assert_eq!(parts.len(), 1);
    assert!(selected(&window).is_empty());
}

#[test]
fn a_box_selects_what_is_inside() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    let (from, to) = (screen(&window, mm(4, 4)), screen(&window, mm(36, 16)));
    drag(&mut window, from, to);
    assert_eq!(selected(&window), [item(ONE), item(TWO)]);
    press(&mut window, Key::Escape);
    assert!(selected(&window).is_empty());
    command(&mut window, Key::A);
    assert_eq!(selected(&window).len(), 5);
}

#[test]
fn layers_are_hidden_and_chosen() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    assert_eq!(editor(&window).layer(), Layer::Top);
    click(&mut window, mm(20, 30));
    assert_eq!(selected(&window), [item(TRACK)]);
    button(&mut window, "Show Top");
    assert!(!editor(&window).is_shown(Film::Copper(Layer::Top)));
    assert!(selected(&window).is_empty());
    click(&mut window, mm(20, 30));
    assert!(selected(&window).is_empty());
    // Working on it shows it again.
    button(&mut window, "Bottom");
    assert_eq!(editor(&window).layer(), Layer::Bottom);
    button(&mut window, "Top");
    assert!(editor(&window).is_shown(Film::Copper(Layer::Top)));
    press(&mut window, Key::PageDown);
    assert_eq!(editor(&window).layer(), Layer::Bottom);
    press(&mut window, Key::PageUp);
    assert_eq!(editor(&window).layer(), Layer::Top);
}

#[test]
fn the_open_connections_are_counted_and_follow_the_design() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    // Both nets go from one part to the other; the zone is on the other side.
    assert_eq!(editor(&window).scene().air.len(), 2);
    window.get_by_label("Open connections (2)");
    click(&mut window, mm(10, 10));
    press(&mut window, Key::Delete);
    window.get_by_label("Open connections (0)");
    command(&mut window, Key::Z);
    window.get_by_label("Open connections (2)");
}

#[test]
fn the_keys_of_the_sheet_do_nothing_on_the_board() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    click(&mut window, mm(10, 10));
    for key in [Key::W, Key::L, Key::Q, Key::P, Key::Backtick] {
        press(&mut window, key);
    }
    assert_eq!(last_step(&window), Some("Lay out"));
    let tool = window.state().editor().unwrap().tool().clone();
    assert_eq!(tool, nova_schematic::Tool::Select);
    assert_eq!(selected(&window), [item(ONE)]);
}

#[test]
fn the_board_is_saved_with_the_design() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    click(&mut window, mm(10, 10));
    press(&mut window, Key::R);
    command(&mut window, Key::S);
    assert!(!window.state().editor().unwrap().is_changed());
    let saved = parse_pcb(dir.path("blink/blink.nva_pcb")).unwrap();
    assert_eq!(saved.parts[&id(ONE)].turn, 90_000);
    // The window is there for another project too.
    window.state_mut().create(&dir.path("other"));
    window.run();
    window.get_by_label("Board drawing");
    assert!(editor(&window).scene().marks().is_empty());
}

fn project(window: &Window) -> &Project {
    window.state().editor().unwrap().project()
}

/// Puts the symbols `R1` and `R7` on the sheet, whose footprint is that of the
/// parts.
fn draw_symbols(window: &mut Window) {
    let symbol = |reference: &str, x| {
        Object::Symbol(PlacedSymbol {
            sheet: FIRST_SHEET,
            lib: Some("std/Passive/R".into()),
            unit: None,
            reference: reference.into(),
            value: String::new(),
            footprint: Some("CHIP".into()),
            fields: Default::default(),
            at: Point { x, y: 0 },
            turn: 0,
            flip: false,
            build: Default::default(),
            spice: Default::default(),
            swaps: Default::default(),
        })
    };
    let symbols = vec![
        Command::Add(id(71), symbol("R1", 0)),
        Command::Add(id(77), symbol("R7", 25_400_000)),
    ];
    let editor = window.state_mut().editor_mut().unwrap();
    editor.execute("Draw", symbols).unwrap();
    window.run();
}

#[test]
fn the_board_is_brought_up_to_date_after_a_look() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    draw_symbols(&mut window);
    button(&mut window, "Update from schematic…");
    assert!(is_dialog_open(&window));
    for line in ["Join R1 with its symbol", "Add R7 (CHIP)"] {
        assert!(shows(&window, line), "{line}");
    }
    // Nothing happens before the user says so.
    assert_eq!(project(&window).board.parts.len(), 2);
    button(&mut window, "Cancel");
    assert!(!is_dialog_open(&window));
    assert_eq!(last_step(&window), Some("Draw"));

    press(&mut window, Key::F8);
    button(&mut window, "Update");
    assert!(!is_dialog_open(&window));
    assert_eq!(last_step(&window), Some("Update the board"));
    let parts = &project(&window).board.parts;
    let (new, _) = (parts.iter())
        .find(|(_, part)| part.symbol == Some(id(77)))
        .expect("the part is there");
    assert_eq!(parts.len(), 3);
    // The new one is in hand, and in sight.
    assert_eq!(selected(&window), [BoardItem::Object(*new)]);
    let canvas = window.get_by_label("Board drawing").rect();
    assert!(canvas.contains(screen(&window, parts[new].at)));
    command(&mut window, Key::Z);
    assert_eq!(project(&window).board.parts.len(), 2);
}

#[test]
fn an_update_is_asked_for_on_the_sheet_and_shows_the_board() {
    let dir = TempDir::new();
    let mut window = design(&dir);
    draw_symbols(&mut window);
    press(&mut window, Key::F8);
    button(&mut window, "Update");
    window.get_by_label("Board drawing");
    // There is nothing more to do.
    press(&mut window, Key::F8);
    assert!(shows(&window, "The board is up to date"));
    let update = window.get_by_role_and_label(Role::Button, "Update");
    assert!(update.accesskit_node().is_disabled());
    press(&mut window, Key::Escape);
    assert!(!is_dialog_open(&window));
}

#[test]
fn what_an_update_does_is_chosen() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    draw_symbols(&mut window);
    press(&mut window, Key::F8);
    button(&mut window, "Update");
    let gone = vec![Command::Remove(id(77))];
    let editor = window.state_mut().editor_mut().unwrap();
    editor.execute("Take away", gone).unwrap();
    window.run();
    press(&mut window, Key::F8);
    assert!(shows(&window, "Remove R7"));
    button(&mut window, "Remove parts whose symbol is gone");
    assert!(!shows(&window, "Remove R7"));
    button(&mut window, "Remove parts whose symbol is gone");
    button(&mut window, "Update");
    assert_eq!(project(&window).board.parts.len(), 2);
}

#[test]
fn the_values_of_a_part_are_typed() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    click(&mut window, mm(10, 10));
    assert!(shows(&window, "Part R1"));
    retype(&mut window, "X", "12.5");
    press(&mut window, Key::Enter);
    let half = Point {
        x: 12_500_000,
        y: 10 * MM,
    };
    assert_eq!(part(&window, ONE).at, half);
    assert_eq!(last_step(&window), Some("Change R1"));
    retype(&mut window, "Rotation", "45");
    press(&mut window, Key::Enter);
    assert_eq!(part(&window, ONE).turn, 45_000);
    // The reference comes and goes.
    assert!(part(&window, ONE).caption.is_none());
    button(&mut window, "Print reference");
    let caption = part(&window, ONE).caption.expect("it is printed");
    assert!(caption.at.y < 0 && caption.size > 0);
    button(&mut window, "Print reference");
    assert!(part(&window, ONE).caption.is_none());

    // What cannot be is said, and changes nothing.
    retype(&mut window, "X", "wide");
    press(&mut window, Key::Enter);
    assert!(window.state().message().contains("not a length"));
    assert_eq!(part(&window, ONE).at, half);
    // What is typed is not lost by a click on something else.
    retype(&mut window, "Y", "11");
    click(&mut window, mm(20, 30));
    assert_eq!(part(&window, ONE).at.y, 11 * MM);
}

#[test]
fn the_values_of_copper_are_typed() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    let via = Via {
        at: mm(20, 35),
        size: MM,
        drill: MM / 2,
        to: Layer::Bottom,
        ..Via::default()
    };
    let editor = window.state_mut().editor_mut().unwrap();
    let new = vec![Command::Add(id(9), Object::Via(via))];
    editor.execute("Drill", new).unwrap();
    window.run();

    click(&mut window, mm(20, 30));
    retype(&mut window, "Width", "0.4");
    press(&mut window, Key::Enter);
    retype(&mut window, "Net", "OUT");
    press(&mut window, Key::Enter);
    let track = &project(&window).board.tracks[&id(TRACK)];
    assert_eq!((track.width, track.net.as_deref()), (400_000, Some("OUT")));
    retype(&mut window, "Width", "0");
    press(&mut window, Key::Enter);
    assert!(window.state().message().contains("more than zero"));

    click(&mut window, mm(20, 35));
    retype(&mut window, "Hole", "1.2");
    press(&mut window, Key::Enter);
    // A hole that is wider than its via would leave no copper.
    assert!(window.state().message().contains("hole"));
    assert_eq!(project(&window).board.vias[&id(9)].drill, MM / 2);
    retype(&mut window, "Hole", "0.4");
    press(&mut window, Key::Enter);
    assert_eq!(project(&window).board.vias[&id(9)].drill, 400_000);
}

#[test]
fn the_values_of_a_zone_are_typed() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    // The zone is on the back only, and nothing else is there.
    click(&mut window, mm(2, 20));
    assert_eq!(selected(&window), [item(ZONE)]);
    retype(&mut window, "Clearance", "0.5");
    press(&mut window, Key::Enter);
    button(&mut window, "Layer Top");
    let zone = |window: &Window| project(window).board.zones[&id(ZONE)].clone();
    assert_eq!(zone(&window).clearance, MM / 2);
    // It could not be read from the file again.
    retype(&mut window, "Clearance", "-0.5");
    press(&mut window, Key::Enter);
    assert_eq!(zone(&window).clearance, MM / 2);
    assert!(shows(&window, "It must not be less than zero"));
    let both = BTreeSet::from([Layer::Top, Layer::Bottom]);
    assert_eq!(zone(&window).layers, both);
    window.get_by_role_and_label(Role::ComboBox, "Pads").click();
    window.run();
    button(&mut window, "Thermal bridges");
    assert!(matches!(zone(&window).joint, Joint::Thermal { gap, spoke } if gap > 0 && spoke > 0));
    retype(&mut window, "Bridge width", "0.3");
    press(&mut window, Key::Enter);
    let joint = zone(&window).joint;
    assert!(matches!(joint, Joint::Thermal { spoke: 300_000, .. }));
    button(&mut window, "Filled with lines");
    assert!(zone(&window).hatch.is_some());
    retype(&mut window, "Gap between lines", "0.8");
    press(&mut window, Key::Enter);
    let hatch = zone(&window).hatch.unwrap();
    assert_eq!((hatch.gap, hatch.turn), (800_000, 45_000));
    // It has to be on a layer.
    button(&mut window, "Layer Top");
    button(&mut window, "Layer Bottom");
    assert_eq!(zone(&window).layers, BTreeSet::from([Layer::Bottom]));
}

#[test]
fn a_track_is_completed_and_pads_are_led_out() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    let open = |window: &Window| {
        let editor = window.state().board_editor().unwrap();
        editor.scene().air.len()
    };
    let count = |window: &Window| {
        let board = &project(window).board;
        (board.tracks.len(), board.vias.len())
    };
    // One of each net, as there is no copper in the zone yet.
    assert_eq!((open(&window), count(&window)), (2, (1, 0)));
    press(&mut window, Key::X);
    click(&mut window, mm(8, 10));
    click(&mut window, mm(8, 14));
    press(&mut window, Key::E);
    let (tracks, vias) = count(&window);
    assert!(tracks > 2 && vias == 0);
    assert_eq!(open(&window), 1);
    // Nothing is left to do there.
    point_at(&mut window, mm(8, 10));
    press(&mut window, Key::E);
    assert!(shows(&window, "All of IN is connected"));
    press(&mut window, Key::Escape);

    command(&mut window, Key::A);
    let at = screen(&window, mm(10, 10));
    right_click_at(&mut window, at);
    button(&mut window, "Connect pads to zones with vias");
    assert_eq!((open(&window), count(&window).1), (0, 2));
    press(&mut window, Key::O);
    assert!(shows(&window, "No pad of what is selected needs a via"));
    command(&mut window, Key::Z);
    assert_eq!((open(&window), count(&window).1), (1, 0));
}

#[test]
fn a_group_is_made_named_and_taken_apart() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    press(&mut window, Key::Escape);
    command(&mut window, Key::G);
    assert!(shows(&window, "Select two things or more"));
    select(&mut window, &[TRACK, ONE]);
    command(&mut window, Key::G);
    assert_eq!(project(&window).board.groups.len(), 1);
    retype(&mut window, "Name", "Supply");
    press(&mut window, Key::Enter);
    let names = |window: &Window| -> Vec<String> {
        let groups = project(window).board.groups.values();
        groups.map(|group| group.name.clone()).collect()
    };
    assert_eq!(names(&window), ["Supply"]);
    // A click takes the whole group, and one more only what is there.
    select(&mut window, &[TWO]);
    click(&mut window, mm(20, 30));
    assert_eq!(selected(&window), [item(ONE), item(TRACK)]);
    if let Ok(folder) = std::env::var("NOVA_PICTURES") {
        let picture = window.render().unwrap();
        picture.save(format!("{folder}/group.png")).unwrap();
    }
    click(&mut window, mm(20, 30));
    assert_eq!(selected(&window), [item(TRACK)]);

    select(&mut window, &[ONE, TRACK]);
    let at = screen(&window, mm(20, 30));
    right_click_at(&mut window, at);
    window.get_by_label_contains("Ungroup").click();
    window.run();
    assert!(names(&window).is_empty());
    let modifiers = Modifiers::COMMAND | Modifiers::SHIFT;
    window.key_press_modifiers(modifiers, Key::G);
    window.run();
    assert!(shows(&window, "Nothing that is selected is in a group"));
}

#[test]
fn what_is_not_to_be_picked_is_passed_over() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    window.get_by_label("What can be picked").click();
    window.run();
    window
        .get_by_role_and_label(Role::CheckBox, "Zones")
        .click();
    window.run();
    assert!(shows(&window, "What can be picked (1 off)"));
    // There is nothing but the edge of the zone.
    click(&mut window, mm(2, 20));
    assert_eq!(selected(&window), []);
    click(&mut window, mm(20, 30));
    assert_eq!(selected(&window), [item(TRACK)]);
    // Further down than the window goes.
    window.get_by_label("Pick everything").scroll_to_me();
    window.run();
    button(&mut window, "Pick everything");
    assert!(!shows(&window, "off)"));
    click(&mut window, mm(2, 20));
    assert_eq!(selected(&window), [item(ZONE)]);
}

#[test]
fn the_values_of_a_text_are_typed() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    let text = Text {
        text: "REV 1".into(),
        at: mm(20, 22),
        size: 2 * MM,
        ..Text::default()
    };
    let drawing = Drawing {
        plane: Plane::Ink(Side::Top),
        net: None,
        ink: Ink {
            shape: InkShape::Text(text),
            width: MM / 5,
        },
    };
    let editor = window.state_mut().editor_mut().unwrap();
    let new = vec![Command::Add(id(9), Object::Drawing(drawing))];
    editor.execute("Write", new).unwrap();
    window.run();
    click(&mut window, mm(20, 22));
    retype(&mut window, "Text", "REV 2");
    press(&mut window, Key::Enter);
    let drawing = &project(&window).board.drawings[&id(9)];
    let InkShape::Text(text) = &drawing.ink.shape else {
        panic!("it is a text");
    };
    assert_eq!(text.text, "REV 2");

    // Lines need a width, as the file says.
    let line = Drawing {
        plane: Plane::Ink(Side::Top),
        net: None,
        ink: Ink {
            shape: InkShape::Line {
                from: mm(12, 25),
                to: mm(28, 25),
            },
            width: MM / 5,
        },
    };
    let editor = window.state_mut().editor_mut().unwrap();
    let new = vec![Command::Add(id(10), Object::Drawing(line))];
    editor.execute("Draw", new).unwrap();
    window.run();
    click(&mut window, mm(20, 25));
    for width in ["0", "-1"] {
        retype(&mut window, "Line width", width);
        press(&mut window, Key::Enter);
        assert_eq!(project(&window).board.drawings[&id(10)].ink.width, MM / 5);
    }
}

/// Writes pictures of the window to look at, if `NOVA_PICTURES` names a
/// folder for them.
#[test]
fn pictures_of_the_board() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) else {
        return;
    };
    let write = |window: &mut Window, name: &str| {
        window.render().unwrap().save(folder.join(name)).unwrap();
    };
    let dir = TempDir::new();
    let (mut window, _) = linked(&dir);
    window.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::B);
    window.run();
    command(&mut window, Key::B);
    click(&mut window, mm(12, 10));
    point_at(&mut window, mm(12, 10));
    press(&mut window, Key::Backtick);
    write(&mut window, "board-beside.png");
    let dir = TempDir::new();
    let mut window = board(&dir);
    draw_symbols(&mut window);
    click(&mut window, mm(2, 20));
    write(&mut window, "board-zone.png");
    press(&mut window, Key::F8);
    write(&mut window, "board-update.png");
    button(&mut window, "Update");
    write(&mut window, "board-updated.png");
    press(&mut window, Key::X);
    click(&mut window, mm(32, 10));
    click(&mut window, mm(32, 20));
    point_at(&mut window, mm(20, 25));
    write(&mut window, "board-route.png");
    point_at(&mut window, mm(24, 32));
    write(&mut window, "board-clash.png");
    press(&mut window, Key::Escape);
    put_narrow_track(&mut window);
    button(&mut window, "Check");
    write(&mut window, "board-check.png");
    button(&mut window, NARROW);
    point_at(&mut window, mm(5, 20));
    write(&mut window, "board-problem.png");
    retype(&mut window, "Reason", "A fuse");
    write(&mut window, "board-judge.png");
    button(&mut window, "Accept");
    button(&mut window, "Accepted (1)");
    write(&mut window, "board-accepted.png");
    button(&mut window, "Board setup…");
    button(&mut window, "New class");
    retype(&mut window, "Name", "Power");
    write(&mut window, "board-setup.png");
    button(&mut window, "New rule");
    retype(&mut window, "Name", "High voltage");
    retype(&mut window, "Nets (For)", "HV*");
    button(&mut window, "Track (For)");
    retype(&mut window, "Clearance (Least)", "1.5");
    retype(&mut window, "Track width (Usual)", "0.5");
    write(&mut window, "board-rule.png");
    let dir = TempDir::new();
    let mut window = board(&dir);
    // Another track makes room for the one that is led.
    press(&mut window, Key::X);
    choose(&mut window, "In its way", "Push");
    click(&mut window, mm(12, 10));
    click(&mut window, mm(12, 30));
    point_at(&mut window, mm(24, 30));
    write(&mut window, "board-push.png");
    press(&mut window, Key::Escape);
    press(&mut window, Key::Escape);
    add_plugs(&mut window);
    button(&mut window, "Route pair");
    choose(&mut window, "In its way", "Go around");
    click(&mut window, mm(6, 18));
    click(&mut window, mm(14, 24));
    point_at(&mut window, mm(24, 16));
    write(&mut window, "board-pair.png");
    press(&mut window, Key::Escape);
    press(&mut window, Key::Escape);
    add_clock(&mut window);
    button(&mut window, "Design");
    button(&mut window, "Net lengths");
    button(&mut window, "Match length");
    click(&mut window, mm(7, 20));
    point_at(&mut window, mm(26, 20));
    write(&mut window, "board-lengths.png");
    let rules = Rules {
        making: Making {
            teardrops: Teardrops {
                pads: true,
                vias: true,
                ..Teardrops::default()
            },
            ..Making::default()
        },
        ..Rules::default()
    };
    execute(&mut window, Command::SetRules(rules));
    press(&mut window, Key::Escape);
    let lead = |from: Point, to: Point| {
        Object::Track(Track {
            from,
            to,
            width: MM / 4,
            layer: Layer::Top,
            net: Some("IN".into()),
        })
    };
    let via = Object::Via(Via {
        at: mm(20, 14),
        size: 3 * MM / 2,
        drill: MM / 2,
        from: Layer::Top,
        to: Layer::Bottom,
        net: Some("IN".into()),
    });
    for (number, object) in [
        (31, lead(mm(8, 10), mm(12, 14))),
        (32, lead(mm(12, 14), mm(20, 14))),
        (33, via),
        (34, lead(mm(20, 14), mm(24, 14))),
        (35, lead(mm(24, 14), mm(28, 10))),
    ] {
        add(&mut window, number, object);
    }
    write(&mut window, "board-teardrops.png");
    press(&mut window, Key::Escape);
    press(&mut window, Key::Escape);
    press(&mut window, Key::D);
    for point in [mm(0, 0), mm(40, 0), mm(20, 4)] {
        click(&mut window, point);
    }
    choose(&mut window, "Measure as", "Vertical");
    for point in [mm(0, 0), mm(0, 40)] {
        click(&mut window, point);
    }
    point_at(&mut window, mm(6, 20));
    write(&mut window, "board-dimension.png");
    press(&mut window, Key::Escape);
    press(&mut window, Key::Escape);
    click(&mut window, mm(8, 4));
    write(&mut window, "board-dimension-values.png");
    press(&mut window, Key::Escape);
    press(&mut window, Key::Escape);
    command(&mut window, Key::A);
    command(&mut window, Key::T);
    radio(&mut window, "Circle");
    write(&mut window, "board-repeat.png");
}

/// Points at a place without a click.
fn point_at(window: &mut Window, point: Point) {
    let at = screen(window, point);
    window.hover_at(at);
    window.run();
}

fn tracks(window: &Window) -> Vec<&Track> {
    project(window).board.tracks.values().collect()
}

#[test]
fn a_track_is_led_with_the_mouse() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    button(&mut window, "Route");
    choose(&mut window, "In its way", "Stop");
    click(&mut window, mm(12, 10));
    assert!(editor(&window).is_routing());
    // Straight ahead is a pad of another net, and that is said.
    click(&mut window, mm(32, 10));
    assert!(window.state().message().contains("R2.1 (IN)"));
    assert_eq!(tracks(&window).len(), 1);
    for at in [mm(12, 20), mm(32, 20), mm(32, 10)] {
        click(&mut window, at);
    }
    assert!(!editor(&window).is_routing());
    assert_eq!(last_step(&window), Some("Route OUT"));
    assert_eq!(tracks(&window).len(), 4);
    window.get_by_label("Open connections (1)");
    // One step takes all of it back.
    command(&mut window, Key::Z);
    assert_eq!(tracks(&window).len(), 1);
}

#[test]
fn a_track_goes_around_what_is_in_its_way() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    button(&mut window, "Route");
    click(&mut window, mm(12, 10));
    // Straight ahead is a pad of another net.
    click(&mut window, mm(32, 10));
    assert!(!editor(&window).is_routing());
    assert_eq!(last_step(&window), Some("Route OUT"));
    assert!(tracks(&window).len() > 3);
    window.get_by_label("Open connections (1)");
}

/// Puts two plugs with a pair of nets on the board, `D+` over `D-`.
fn add_plugs(window: &mut Window) {
    for (number, x) in [(20, 6), (21, 34)] {
        let nets = [("1", "D-"), ("2", "D+")];
        let part = Part {
            footprint: Some("CHIP".into()),
            reference: format!("J{number}"),
            at: mm(x, 20),
            turn: 90_000,
            nets: (nets.map(|(land, net)| (land.to_string(), net.to_string()))).into(),
            ..Part::default()
        };
        add(window, number, Object::Part(part));
    }
}

#[test]
fn a_pair_is_led_with_the_mouse() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    add_plugs(&mut window);
    button(&mut window, "Route pair");
    assert_eq!(*editor(&window).tool(), BoardTool::Pair(None));
    // It says what is missing where there is no pair.
    click(&mut window, mm(12, 10));
    assert!(window.state().message().contains("no pair of nets"));
    choose(&mut window, "In its way", "Go around");
    click(&mut window, mm(6, 18));
    assert!(editor(&window).is_routing());
    // Each click is a place, and Delete takes it back.
    click(&mut window, mm(16, 20));
    press(&mut window, Key::Delete);
    assert!(editor(&window).is_routing());
    let before = tracks(&window).len();
    click(&mut window, mm(34, 18));
    assert!(!editor(&window).is_routing());
    assert_eq!(last_step(&window), Some("Route pair D"));
    assert!(tracks(&window).len() >= before + 2);
    let nets = tracks(&window)
        .into_iter()
        .filter_map(|track| track.net.clone());
    let nets: BTreeSet<String> = nets.collect();
    assert_eq!(nets, ["D+", "D-"].map(str::to_string).into());
    // The key for it, and one step takes all of it back.
    command(&mut window, Key::Z);
    assert_eq!(tracks(&window).len(), before);
    press(&mut window, Key::Escape);
    window.key_press_modifiers(Modifiers::SHIFT, Key::X);
    window.run();
    assert_eq!(*editor(&window).tool(), BoardTool::Pair(None));
}

#[test]
fn a_via_leads_a_pair_to_the_other_side() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    add_plugs(&mut window);
    window.key_press_modifiers(Modifiers::SHIFT, Key::X);
    click(&mut window, mm(6, 18));
    point_at(&mut window, mm(16, 20));
    press(&mut window, Key::V);
    assert_eq!(editor(&window).layer(), Layer::Bottom);
    assert!(editor(&window).is_routing());
    click(&mut window, mm(24, 20));
    press(&mut window, Key::Enter);
    assert_eq!(last_step(&window), Some("Route pair D"));
    let board = &window.state().editor().unwrap().project().board;
    assert_eq!(board.vias.len(), 2);
}

/// Adds a net from left to right that a rule wants to be 40 mm long.
fn add_clock(window: &mut Window) {
    let track = Track {
        from: mm(5, 20),
        to: mm(35, 20),
        width: MM / 4,
        layer: Layer::Top,
        net: Some("CLK".into()),
    };
    add(window, 30, Object::Track(track));
    let mut rule = CustomRule {
        name: "clock".into(),
        one: Which {
            nets: vec!["CLK".into()],
            ..Which::default()
        },
        ..CustomRule::default()
    };
    rule.set(
        Quantity::Length,
        Span {
            least: Some(39 * MM),
            most: Some(41 * MM),
            ..Span::default()
        },
    );
    let rules = Rules {
        custom: vec![rule],
        ..Rules::default()
    };
    execute(window, Command::SetRules(rules));
}

#[test]
fn a_net_is_made_as_long_as_it_should_be() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    add_clock(&mut window);
    assert!(!shows(&window, "Net lengths"));
    button(&mut window, "Design");
    button(&mut window, "Net lengths");
    assert!(shows(&window, "CLK: 30mm of 40mm"));
    // Only nets with a rule are listed, unless all are wanted.
    assert!(!shows(&window, "OUT"));
    button(&mut window, "Match length");
    click(&mut window, mm(7, 20));
    click(&mut window, mm(33, 20));
    assert_eq!(last_step(&window), Some("Match length of CLK"));
    assert!(shows(&window, "CLK: 40mm of 40mm"));
    assert!(tracks(&window).len() > 10);
    // A click on the line shows the net apart from the others.
    button(&mut window, "CLK: 40mm of 40mm");
    assert_eq!(editor(&window).highlight(), Some("CLK"));
    button(&mut window, "CLK: 40mm of 40mm");
    assert_eq!(editor(&window).highlight(), None);
}

#[test]
fn how_tracks_are_bent_can_be_chosen() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    add_clock(&mut window);
    assert!(window.query_by_label("Target").is_none());
    press(&mut window, Key::U);
    retype(&mut window, "Target", "36");
    retype(&mut window, "Height", "2.5");
    retype(&mut window, "Gap", "1");
    button(&mut window, "One side");
    let how = Tuning {
        target: Some(36 * MM),
        height: 5 * MM / 2,
        gap: Some(MM),
        is_one_sided: true,
        is_alone: false,
    };
    let is_so = |window: &Window, how| match editor(window).tool() {
        BoardTool::Tune { how: own, .. } => *own == how,
        _ => false,
    };
    assert!(is_so(&window, how));
    // What cannot be read changes nothing, and an empty one is as usual.
    retype(&mut window, "Gap", "x");
    retype(&mut window, "Height", "");
    let height = Tuning::default().height;
    let gap = None;
    assert!(is_so(&window, Tuning { height, gap, ..how }));
    click(&mut window, mm(7, 20));
    click(&mut window, mm(33, 20));
    let bent = tracks(&window).into_iter();
    let bent = bent.filter(|track| track.net.as_deref() == Some("CLK"));
    let ys: BTreeSet<i64> = bent.map(|track| track.to.y).collect();
    let is_above = ys.iter().all(|y| *y <= 20 * MM);
    assert!(is_above != ys.iter().all(|y| *y >= 20 * MM));
    // It is still so the next time.
    press(&mut window, Key::Escape);
    press(&mut window, Key::X);
    press(&mut window, Key::U);
    assert!(is_so(&window, Tuning { height, gap, ..how }));
}

#[test]
fn the_keys_of_a_route() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    press(&mut window, Key::X);
    click(&mut window, mm(12, 10));
    click(&mut window, mm(12, 14));
    click(&mut window, mm(12, 18));
    // The last place is taken back, and the design stays as it is.
    press(&mut window, Key::Backspace);
    assert!(editor(&window).is_routing());
    assert_eq!(last_step(&window), Some("Lay out"));
    point_at(&mut window, mm(20, 20));
    press(&mut window, Key::V);
    assert_eq!(editor(&window).layer(), Layer::Bottom);
    click(&mut window, mm(30, 25));
    press(&mut window, Key::Enter);
    assert_eq!(last_step(&window), Some("Route OUT"));
    let board = &project(&window).board;
    let via = board.vias.values().next().expect("the via");
    assert_eq!((via.at, via.net.as_deref()), (mm(20, 20), Some("OUT")));
    assert!(
        tracks(&window)
            .iter()
            .any(|track| track.layer == Layer::Bottom)
    );

    // Escape gives a route up, then puts the tool away.
    click(&mut window, mm(8, 10));
    press(&mut window, Key::Escape);
    assert!(!editor(&window).is_routing());
    assert_eq!(*editor(&window).tool(), BoardTool::Route(None));
    press(&mut window, Key::Escape);
    assert_eq!(*editor(&window).tool(), BoardTool::Select);
}

#[test]
fn a_layer_from_the_list_goes_on_with_the_route() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    press(&mut window, Key::X);
    click(&mut window, mm(12, 10));
    click(&mut window, mm(12, 20));
    button(&mut window, "Bottom");
    assert!(editor(&window).is_routing());
    press(&mut window, Key::Enter);
    let vias = &project(&window).board.vias;
    let places: Vec<Point> = vias.values().map(|via| via.at).collect();
    assert_eq!(places, [mm(12, 20)]);
}

#[test]
fn the_width_of_tracks_is_chosen() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    (window.get_by_role_and_label(Role::ComboBox, "Track width")).click();
    window.run();
    button(&mut window, "0.5 mm");
    assert_eq!(editor(&window).width(), Some(MM / 2));
    press(&mut window, Key::X);
    click(&mut window, mm(12, 10));
    click(&mut window, mm(12, 20));
    assert!(editor(&window).is_routing());
    press(&mut window, Key::Enter);
    assert_eq!(last_step(&window), Some("Route OUT"));
    assert!(tracks(&window).iter().any(|track| track.width == MM / 2));
}

#[test]
fn a_track_pushes_others_aside_if_that_is_chosen() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    assert!(window.query_by_label("In its way").is_none());
    button(&mut window, "Route");
    assert_eq!(editor(&window).mode(), RouteMode::Around);
    choose(&mut window, "In its way", "Push");
    assert_eq!(editor(&window).mode(), RouteMode::Push);
    click(&mut window, mm(12, 10));
    // The other track is a millimeter wide, and in the middle of this.
    click(&mut window, mm(12, 30));
    click(&mut window, mm(20, 30));
    let before = project(&window).board.tracks[&id(TRACK)].clone();
    assert_eq!(before.from, mm(5, 30));
    press(&mut window, Key::Enter);
    assert_eq!(last_step(&window), Some("Route OUT"));
    let board = &project(&window).board;
    assert_ne!(board.tracks.get(&id(TRACK)), Some(&before));
    let is_there = |track: &&Track| track.net.as_deref() == Some("OUT") && track.to == mm(20, 30);
    assert_eq!(board.tracks.values().filter(is_there).count(), 1);
    command(&mut window, Key::Z);
    assert_eq!(project(&window).board.tracks[&id(TRACK)], before);

    choose(&mut window, "In its way", "Stop");
    click(&mut window, mm(12, 10));
    click(&mut window, mm(12, 30));
    assert!(!window.state().message().is_empty());
}

#[test]
fn a_track_is_dragged_with_those_beside_it() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    let led = |from, to| {
        Object::Track(Track {
            from,
            to,
            width: MM / 4,
            layer: Layer::Top,
            net: Some("OUT".into()),
        })
    };
    add(&mut window, 20, led(mm(12, 10), mm(12, 16)));
    add(&mut window, 21, led(mm(12, 16), mm(16, 20)));
    add(&mut window, 22, led(mm(16, 20), mm(32, 20)));
    add(&mut window, 23, led(mm(32, 20), mm(32, 10)));
    let (from, to) = (screen(&window, mm(24, 20)), screen(&window, mm(24, 23)));
    drag(&mut window, from, to);
    assert_eq!(last_step(&window), Some("Move track OUT"));
    let tracks = &project(&window).board.tracks;
    let ends = |number: u128| {
        let track = &tracks[&id(number)];
        (track.from, track.to)
    };
    assert_eq!(ends(20), (mm(12, 10), mm(12, 16)));
    assert_eq!(ends(21), (mm(12, 16), mm(19, 23)));
    assert_eq!(ends(22), (mm(19, 23), mm(32, 23)));
    assert_eq!(ends(23), (mm(32, 23), mm(32, 10)));

    // Nothing can be on the edge of the board.
    execute(&mut window, Command::Remove(id(TRACK)));
    add(&mut window, 24, led(mm(5, 30), mm(35, 30)));
    press(&mut window, Key::X);
    choose(&mut window, "In its way", "Push");
    press(&mut window, Key::Escape);
    let (from, to) = (screen(&window, mm(10, 30)), screen(&window, mm(10, 40)));
    drag(&mut window, from, to);
    assert!(!window.state().message().is_empty());
    assert_eq!(project(&window).board.tracks[&id(24)].from, mm(5, 30));
}

#[test]
fn vias_and_areas_are_drawn_on_the_board() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    button(&mut window, "Add via");
    click(&mut window, mm(20, 20));
    assert_eq!(last_step(&window), Some("Place via OUT"));
    assert_eq!(selected(&window).len(), 1);
    // A zone, which is then in hand.
    window
        .get_by_role_and_label(Role::ComboBox, "Draw as")
        .click();
    window.run();
    button(&mut window, "Zone");
    button(&mut window, "Box");
    click(&mut window, mm(4, 15));
    click(&mut window, mm(15, 25));
    assert_eq!(last_step(&window), Some("Draw zone OUT"));
    let board = &project(&window).board;
    let new = board.zones.iter().find(|(known, _)| **known != id(ZONE));
    let (new, zone) = new.expect("the new zone");
    assert_eq!(zone.layers, BTreeSet::from([Layer::Top]));
    assert_eq!(selected(&window), [BoardItem::Object(*new)]);
    // Lines have no inside to fill.
    let line = window.get_by_role_and_label(Role::Button, "Line");
    assert!(line.accesskit_node().is_disabled());
}

#[test]
fn a_figure_is_drawn_by_dragging() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    press(&mut window, Key::L);
    let (from, to) = (screen(&window, mm(5, 20)), screen(&window, mm(15, 20)));
    drag(&mut window, from, to);
    assert_eq!(last_step(&window), Some("Draw line"));
    let drawings = &project(&window).board.drawings;
    let drawing = drawings.values().next().expect("the line");
    assert_eq!(drawing.plane, Plane::Ink(Side::Top));
}

/// The only dimension on the board.
fn dimension(window: &Window) -> &Dimension {
    let dimensions = &project(window).board.dimensions;
    assert_eq!(dimensions.len(), 1);
    dimensions.values().next().unwrap()
}

/// Chooses one of the entries of a list of the panel.
fn choose(window: &mut Window, field: &str, choice: &str) {
    (window.get_by_role_and_label(Role::ComboBox, field)).click();
    window.run();
    // The list of layers has the same names, which are no buttons.
    let choices = window.get_all_by_role_and_label(Role::Button, choice);
    choices.last().unwrap().click();
    window.run();
}

#[test]
fn the_size_of_the_board_is_written_on_it() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    press(&mut window, Key::D);
    for point in [mm(0, 0), mm(40, 0), mm(20, 4)] {
        click(&mut window, point);
    }
    assert_eq!(last_step(&window), Some("Add dimension"));
    let own = dimension(&window);
    assert_eq!(
        (own.measure, own.plane, own.away),
        (Measure::Level, Plane::Note, 4 * MM)
    );
    assert_eq!(own.text(), "40");

    // Its line is what is clicked, and the panel has its values.
    press(&mut window, Key::Escape);
    click(&mut window, mm(8, 4));
    assert!(shows(&window, "Dimension"));
    retype(&mut window, "Letter size", "2");
    press(&mut window, Key::Enter);
    choose(&mut window, "Layer", "Print, top");
    let own = dimension(&window);
    assert_eq!((own.size, own.plane), (2 * MM, Plane::Ink(Side::Top)));
    choose(&mut window, "Measures", "Direct");
    assert_eq!(dimension(&window).measure, Measure::Direct);
}

#[test]
fn it_is_chosen_what_a_dimension_measures() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    assert!(window.query_by_label("Measure as").is_none());
    button(&mut window, "Dimension");
    choose(&mut window, "Measure as", "Vertical");
    button(&mut window, "Printed");
    for point in [mm(0, 0), mm(40, 40), mm(-4, 20)] {
        click(&mut window, point);
    }
    let own = dimension(&window);
    assert_eq!(
        (own.measure, own.plane),
        (Measure::Upright, Plane::Ink(Side::Top))
    );
    // The next ones are like it.
    press(&mut window, Key::Escape);
    press(&mut window, Key::D);
    let tool = editor(&window).tool();
    assert!(
        matches!(
            tool,
            BoardTool::Measure {
                measure: Measure::Upright,
                is_ink: true,
                ..
            }
        ),
        "{tool:?}"
    );
}

/// Puts a track that is too narrow on the back.
fn put_narrow_track(window: &mut Window) {
    let track = Track {
        from: mm(5, 20),
        to: mm(8, 20),
        width: MM / 20,
        layer: Layer::Bottom,
        net: Some("OUT".into()),
    };
    let command = Command::Add(id(9), Object::Track(track));
    let editor = window.state_mut().editor_mut().unwrap();
    editor.execute("Narrow", vec![command]).unwrap();
    window.run();
}

const NARROW: &str = "Too narrow: track (OUT), 0.05mm of 0.15mm";
const OPEN: &str = "Not connected: R1.1 (IN) and R2.1 (IN)";

#[test]
fn the_check_of_the_board_lists_problems_and_goes_there() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    put_narrow_track(&mut window);
    assert!(!shows(&window, "Problems"));
    button(&mut window, "Check");
    assert!(shows(&window, OPEN));
    button(&mut window, NARROW);
    assert_eq!(selected(&window), [item(9)]);
    assert_eq!(editor(&window).layer(), Layer::Bottom);
    // It is in the middle, and large enough to be seen.
    let ends = [mm(5, 20), mm(8, 20)].map(|end| screen(&window, end));
    assert!(ends[1].x - ends[0].x > 50.0, "{ends:?}");
    let canvas = window.get_by_label("Board drawing").rect();
    let middle = ends[0] + (ends[1] - ends[0]) / 2.0;
    assert!((middle - canvas.center()).length() < 2.0, "{middle:?}");
}

#[test]
fn the_problems_follow_the_board() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    button(&mut window, "Check");
    assert!(!shows(&window, NARROW));
    put_narrow_track(&mut window);
    assert!(shows(&window, NARROW));
    command(&mut window, Key::Z);
    assert!(!shows(&window, NARROW));
    // Those of the sheet are others.
    button(&mut window, "Show schematic");
    assert!(!shows(&window, "Problems"));
}

#[test]
fn problems_of_one_kind_are_listed() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    put_narrow_track(&mut window);
    button(&mut window, "Check");
    (window.get_by_role_and_label(Role::ComboBox, "Kind")).click();
    window.run();
    button(&mut window, "Width (1)");
    assert!(shows(&window, NARROW));
    assert!(!shows(&window, OPEN));
    // Without any of that kind all of them are listed again.
    command(&mut window, Key::Z);
    assert!(shows(&window, OPEN));
}

#[test]
fn a_problem_that_is_fine_is_listed_apart() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    put_narrow_track(&mut window);
    button(&mut window, "Check");
    let all = open_problems(&window);
    let can_accept = |window: &Window| window.query_by_label("Accept").is_some();
    assert!(!can_accept(&window), "none is looked at yet");
    button(&mut window, NARROW);
    retype(&mut window, "Reason", "A fuse");
    button(&mut window, "Accept");
    assert_eq!(last_step(&window), Some("Accept a problem"));
    let exceptions = &project(&window).board.exceptions;
    let exception = exceptions.values().next().unwrap();
    assert_eq!((&*exception.rule, &*exception.note), ("width", "A fuse"));
    assert_eq!(open_problems(&window), all - 1);
    // It is still looked at, now as what is fine.
    assert!(shows(&window, "Accepted (1)") && shows(&window, "A fuse"));
    assert!(!can_accept(&window));

    button(&mut window, "Look at it again");
    assert_eq!(open_problems(&window), all);
    assert!(project(&window).board.exceptions.is_empty());
    command(&mut window, Key::Z);
    assert_eq!(open_problems(&window), all - 1);
    // Without the track there is nothing to be fine.
    let track = Command::Remove(id(9));
    let editor = window.state_mut().editor_mut().unwrap();
    editor.execute("Remove it", vec![track]).unwrap();
    window.run();
    button(&mut window, "Exceptions not needed (1)");
    assert!(shows(&window, NARROW));
    button(&mut window, "Remove them");
    assert!(project(&window).board.exceptions.is_empty());
    assert!(!shows(&window, "Exceptions not needed (1)"));
}

#[test]
fn a_kind_of_problem_can_be_less_bad_or_left_out() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    put_narrow_track(&mut window);
    button(&mut window, "Check");
    let all = open_problems(&window);
    let choose = |window: &mut Window, level: &str| {
        (window.get_by_role_and_label(Role::ComboBox, "Severity of this kind")).click();
        window.run();
        button(window, level);
    };
    button(&mut window, NARROW);
    choose(&mut window, "Warning");
    let level = |window: &Window| project(window).board.rules.levels.get("width").copied();
    assert_eq!(level(&window), Some(Some(Level::Warning)));
    assert_eq!(open_problems(&window), all);
    // What it is anyway is not said.
    choose(&mut window, "Error");
    assert_eq!(level(&window), None);
    choose(&mut window, "Off");
    assert_eq!(level(&window), Some(None));
    assert_eq!(open_problems(&window), all - 1);
    assert!(!shows(&window, NARROW));
    button(&mut window, "Changed severities (1)");
    assert!(shows(&window, "Width"));
    button(&mut window, "Set back");
    assert_eq!(level(&window), None);
    assert!(shows(&window, NARROW));
    assert_eq!(last_step(&window), Some("Change a severity"));
}

/// How many problems of the board have to be looked at, as the list says.
fn open_problems(window: &Window) -> usize {
    let title = window.get_by_label_contains("Problems (");
    let label = title.accesskit_node().label().unwrap();
    let count = label.trim_start_matches("Problems (").trim_end_matches(')');
    count.parse().unwrap()
}

#[test]
fn a_problem_ends_a_route_that_is_begun() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    put_narrow_track(&mut window);
    button(&mut window, "Check");
    press(&mut window, Key::X);
    click(&mut window, mm(12, 10));
    assert!(editor(&window).is_routing());
    button(&mut window, NARROW);
    assert!(!editor(&window).is_routing());
    assert_eq!(last_step(&window), Some("Narrow"));
    assert_eq!(selected(&window), [item(9)]);
}

#[test]
fn the_board_is_set_up() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    button(&mut window, "Board setup…");
    retype(&mut window, "Copper layers", "four");
    button(&mut window, "OK");
    assert!(shows(&window, "four: a board has 2 to 32 layers of copper"));
    retype(&mut window, "Copper layers", "4");
    retype(&mut window, "Between holes", "0.4");
    // What was typed stays while others are looked at.
    button(&mut window, "All other nets");
    retype(&mut window, "Track width", "0.3");
    retype(&mut window, "Gap in pairs", "0.15");
    button(&mut window, "Layers and limits");
    button(&mut window, "OK");
    assert!(!is_dialog_open(&window));
    let board = &project(&window).board;
    assert_eq!(board.layers, 4);
    assert_eq!(board.rules.limits.hole_gap, 400_000);
    let defaults = board.rules.defaults;
    assert_eq!(defaults.width, 300_000);
    assert_eq!(
        (defaults.pair_width, defaults.pair_gap),
        (None, Some(150_000))
    );
    assert_eq!(last_step(&window), Some("Set up the board"));
    button(&mut window, "Inner 1");
    assert_eq!(editor(&window).layer(), Layer::Inner(1));
    // All of it is one step.
    command(&mut window, Key::Z);
    assert_eq!(project(&window).board.layers, 2);
    assert_eq!(project(&window).board.rules, Rules::default());
}

#[test]
fn it_is_said_how_the_board_is_made() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    button(&mut window, "Board setup…");
    button(&mut window, "Making");
    retype(&mut window, "Thickness of the board", "0");
    button(&mut window, "OK");
    assert!(is_dialog_open(&window));
    retype(&mut window, "Thickness of the board", "0.8");
    retype(&mut window, "Paste inside of pads", "0.05");
    button(&mut window, "No mask on vias");
    button(&mut window, "OK");
    assert!(!is_dialog_open(&window));
    let making = Making {
        thickness: 800_000,
        paste: 50_000,
        open_vias: true,
        ..Making::default()
    };
    assert_eq!(project(&window).board.rules.making, making);
}

#[test]
fn tracks_can_get_wider_at_pads() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    let track = Track {
        from: mm(8, 10),
        to: mm(8, 14),
        width: MM / 4,
        layer: Layer::Top,
        net: Some("IN".into()),
    };
    add(&mut window, 30, Object::Track(track));
    button(&mut window, "Board setup…");
    button(&mut window, "Making");
    button(&mut window, "Teardrops at pads");
    button(&mut window, "Teardrops at vias");
    retype(&mut window, "Teardrop length (%)", "0");
    button(&mut window, "OK");
    assert!(shows(
        &window,
        "Teardrop length (%): a number from 1 to 400"
    ));
    retype(&mut window, "Teardrop length (%)", "80");
    retype(&mut window, "Teardrop width (%)", "75");
    button(&mut window, "OK");
    assert!(!is_dialog_open(&window));
    let teardrops = Teardrops {
        pads: true,
        vias: true,
        length: 80,
        width: 75,
    };
    assert_eq!(project(&window).board.rules.making.teardrops, teardrops);
    assert_eq!(editor(&window).scene().metal.drops.len(), 1);
}

#[test]
fn classes_of_nets_are_added_and_removed() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    button(&mut window, "Board setup…");
    button(&mut window, "New class");
    retype(&mut window, "Name", "Power");
    window.get_by_label("Nets").focus();
    window.run();
    window.get_by_label("Nets").type_text("OUT\n VCC* \n\n");
    window.run();
    retype(&mut window, "Via size", "0.2");
    button(&mut window, "OK");
    assert!(shows(&window, "narrower than the copper around it"));
    retype(&mut window, "Via size", "0.8");
    retype(&mut window, "Clearance", "0.35");
    button(&mut window, "New class");
    retype(&mut window, "Name", "Power");
    button(&mut window, "OK");
    assert!(shows(&window, "There is a class Power already"));
    button(&mut window, "Remove class");
    button(&mut window, "OK");
    assert!(!is_dialog_open(&window));
    let class = NetClass {
        name: "Power".into(),
        nets: vec!["OUT".into(), "VCC*".into()],
        sizes: Sizes {
            clearance: 350_000,
            via: 800_000,
            ..Sizes::default()
        },
    };
    assert_eq!(project(&window).board.rules.classes, [class]);

    button(&mut window, "Board setup…");
    button(&mut window, "Power");
    button(&mut window, "Remove class");
    press(&mut window, Key::Escape);
    assert!(!is_dialog_open(&window));
    assert_eq!(project(&window).board.rules.classes.len(), 1);
}

#[test]
fn rules_for_some_of_the_copper_are_written() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    button(&mut window, "Board setup…");
    button(&mut window, "New rule");
    retype(&mut window, "Name", "mains");
    button(&mut window, "Track (For)");
    button(&mut window, "Via (For)");
    retype(&mut window, "Nets (For)", "HV*, !HV_GND,");
    retype(&mut window, "Classes (Against)", "!Power");
    retype(&mut window, "Areas (For)", "left side");
    button(&mut window, "Layer Top");
    retype(&mut window, "Clearance (Least)", "1.5");
    retype(&mut window, "Track width (Least)", "0.4");
    retype(&mut window, "Track width (Most)", "0.2");
    button(&mut window, "OK");
    let message = "Track width: the least, the usual and the most have to go up";
    assert!(shows(&window, message));
    retype(&mut window, "Track width (Most)", "0.5mm");
    button(&mut window, "OK");
    assert!(!is_dialog_open(&window));
    let words = |words: &[&str]| words.iter().map(|word| word.to_string()).collect();
    let mut expected = CustomRule {
        name: "mains".into(),
        one: Which {
            kinds: [Kind::Track, Kind::Via].into(),
            nets: words(&["HV*", "!HV_GND"]),
            areas: words(&["left side"]),
            ..Which::default()
        },
        other: Which {
            classes: words(&["!Power"]),
            ..Which::default()
        },
        layers: [Layer::Top].into(),
        ..CustomRule::default()
    };
    expected.set(Quantity::Clearance, Span::from(1_500_000));
    let width = Span {
        least: Some(400_000),
        usual: None,
        most: Some(500_000),
    };
    expected.set(Quantity::Width, width);
    assert_eq!(project(&window).board.rules.custom, [expected]);
}

#[test]
fn rules_for_pairs_and_lengths_are_written() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    button(&mut window, "Board setup…");
    button(&mut window, "New rule");
    retype(&mut window, "Name", "usb");
    retype(&mut window, "Pairs (For)", "USB*");
    retype(&mut window, "Gap in pairs (Usual)", "0.15");
    retype(&mut window, "Pair not side by side (Most)", "5");
    retype(&mut window, "Length of net (Most)", "40");
    retype(&mut window, "Difference in pair (Most)", "0.1");
    button(&mut window, "OK");
    assert!(!is_dialog_open(&window));
    let rules = &project(&window).board.rules.custom;
    assert_eq!(rules[0].one.pairs, ["USB*"]);
    let most = |quantity| rules[0].values[&quantity].most;
    assert_eq!(rules[0].values[&Quantity::PairGap].usual, Some(150_000));
    assert_eq!(most(Quantity::Uncoupled), Some(5_000_000));
    assert_eq!(most(Quantity::Length), Some(40_000_000));
    assert_eq!(most(Quantity::Skew), Some(100_000));
}

#[test]
fn rules_are_put_in_order_and_removed() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    button(&mut window, "Board setup…");
    for name in ["first", "second", "third"] {
        button(&mut window, "New rule");
        retype(&mut window, "Name", name);
        // It has to say something.
        button(&mut window, "OK");
        assert!(shows(&window, "A rule needs a length"));
        retype(&mut window, "Hole size (Usual)", "0.3");
    }
    button(&mut window, "Move up");
    button(&mut window, "Move up");
    assert!((window.get_by_label("Move up").accesskit_node()).is_disabled());
    button(&mut window, "second");
    assert!((window.get_by_label("Move down").accesskit_node()).is_disabled());
    button(&mut window, "first");
    button(&mut window, "Move down");
    button(&mut window, "second");
    button(&mut window, "Remove rule");
    button(&mut window, "OK");
    let custom = &project(&window).board.rules.custom;
    let names: Vec<&str> = custom.iter().map(|rule| &*rule.name).collect();
    assert_eq!(names, ["third", "first"]);
}

#[test]
fn a_keepout_that_bars_nothing_is_an_area_for_rules() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    let keepout = Keepout {
        contour: Contour::rectangle(mm(5, 20), mm(15, 30)),
        layers: [Layer::Top].into(),
        barred: [Barred::Tracks].into(),
        ..Keepout::default()
    };
    add(&mut window, 7, Object::Keepout(keepout));
    click(&mut window, mm(5, 25));
    assert_eq!(selected(&window), [item(7)]);
    assert!(shows(&window, "Keepout"));
    // Without a name it is good for nothing.
    button(&mut window, "No tracks");
    assert!(shows(&window, "It has to bar something or have a name"));
    retype(&mut window, "Name", "fine pitch");
    press(&mut window, Key::Enter);
    button(&mut window, "No tracks");
    let area = &project(&window).board.keepouts[&id(7)];
    assert_eq!((&*area.name, area.barred.len()), ("fine pitch", 0));
    assert!(shows(&window, "Area fine pitch"));
}

#[test]
fn it_is_shown_which_rules_count_for_what_is_selected() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    let track = |y, net: &str| Track {
        from: mm(5, y),
        to: mm(35, y),
        width: 200_000,
        layer: Layer::Top,
        net: Some(net.into()),
    };
    add(&mut window, 7, Object::Track(track(25, "HV")));
    add(&mut window, 8, Object::Track(track(28, "LV")));
    let mut rule = CustomRule {
        name: "mains".into(),
        ..CustomRule::default()
    };
    rule.one.nets.push("HV".into());
    rule.set(Quantity::Clearance, Span::from(3 * MM));
    let width = Span {
        least: Some(100_000),
        usual: Some(200_000),
        most: Some(1_000_000),
    };
    rule.set(Quantity::Width, width);
    let mut rules = Rules::default();
    rules.custom.push(rule);
    execute(&mut window, Command::SetRules(rules));
    click(&mut window, mm(20, 25));
    button(&mut window, "Rules that count");
    assert!(shows(&window, "0.1mm to 1mm, usually 0.2mm"));
    assert!(shows(&window, "At least 3mm"));
    assert!(shows(&window, "Rule mains"));
    // From copper to the edge.
    assert!(shows(&window, "Limit of the board"));
    let (from, to) = (screen(&window, mm(3, 24)), screen(&window, mm(37, 29)));
    drag(&mut window, from, to);
    assert_eq!(selected(&window), [item(7), item(8)]);
    assert!(shows(&window, "At least 3mm, it is 2.8mm"));
}

#[test]
fn a_layer_in_use_stays() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    let track = Track {
        from: mm(5, 20),
        to: mm(8, 20),
        width: MM,
        layer: Layer::Inner(2),
        net: None,
    };
    let commands = vec![
        Command::SetLayers(6),
        Command::Add(id(9), Object::Track(track)),
    ];
    let editor = window.state_mut().editor_mut().unwrap();
    editor.execute("Use a layer", commands).unwrap();
    window.run();
    button(&mut window, "Board setup…");
    retype(&mut window, "Copper layers", "2");
    button(&mut window, "OK");
    assert!(shows(&window, "Something is still on Inner 2"));
    retype(&mut window, "Copper layers", "4");
    button(&mut window, "OK");
    assert_eq!(project(&window).board.layers, 4);
}

/// The same as the design, with two symbols of which its parts are.
fn linked(dir: &TempDir) -> (Window, [Id; 2]) {
    let mut window = design(dir);
    let editor = window.state_mut().editor_mut().unwrap();
    let place = |editor: &mut Editor, x| {
        let at = Point { x: x * GRID, y: 0 };
        editor.place_symbol("std/Passive/R", at, 0, false).unwrap()
    };
    let symbols = [place(editor, 0), place(editor, 10)];
    let lower = |x| Point {
        x: x * GRID,
        y: 3 * GRID,
    };
    editor.add_wire(lower(0), lower(10)).unwrap();
    editor
        .add_label("OUT", LabelKind::Signal, lower(5))
        .unwrap();
    let project = editor.project();
    let commands = [(ONE, symbols[0]), (TWO, symbols[1])].map(|(number, symbol)| {
        let part = Part {
            symbol: Some(symbol),
            ..project.board.parts[&id(number)].clone()
        };
        Command::Replace(id(number), Object::Part(part))
    });
    editor.execute("Link", commands.to_vec()).unwrap();
    window.run();
    (window, symbols)
}

/// What the symbols are called, and their values.
fn symbols_say(window: &Window, symbols: [Id; 2]) -> [(String, String); 2] {
    let known = &project(window).schematic.symbols;
    symbols.map(|id| (known[&id].reference.clone(), known[&id].value.clone()))
}

#[test]
fn reference_and_value_of_a_part_go_back_to_the_sheet() {
    let dir = TempDir::new();
    let (mut window, symbols) = linked(&dir);
    command(&mut window, Key::B);
    select(&mut window, &[ONE]);
    retype(&mut window, "Reference", "R40");
    press(&mut window, Key::Enter);
    retype(&mut window, "Value", "4k7");
    press(&mut window, Key::Enter);
    assert_eq!(part(&window, ONE).reference, "R40");
    let first = symbols_say(&window, symbols)[0].clone();
    assert_eq!(first, ("R40".to_string(), "4k7".to_string()));
    assert!(shows(&window, "Rename R1 to R40"));
    assert!(shows(&window, "Change value of R40"));

    // Without a reference nothing is changed.
    retype(&mut window, "Reference", " ");
    press(&mut window, Key::Enter);
    assert!(shows(&window, "A part needs a reference"));
    assert_eq!(part(&window, ONE).reference, "R40");
    press(&mut window, Key::Escape);
    // Moving it leaves the sheet as it is.
    let before = project(&window).schematic.clone();
    select(&mut window, &[TWO]);
    retype(&mut window, "X", "25");
    press(&mut window, Key::Enter);
    assert_eq!(part(&window, TWO).at.x, 25 * MM);
    assert_eq!(project(&window).schematic, before);
}

#[test]
fn pins_change_places_on_the_board_and_on_the_sheet() {
    let dir = TempDir::new();
    let (mut window, [first, _]) = linked(&dir);
    command(&mut window, Key::B);
    let before = project(&window).clone();
    press(&mut window, Key::S);
    assert_eq!(*editor(&window).tool(), BoardTool::Swap(None));
    click(&mut window, mm(8, 10));
    point_at(&mut window, mm(12, 10));
    if let Ok(folder) = std::env::var("NOVA_PICTURES") {
        let picture = window.render().unwrap();
        picture.save(format!("{folder}/swap.png")).unwrap();
    }
    click(&mut window, mm(12, 10));
    assert_eq!(last_step(&window), Some("Swap pins 1 and 2 of R1"));
    let nets = |window: &Window| part(window, ONE).nets.values().cloned().collect::<Vec<_>>();
    assert_eq!(nets(&window), ["OUT", "IN"]);
    let swaps = &project(&window).schematic.symbols[&first].swaps;
    assert_eq!(swaps.to_string(), "1 2");

    // Of a part that no symbol stands for, nothing can.
    let alone = Part {
        symbol: None,
        ..part(&window, TWO).clone()
    };
    let link = Command::Replace(id(TWO), Object::Part(alone));
    execute(&mut window, link);
    click(&mut window, mm(8, 10));
    click(&mut window, mm(28, 10));
    assert!(shows(&window, "R2 stands for no symbol on a sheet"));
    assert_eq!(nets(&window), ["OUT", "IN"]);

    command(&mut window, Key::Z);
    command(&mut window, Key::Z);
    assert_eq!(project(&window).schematic, before.schematic);
    assert_eq!(project(&window).board, before.board);
}

#[test]
fn parts_are_numbered_by_their_place_and_symbols_with_them() {
    let dir = TempDir::new();
    let (mut window, symbols) = linked(&dir);
    command(&mut window, Key::B);
    let editor = window.state_mut().editor_mut().unwrap();
    let mut swapped = editor.project().board.parts[&id(ONE)].clone();
    swapped.at = mm(35, 10);
    execute(
        &mut window,
        Command::Replace(id(ONE), Object::Part(swapped)),
    );

    let ask = |window: &mut Window| {
        window.get_by_label("Design").click();
        window.run();
        button(window, "Number parts by place…");
    };
    ask(&mut window);
    assert!(shows(&window, "2 parts get another reference"));
    assert!(shows(&window, "R1 becomes R2"));
    if let Ok(folder) = std::env::var("NOVA_PICTURES") {
        let picture = window.render().unwrap();
        picture.save(format!("{folder}/numbering.png")).unwrap();
    }
    retype(&mut window, "Front begins at", "x");
    assert!(shows(&window, "x: not a whole number"));
    retype(&mut window, "Front begins at", "11");
    button(&mut window, "Number");
    assert!(!is_dialog_open(&window));
    let references = [ONE, TWO].map(|number| part(&window, number).reference.clone());
    assert_eq!(references, ["R12", "R11"]);
    let symbols = symbols_say(&window, symbols).map(|(reference, _)| reference);
    assert_eq!(symbols, ["R12", "R11"]);
    command(&mut window, Key::Z);
    assert_eq!(part(&window, ONE).reference, "R1");
}

fn on_sheet(window: &Window) -> Vec<Id> {
    let editor = window.state().editor().unwrap();
    editor.selection().iter().copied().collect()
}

#[test]
fn what_is_selected_is_selected_on_the_other_side_too() {
    let dir = TempDir::new();
    let (mut window, [first, second]) = linked(&dir);
    window.state_mut().editor_mut().unwrap().select([first]);
    window.run();
    command(&mut window, Key::B);
    assert_eq!(selected(&window), [item(ONE)]);
    click(&mut window, mm(30, 10));
    assert_eq!(selected(&window), [item(TWO)]);
    command(&mut window, Key::B);
    assert_eq!(on_sheet(&window), [second]);
    // Something that only one side has changes nothing on the other.
    command(&mut window, Key::B);
    click(&mut window, mm(20, 30));
    assert_eq!(selected(&window), [item(TRACK)]);
    command(&mut window, Key::B);
    assert!(on_sheet(&window).is_empty());
    command(&mut window, Key::B);
    assert_eq!(selected(&window), [item(TRACK)]);
}

#[test]
fn what_is_out_of_sight_on_the_other_side_is_gone_to() {
    let dir = TempDir::new();
    let (mut window, [first, _]) = linked(&dir);
    button(&mut window, "Show board");
    for _ in 0..12 {
        command(&mut window, Key::Plus);
    }
    let canvas = window.get_by_label("Board drawing").rect();
    assert!(!canvas.contains(screen(&window, mm(10, 10))));
    command(&mut window, Key::B);
    window.state_mut().editor_mut().unwrap().select([first]);
    window.run();
    command(&mut window, Key::B);
    assert!(canvas.contains(screen(&window, mm(10, 10))));
}

#[test]
fn a_net_is_highlighted_on_both_sides() {
    let dir = TempDir::new();
    let (mut window, _) = linked(&dir);
    window
        .state_mut()
        .editor_mut()
        .unwrap()
        .highlight_net("OUT");
    window.run();
    command(&mut window, Key::B);
    assert_eq!(editor(&window).highlight(), Some("OUT"));
    press(&mut window, Key::Escape);
    assert_eq!(editor(&window).highlight(), None);
    // The key takes what is under the pointer.
    let pad = screen(&window, mm(12, 10));
    window.hover_at(pad);
    window.run();
    press(&mut window, Key::Backtick);
    assert_eq!(editor(&window).highlight(), Some("OUT"));
    assert_eq!(*editor(&window).tool(), BoardTool::Select);
    command(&mut window, Key::B);
    let on_sheet = window.state().editor().unwrap().highlight();
    assert_eq!(on_sheet.unwrap().net().name, "OUT");
}

#[test]
fn a_net_gets_its_class_on_the_sheet_or_on_the_board() {
    let dir = TempDir::new();
    let (mut window, _) = linked(&dir);
    let class = |window: &Window, net: &str| {
        let rules = &project(window).board.rules;
        rules.class_of(net).map(|class| class.name.clone())
    };
    let sheet = window.state_mut().editor_mut().unwrap();
    sheet.highlight_net("OUT");
    window.run();
    button(&mut window, "Net class: Usual sizes");
    assert!(shows(&window, "Net class of OUT"));
    radio(&mut window, "New class");
    answer(&mut window, "OK");
    assert!(shows(&window, "A class needs a name"));
    retype(&mut window, "New class", "fast");
    answer(&mut window, "OK");
    assert!(!is_dialog_open(&window));
    assert_eq!(class(&window, "OUT").as_deref(), Some("fast"));
    assert!(shows(&window, "Net class: fast"));

    // On the board it is the net under the pointer.
    button(&mut window, "Show board");
    let pad = screen(&window, mm(8, 10));
    right_click_at(&mut window, pad);
    button(&mut window, "Net class…");
    assert!(shows(&window, "Net class of IN"));
    radio(&mut window, "fast");
    press(&mut window, Key::Enter);
    assert_eq!(class(&window, "IN").as_deref(), Some("fast"));
    assert_eq!(project(&window).board.rules.classes.len(), 1);
    let free = screen(&window, mm(1, 1));
    right_click_at(&mut window, free);
    button(&mut window, "Net class…");
    assert!(!is_dialog_open(&window));
    assert!(shows(&window, "There is no net here"));
}

#[test]
fn a_net_can_stay_in_a_class_that_has_a_pattern_for_it() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    let mut rules = project(&window).board.rules.clone();
    rules.set_class("I*", Some("inputs"));
    execute(&mut window, Command::SetRules(rules));
    let pad = screen(&window, mm(8, 10));
    right_click_at(&mut window, pad);
    button(&mut window, "Net class…");
    radio(&mut window, "Usual sizes");
    answer(&mut window, "OK");
    let still = "IN is still in the class inputs, which has a pattern for its name";
    assert!(shows(&window, still));
}

#[test]
fn a_tool_highlights_nets_of_the_board() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    button(&mut window, "Highlight");
    click(&mut window, mm(8, 10));
    assert_eq!(editor(&window).highlight(), Some("IN"));
    // The schematic has no such net, which is no reason to forget it.
    command(&mut window, Key::B);
    command(&mut window, Key::B);
    assert_eq!(editor(&window).highlight(), Some("IN"));
}

#[test]
fn parts_and_nets_of_the_board_are_found() {
    let dir = TempDir::new();
    let (mut window, symbols) = linked(&dir);
    let sheet = window.state_mut().editor_mut().unwrap();
    sheet.set_values([symbols[1]], "4k7").unwrap();
    button(&mut window, "Show board");
    command(&mut window, Key::F);
    retype(&mut window, "Look for", "4k7");
    press(&mut window, Key::Enter);
    assert_eq!(selected(&window), [item(TWO)]);
    retype(&mut window, "Look for", "out");
    window.get_by_label_contains("OUT  ").click();
    window.run();
    assert_eq!(editor(&window).highlight(), Some("OUT"));
}

#[test]
fn a_locked_part_cannot_be_dragged_away() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    click(&mut window, mm(10, 10));
    press(&mut window, Key::K);
    assert_eq!(last_step(&window), Some("Lock R1"));
    let (from, to) = (screen(&window, mm(10, 10)), screen(&window, mm(15, 14)));
    drag(&mut window, from, to);
    assert_eq!(part(&window, ONE).at, mm(10, 10));
    assert!(shows(&window, "This part is locked"));
    press(&mut window, Key::R);
    assert_eq!(last_step(&window), Some("Lock R1"));

    window
        .get_by_role_and_label(Role::CheckBox, "Locked")
        .click();
    window.run();
    assert!(!part(&window, ONE).locked);
    drag(&mut window, from, to);
    assert_ne!(part(&window, ONE).at, mm(10, 10));
}

#[test]
fn what_is_copied_is_pasted_on_the_board() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    click(&mut window, mm(10, 10));
    window.event(Event::Copy);
    window.run();
    let at = screen(&window, mm(20, 20));
    window.hover_at(at);
    window.event(Event::Paste("from the system".into()));
    window.run();
    assert_eq!(last_step(&window), Some("Paste R3"));
    let [BoardItem::Object(copy)] = selected(&window)[..] else {
        panic!("the copy is selected");
    };
    // Its left pad begins at the pointer.
    let part = &project(&window).board.parts[&copy];
    let away = part.at.x - (mm(20, 20).x + 5 * MM / 2);
    assert!(away.abs() <= editor(&window).grid(), "{away}");

    command(&mut window, Key::D);
    assert_eq!(last_step(&window), Some("Duplicate R4"));
    window.event(Event::Cut);
    window.run();
    assert_eq!(last_step(&window), Some("Cut R4"));
    assert_eq!(project(&window).board.parts.len(), 3);
    // Nothing of it was done to the sheet.
    assert!(project(&window).schematic.symbols.is_empty());

    click(&mut window, mm(10, 10));
    press(&mut window, Key::K);
    window.event(Event::Cut);
    window.run();
    assert_eq!(last_step(&window), Some("Lock R1"));
    assert!(shows(&window, "This part is locked"));

    // The menu pastes where it was opened.
    let at = screen(&window, mm(5, 20));
    right_click_at(&mut window, at);
    window.get_by_label_contains("Paste Ctrl+V").click();
    window.run();
    assert_eq!(last_step(&window), Some("Paste R4"));
    let [BoardItem::Object(copy)] = selected(&window)[..] else {
        panic!("the copy is selected");
    };
    let left = project(&window).board.parts[&copy].at.x - 5 * MM / 2;
    assert!((left - 5 * MM).abs() <= editor(&window).grid(), "{left}");
}

#[test]
fn the_right_button_opens_a_menu_on_the_board() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    let at = screen(&window, mm(10, 10));
    right_click_at(&mut window, at);
    assert_eq!(selected(&window), [item(ONE)]);
    window
        .get_by_role_and_label(Role::Button, "Select alike")
        .click();
    window.run();
    window.get_by_label("Same footprint").click();
    window.run();
    assert_eq!(selected(&window), [item(ONE), item(TWO)]);
    right_click_at(&mut window, at);
    window.get_by_label_contains("Lock or unlock").click();
    window.run();
    assert_eq!(last_step(&window), Some("Lock 2 parts"));
    // The net under the pointer is known, though that is on the menu.
    click(&mut window, mm(10, 10));
    let at = screen(&window, mm(12, 10));
    right_click_at(&mut window, at);
    window.get_by_label_contains("Highlight net").click();
    window.run();
    assert_eq!(editor(&window).highlight(), Some("OUT"));

    right_click_at(&mut window, at);
    window.get_by_label("Edit footprint…").click();
    window.run();
    let page = window.state().footprint_editor().expect("a footprint");
    assert_eq!(page.footprint().name, "CHIP");
    let at = screen(&window, mm(2, 0));
    right_click_at(&mut window, at);
    window.get_by_label_contains("Duplicate").click();
    window.run();
    let page = window.state().footprint_editor().unwrap();
    assert_eq!(page.footprint().lands.len(), 3);
}

#[test]
fn a_distance_on_the_board_goes_from_pad_to_pad() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    button(&mut window, "Measure");
    for pad in [mm(12, 10), mm(28, 10)] {
        let near = screen(&window, pad) + Vec2::new(2.0, 1.0);
        click_at(&mut window, near);
    }
    assert!(shows(&window, "16 mm, x 16 mm, y 0 mm, 0\u{b0}"));
    assert!(selected(&window).is_empty());
    button(&mut window, "Select");
    click(&mut window, mm(10, 10));
    assert_eq!(selected(&window), [item(ONE)]);
}

#[test]
fn a_pad_leads_to_its_pin() {
    let dir = TempDir::new();
    let (mut window, [first, _]) = linked(&dir);
    button(&mut window, "Show board");
    click(&mut window, mm(12, 10));
    let pin = window.state().picked_pin().unwrap();
    assert_eq!((pin.symbol, pin.number.as_str()), (first, "2"));
    // It stays while nothing else is picked.
    command(&mut window, Key::B);
    assert!(window.state().picked_pin().is_some());
    let upper = screen(&window, Point { x: 0, y: -3 * GRID });
    click_at(&mut window, upper);
    assert_eq!(window.state().picked_pin().unwrap().number, "1");
    window.state_mut().editor_mut().unwrap().select([]);
    window.run();
    assert!(window.state().picked_pin().is_none());
}

fn answer(window: &mut Window, label: &str) {
    let dialog = window.get_by_role(Role::Dialog);
    (dialog.get_by_role_and_label(Role::Button, label)).click();
    window.run();
}

fn radio(window: &mut Window, label: &str) {
    let dialog = window.get_by_role(Role::Dialog);
    (dialog.get_by_role_and_label(Role::RadioButton, label)).click();
    window.run();
}

#[test]
fn vias_are_repeated_in_columns_and_rows() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    let via = Via {
        at: mm(30, 30),
        size: MM / 2,
        drill: MM / 4,
        net: Some("GND".into()),
        ..Via::default()
    };
    command(&mut window, Key::T);
    assert!(!is_dialog_open(&window) && shows(&window, "Nothing is selected"));
    add(&mut window, 60, Object::Via(via));
    click(&mut window, mm(30, 30));
    command(&mut window, Key::T);
    assert!(is_dialog_open(&window));
    // There is only one thing to do with a single one.
    let copies = "Add copies of what is selected";
    assert!(window.query_by_label(copies).is_none());
    for (field, text) in [
        ("Columns", "3"),
        ("Rows", "none"),
        ("Column pitch", "1"),
        ("Row pitch", "1.5"),
    ] {
        retype(&mut window, field, text);
    }
    answer(&mut window, "Repeat");
    assert!(shows(&window, "none: not a whole number of more than zero"));
    retype(&mut window, "Rows", "2");
    answer(&mut window, "Repeat");
    assert!(!is_dialog_open(&window));
    let vias = &project(&window).board.vias;
    assert_eq!(vias.len(), 6);
    let last = Point {
        x: 32 * MM,
        y: 31 * MM + MM / 2,
    };
    assert!(vias.values().any(|via| via.at == last));
    assert!((vias.values()).all(|via| via.net.as_deref() == Some("GND")));
    assert_eq!(last_step(&window), Some("Repeat via GND"));
    assert_eq!(selected(&window).len(), 6);
}

#[test]
fn parts_are_put_in_order_or_copied_around_a_point() {
    let dir = TempDir::new();
    let mut window = board(&dir);
    let (from, to) = (screen(&window, mm(4, 4)), screen(&window, mm(36, 16)));
    drag(&mut window, from, to);
    assert_eq!(selected(&window), [item(ONE), item(TWO)]);
    let first = part(&window, ONE).at;
    let at = screen(&window, first);
    right_click_at(&mut window, at);
    window.get_by_label_contains("Repeat…").click();
    window.run();
    // Parts are put there themselves to begin with, one beside the other.
    let field = |window: &Window, name: &str| window.get_by_label(name).value().unwrap();
    assert_eq!(field(&window, "Columns"), "2");
    assert_eq!(field(&window, "Rows"), "1");
    radio(&mut window, "Circle");
    assert!(window.query_by_label("Columns").is_none());
    assert_eq!(field(&window, "Middle X"), "20mm");
    for (name, text) in [("Number", "1"), ("Middle Y", "20"), ("Angle between", "90")] {
        retype(&mut window, name, text);
    }
    answer(&mut window, "Put in order");
    assert!(shows(&window, "there is room for only 1 of the 2 parts"));
    retype(&mut window, "Number", "2");
    answer(&mut window, "Put in order");
    assert!(!is_dialog_open(&window));
    assert_eq!(part(&window, ONE).at, first);
    // A quarter around 20, 20, counter-clockwise.
    let there = Point {
        x: 20 * MM + (first.y - 20 * MM),
        y: 20 * MM - (first.x - 20 * MM),
    };
    assert_eq!(
        (part(&window, TWO).at, part(&window, TWO).turn),
        (there, 90_000)
    );
    assert_eq!(project(&window).board.parts.len(), 2);

    command(&mut window, Key::T);
    radio(&mut window, "Add copies of what is selected");
    radio(&mut window, "Circle");
    answer(&mut window, "Repeat");
    // Four of each, with the two that were there.
    assert_eq!(project(&window).board.parts.len(), 8);
    assert_eq!(last_step(&window), Some("Repeat 2 items"));
}
