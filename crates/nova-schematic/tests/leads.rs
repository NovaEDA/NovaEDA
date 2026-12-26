//! Leading many pins out at once.

use nova_core::{FIRST_SHEET, Id, LabelKind, Point, Project, Schematic, nets};
use nova_parser::parser::sym_parser::parse_sym_str;
use nova_schematic::{Editor, GRID, LeadEnd, Leads, Led};

const CHIP: &str = "chips/CHIP";
const R: &str = "chips/R";

/// A chip with two named pins on each side, one on top and one that is not
/// connected inside, and a resistor, the pins of which have no names.
const LIBRARY: &str = r#"(symbols "chips"
  (format 1)
  (symbol "CHIP" :prefix "U"
    (box :from -3.81mm -3.81mm :to 3.81mm 3.81mm)
    (pin 1 :bidirectional :name "SDA" :at -5.08mm -1.27mm :len 1.27mm :toward right)
    (pin 2 :input :name "SCL" :at -5.08mm 1.27mm :len 1.27mm :toward right)
    (pin 3 :output :name "INT" :at 5.08mm -1.27mm :len 1.27mm :toward left)
    (pin 4 :unconnected :name "NC" :at 5.08mm 1.27mm :len 1.27mm :toward left)
    (pin 5 :power-in :name "VDD" :at 0mm -5.08mm :len 1.27mm :toward down))
  (symbol "R" :prefix "R"
    (pin 1 :passive :at -2.54mm 0mm :len 1.27mm :toward right)
    (pin 2 :passive :name "~" :at 2.54mm 0mm :len 1.27mm :toward left)))
"#;

const SIGNALS: Leads = Leads {
    length: 3 * GRID,
    end: LeadEnd::Label(LabelKind::Signal),
    with_part: false,
};

/// A point so many grid steps right of and below the origin.
fn g(x: i64, y: i64) -> Point {
    Point {
        x: x * GRID,
        y: y * GRID,
    }
}

fn editor() -> Editor {
    let mut project = Project::default();
    let library = parse_sym_str(LIBRARY).unwrap();
    project.libraries.symbols.push(library);
    Editor::new(project)
}

fn schematic(editor: &Editor) -> &Schematic {
    &editor.project().schematic
}

/// Places a symbol and selects it.
fn placed(editor: &mut Editor, lib: &str, at: Point, turn: u32, flip: bool) -> Id {
    let id = editor.place_symbol(lib, at, turn, flip).unwrap();
    editor.select([id]);
    id
}

/// The names of the labels with their places in grid steps.
fn labels(editor: &Editor) -> Vec<(String, i64, i64)> {
    let labels = schematic(editor).labels.values();
    let mut labels: Vec<_> = labels
        .map(|label| (label.name.clone(), label.at.x / GRID, label.at.y / GRID))
        .collect();
    labels.sort();
    labels
}

fn named(labels: &[(&str, i64, i64)]) -> Vec<(String, i64, i64)> {
    let labels = labels.iter();
    labels
        .map(|(name, x, y)| (name.to_string(), *x, *y))
        .collect()
}

fn last_step(editor: &Editor) -> &str {
    editor.history().undo_names().next().unwrap()
}

#[test]
fn pins_get_wires_and_labels_away_from_the_symbol() {
    let mut editor = editor();
    placed(&mut editor, CHIP, g(0, 0), 0, false);
    // The one that is not connected inside stays alone.
    assert_eq!(editor.open_pins(), 4);
    assert_eq!(editor.lead_out(SIGNALS).unwrap(), Led { done: 4, left: 0 });
    let expected = [
        ("INT", 7, -1),
        ("SCL", -7, 1),
        ("SDA", -7, -1),
        ("VDD", 0, -7),
    ];
    assert_eq!(labels(&editor), named(&expected));
    assert_eq!(schematic(&editor).wires.len(), 4);
    assert_eq!(last_step(&editor), "Lead 4 pins out");
    let nets = nets(editor.project());
    let sda = nets.iter().find(|net| net.name == "SDA").unwrap();
    assert_eq!(sda.pins[0].number, "1");
    // Once connected they are not led out again.
    assert_eq!(editor.open_pins(), 0);
    let steps = editor.history().undo_names().count();
    assert_eq!(editor.lead_out(SIGNALS).unwrap(), Led::default());
    assert_eq!(editor.history().undo_names().count(), steps);
    editor.undo();
    assert!(schematic(&editor).wires.is_empty() && labels(&editor).is_empty());
}

#[test]
fn wires_follow_how_a_symbol_is_turned() {
    let mut editor = editor();
    placed(&mut editor, CHIP, g(0, 0), 90_000, false);
    editor.lead_out(SIGNALS).unwrap();
    let expected = [
        ("INT", -1, -7),
        ("SCL", 1, 7),
        ("SDA", -1, 7),
        ("VDD", -7, 0),
    ];
    assert_eq!(labels(&editor), named(&expected));
    editor.undo();
    editor.undo();
    placed(&mut editor, CHIP, g(0, 0), 0, true);
    editor.lead_out(SIGNALS).unwrap();
    let expected = [
        ("INT", -7, -1),
        ("SCL", 7, 1),
        ("SDA", 7, -1),
        ("VDD", 0, -7),
    ];
    assert_eq!(labels(&editor), named(&expected));
}

