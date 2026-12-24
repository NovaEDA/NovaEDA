//! The board in the window.

mod common;

use std::collections::BTreeSet;

use common::TempDir;
use common::window::{Window, button, click_at, command, drag, press, screen, window};
use eframe::egui::Key;
use egui_kittest::kittest::Queryable;
use nova_app::NovaApp;
use nova_core::{
    Command, Contour, Footprint, Id, Land, Layer, Object, Part, Point, Side, Size, Track, Zone,
};
use nova_layout::{BoardEditor, BoardItem, Film};
use nova_parser::parser::fp_parser::save_fp;
use nova_parser::parser::pcb_parser::parse_pcb;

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

fn editor(window: &Window) -> &BoardEditor {
    window.state().board_editor().expect("the board is shown")
}

fn part(window: &Window, number: u128) -> &Part {
    &window.state().editor().unwrap().project().board.parts[&id(number)]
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
    command(&mut window, Key::D);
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
    // Another project begins with its sheet.
    window.state_mut().create(&dir.path("other"));
    window.run();
    window.get_by_label("Schematic");
    button(&mut window, "Show board");
    assert!(editor(&window).scene().marks().is_empty());
}