#[test]
fn labels_can_say_which_part_it_is() {
    let mut editor = editor();
    let first = placed(&mut editor, CHIP, g(0, 0), 0, false);
    assert!(editor.is_one_part_open());
    let second = placed(&mut editor, R, g(40, 0), 0, false);
    editor.select([first, second]);
    assert!(!editor.is_one_part_open());
    let leads = Leads {
        with_part: true,
        end: LeadEnd::Label(LabelKind::Global),
        ..SIGNALS
    };
    editor.lead_out(leads).unwrap();
    let labels = labels(&editor);
    let names: Vec<_> = labels.iter().map(|(name, ..)| name.as_str()).collect();
    let expected = ["R1_1", "R1_2", "U1_INT", "U1_SCL", "U1_SDA", "U1_VDD"];
    assert_eq!(names, expected);
    let mut kinds = schematic(&editor).labels.values().map(|label| label.kind);
    assert!(kinds.all(|kind| kind == LabelKind::Global));
}

#[test]
fn a_pin_for_power_is_led_to_the_supply_of_its_name() {
    let mut editor = editor();
    // A signal of the name of another pin is none.
    for (name, kind) in [("VDD", LabelKind::Power), ("SDA", LabelKind::Power)] {
        editor.add_label(name, kind, g(40, 0)).unwrap();
    }
    placed(&mut editor, CHIP, g(0, 0), 0, false);
    let with_part = true;
    editor
        .lead_out(Leads {
            with_part,
            ..SIGNALS
        })
        .unwrap();
    let mut labels = schematic(&editor).labels.values();
    let supply = labels.find(|label| label.at == g(0, -7)).unwrap();
    assert_eq!(
        (supply.name.as_str(), supply.kind),
        ("VDD", LabelKind::Power)
    );
    let mut labels = schematic(&editor).labels.values();
    assert!(labels.any(|label| label.name == "U1_SDA" && label.kind == LabelKind::Signal));
}

#[test]
fn a_pin_with_something_in_its_way_is_left() {
    let mut editor = editor();
    // A wire that ends in the way of `INT`, and one that is only crossed by
    // that of `VDD`.
    editor.add_wire(g(5, -1), g(5, -10)).unwrap();
    editor.add_wire(g(-4, -5), g(4, -5)).unwrap();
    // The resistors face each other, with no room for wires between them.
    let left = editor.place_symbol(R, g(0, 20), 0, false).unwrap();
    let right = editor.place_symbol(R, g(8, 20), 0, false).unwrap();
    let chip = placed(&mut editor, CHIP, g(0, 0), 0, false);
    editor.select([left, right, chip]);
    assert_eq!(editor.open_pins(), 8);
    let led = editor
        .lead_out(Leads {
            length: 4 * GRID,
            ..SIGNALS
        })
        .unwrap();
    assert_eq!(led, Led { done: 5, left: 3 });
    let nets = nets(editor.project());
    assert!(nets.iter().all(|net| net.pins.len() < 2));
}

#[test]
fn labels_or_marks_are_on_the_pins_without_wires() {
    let mut editor = editor();
    let id = placed(&mut editor, CHIP, g(0, 0), 0, false);
    editor
        .lead_out(Leads {
            length: 0,
            ..SIGNALS
        })
        .unwrap();
    assert!(schematic(&editor).wires.is_empty());
    assert_eq!(labels(&editor)[0], ("INT".to_string(), 4, -1));
    editor.undo();
    editor.select([id]);
    let marks = Leads {
        end: LeadEnd::NoConnect,
        ..SIGNALS
    };
    editor.lead_out(marks).unwrap();
    assert_eq!(last_step(&editor), "Mark 4 pins as not connected");
    assert_eq!(schematic(&editor).no_connects.len(), 4);
    assert!(schematic(&editor).wires.is_empty());
    editor.undo();
    editor.select([id]);
    let open = Leads {
        end: LeadEnd::Open,
        ..SIGNALS
    };
    editor.lead_out(open).unwrap();
    assert_eq!(
        (schematic(&editor).wires.len(), labels(&editor).len()),
        (4, 0)
    );
}

#[test]
fn wires_to_the_left_are_as_long_as_their_labels() {
    let mut editor = editor();
    placed(&mut editor, CHIP, g(0, 0), 0, false);
    let (short, long) = (editor.lead_length(false), editor.lead_length(true));
    assert!(short >= 2 * GRID && short < long, "{short} {long}");
    assert_eq!((short % GRID, long % GRID), (0, 0));
}

#[test]
fn pins_of_a_block_are_led_out_too() {
    let mut editor = editor();
    editor.add_sheet("Memory", |_| false).unwrap();
    for (name, y) in [("CLK", 0), ("D[0..3]", 4)] {
        editor.add_label(name, LabelKind::Port, g(0, y)).unwrap();
    }
    editor.show_sheet(FIRST_SHEET);
    let sheet = schematic(&editor).sheets[1].clone();
    let block = editor.add_block("Ram", sheet, g(0, 0), g(12, 10)).unwrap();
    editor.select([block]);
    editor.lead_out(SIGNALS).unwrap();
    // What stands for several nets gets a bus.
    let page = schematic(&editor);
    assert_eq!((page.wires.len(), page.buses.len()), (1, 1));
    let pins = page.blocks[&block].pins.iter();
    for pin in pins {
        let mut labels = page
            .labels
            .values()
            .filter(|label| label.sheet == FIRST_SHEET);
        let label = labels.find(|label| label.name == pin.name).unwrap();
        assert_eq!((label.at.x - pin.at.x).abs(), 3 * GRID, "{}", pin.name);
        assert!(!(0..=12 * GRID).contains(&label.at.x));
    }
}
