//! Pins and gates that change places on the sheets and on the board.

mod common;

use common::Design;
use nova_core::{
    Bundle, Command, Entry, FindingKind, Id, LabelKind, Object, Part, PinKind, Project, Shape,
    Swap, SwapError, check_design, id_in, nets, swap_pins, whole,
};

fn on_board(number: u128) -> Id {
    Id::from_u128(1_000 + number)
}

/// Puts every symbol of the whole design on the board, connected as the sheets
/// say. The parts are in the order of their references.
fn build(design: &mut Design) {
    let project = &mut design.project;
    let whole = whole(&project.schematic);
    let symbols = whole.schematic.symbols.iter();
    let mut symbols: Vec<(String, Id)> = symbols
        .map(|(id, symbol)| (symbol.reference.clone(), *id))
        .collect();
    symbols.sort();
    let parts = symbols.into_iter().zip(1..);
    let parts = parts.map(|((reference, symbol), number)| {
        let part = Part {
            reference,
            symbol: Some(symbol),
            ..Part::default()
        };
        (on_board(number), part)
    });
    let parts: Vec<_> = parts.collect();
    drop(whole);
    project.board.parts.extend(parts);
    let said = connected(project);
    for (id, nets) in said {
        project.board.parts.get_mut(&id).unwrap().nets = nets;
    }
}

type Connected = Vec<(Id, std::collections::BTreeMap<String, String>)>;

/// The nets that the sheets give the lands of the parts.
fn connected(project: &Project) -> Connected {
    let nets = nets(project);
    let of = |symbol: Id| {
        let nets = nets.iter().filter(|net| !net.labels.is_empty());
        let pins = nets.flat_map(|net| net.pins.iter().map(move |pin| (pin, &net.name)));
        let own = pins.filter(move |(pin, _)| pin.symbol == symbol);
        own.map(|(pin, net)| (pin.number.clone(), net.clone()))
            .collect()
    };
    let parts = project.board.parts.iter();
    parts
        .map(|(id, part)| (*id, of(part.symbol.unwrap())))
        .collect()
}

/// The nets of the lands of a part, such as `1=A 2=B`.
fn lands(project: &Project, number: u128) -> String {
    let nets = project.board.parts[&on_board(number)].nets.iter();
    let nets = nets.map(|(land, net)| format!("{land}={net}"));
    nets.collect::<Vec<_>>().join(" ")
}

fn swap(design: &Design, one: (u128, &str), other: (u128, &str)) -> Result<Swap, SwapError> {
    let [one, other] = [one, other].map(|(part, pin)| (on_board(part), pin));
    swap_pins(&design.project, one, other)
}

/// Swaps two pins, after which the board still says what the sheets say.
fn swapped(design: &mut Design, one: (u128, &str), other: (u128, &str)) -> String {
    let swap = swap(design, one, other).unwrap();
    for command in swap.commands {
        command.apply(&mut design.project).unwrap();
    }
    let parts = design.project.board.parts.iter();
    let parts: Connected = parts.map(|(id, part)| (*id, part.nets.clone())).collect();
    assert_eq!(parts, connected(&design.project));
    swap.name
}

fn labels(design: &mut Design, labels: &[(&str, (i64, i64))]) {
    for (name, at) in labels {
        design.label(name, LabelKind::Global, *at);
    }
}

/// `U1` in two units and `U2` of which only the first is on a sheet. No pin
/// belongs to all of the part.
fn gates() -> Design {
    let mut design = Design::new();
    let library = &mut design.project.libraries.symbols[0];
    let Entry::Symbol(dual) = &mut library.entries[1] else {
        panic!("the second is the one with units");
    };
    dual.shapes.pop();
    placed_gates(design)
}

fn placed_gates(mut design: Design) -> Design {
    let first = design.dual("U1", (0, 0));
    design.unit(first, "B", (20, 0));
    design.dual("U2", (40, 0));
    let at = [
        ("A", (0, -2)),
        ("B", (0, 2)),
        ("C", (20, -2)),
        ("D", (20, 2)),
        ("E", (40, -2)),
        ("F", (40, 2)),
        ("V", (5, 0)),
        ("W", (45, 0)),
    ];
    labels(&mut design, &at);
    build(&mut design);
    design
}

#[test]
fn two_pins_change_places() {
    let mut design = Design::new();
    design.resistor("R1", (0, 0));
    labels(&mut design, &[("A", (0, -2)), ("B", (0, 2))]);
    build(&mut design);
    let before = design.project.clone();
    assert_eq!(lands(&design.project, 1), "1=A 2=B");

    let name = swapped(&mut design, (1, "1"), (1, "2"));
    assert_eq!(name, "Swap pins 1 and 2 of R1");
    assert_eq!(lands(&design.project, 1), "1=B 2=A");
    assert!(check_design(&design.project).is_empty());
    // A second time, it is as it was.
    swapped(&mut design, (1, "2"), (1, "1"));
    assert_eq!(design.project, before);
}

#[test]
fn units_of_one_part_change_places() {
    let mut design = gates();
    assert_eq!(lands(&design.project, 1), "1=A 2=B 3=C 4=D");
    let name = swapped(&mut design, (1, "1"), (1, "4"));
    assert_eq!(name, "Swap U1A and U1B");
    assert_eq!(lands(&design.project, 1), "1=C 2=D 3=A 4=B");
}

#[test]
fn units_of_two_parts_change_places() {
    let mut design = gates();
    // Pins that were swapped before go along.
    swapped(&mut design, (1, "3"), (1, "4"));
    assert_eq!(lands(&design.project, 1), "1=A 2=B 3=D 4=C");
    let name = swapped(&mut design, (2, "1"), (1, "3"));
    assert_eq!(name, "Swap U2A and U1B");
    assert_eq!(lands(&design.project, 1), "1=A 2=B 3=F 4=E");
    assert_eq!(lands(&design.project, 2), "1=C 2=D");
}

#[test]
fn pins_of_the_whole_part_go_along_with_its_first_unit() {
    let mut design = placed_gates(Design::new());
    let refused = swap(&design, (1, "1"), (1, "4")).unwrap_err();
    assert_eq!(refused, SwapError::Common("U1A".into(), "U1B".into()));
    swapped(&mut design, (1, "1"), (2, "2"));
    assert_eq!(lands(&design.project, 1), "1=E 2=F 3=C 4=D 5=W");
    assert_eq!(lands(&design.project, 2), "1=A 2=B 5=V");
}

#[test]
fn groups_are_about_the_place() {
    let mut design = gates();
    let symbols = design.project.schematic.symbols.iter();
    let ids: Vec<Id> = symbols.map(|(id, _)| *id).collect();
    let group = Bundle {
        members: [ids[1]].into(),
        ..Bundle::default()
    };
    let id = Id::from_u128(500);
    let add = Command::Add(id, Object::Group(group));
    add.apply(&mut design.project).unwrap();
    swapped(&mut design, (1, "1"), (2, "1"));
    let group = &design.project.schematic.groups[&id];
    assert_eq!(group.members, [ids[0]].into());
}

#[test]
fn sheets_that_are_used_twice_change_both_times() {
    let mut design = Design::new();
    let filter = design.sheet("Filter");
    let blocks = [
        design.block("Left", "Filter", (0, 0), &[]),
        design.block("Right", "Filter", (0, 200), &[]),
    ];
    design.on(filter);
    let symbol = design.resistor("R1", (0, 0));
    design.resistor("R2", (20, 0));
    labels(
        &mut design,
        &[("A", (0, -2)), ("B", (0, 2)), ("C", (20, -2))],
    );
    build(&mut design);
    let project = &mut design.project;
    for (block, reference) in blocks.into_iter().zip(["R1", "R3"]) {
        let own = id_in(&[block], symbol);
        let mut parts = project.board.parts.values_mut();
        let part = parts.find(|part| part.symbol == Some(own)).unwrap();
        part.reference = reference.into();
    }
    let parts = project.board.parts.iter();
    let own = parts.filter(|(_, part)| ["R1", "R3"].contains(&part.reference.as_str()));
    let own: Vec<Id> = own.map(|(id, _)| *id).collect();

    let swap = swap_pins(project, (own[0], "1"), (own[0], "2")).unwrap();
    assert_eq!(swap.lands.len(), 2);
    // Not one of them against the other: they are the same symbol.
    let refused = swap_pins(project, (own[0], "1"), (own[1], "1"));
    assert!(matches!(refused, Err(SwapError::Shared(..))));
    for command in swap.commands {
        command.apply(project).unwrap();
    }
    for id in own {
        let nets = &project.board.parts[&id].nets;
        assert_eq!((&*nets["1"], &*nets["2"]), ("B", "A"));
    }
}

#[test]
fn what_is_not_alike_stays() {
    let mut design = gates();
    design.resistor("R1", (60, 0));
    build(&mut design);
    let project = &design.project;
    let parts = project.board.parts.iter();
    let named = |name: &str| {
        let mut parts = parts.clone();
        *parts.find(|(_, part)| part.reference == name).unwrap().0
    };
    let [first, second, resistor] = ["U1", "U2", "R1"].map(named);
    let refused = |one, other| swap_pins(project, one, other).unwrap_err().to_string();
    assert_eq!(
        refused((first, "1"), (first, "1")),
        "these are the same pin"
    );
    assert_eq!(
        refused((first, "1"), (resistor, "1")),
        "U1A and R1 are not alike"
    );
    assert_eq!(
        refused((first, "9"), (resistor, "1")),
        "the symbol of U1 has no pin 9"
    );
    assert_eq!(refused((first, "1"), (second, "3")), "U2B is on no sheet");
}

#[test]
fn only_pins_of_one_kind_change_places() {
    let mut design = Design::new();
    design.resistor("R1", (0, 0));
    build(&mut design);
    let library = &mut design.project.libraries.symbols[0];
    let Entry::Symbol(resistor) = &mut library.entries[0] else {
        panic!("the first is the resistor");
    };
    let Shape::Pin(pin) = &mut resistor.shapes[0] else {
        panic!("it has only pins");
    };
    pin.kind = PinKind::Output;
    let refused = swap(&design, (1, "1"), (1, "2"));
    let kinds = SwapError::Kinds("1".into(), "2".into());
    assert_eq!(refused, Err(kinds));
}

#[test]
fn pins_that_are_not_there_are_found() {
    let mut design = Design::new();
    let id = design.resistor("R1", (0, 0));
    labels(&mut design, &[("A", (0, -2)), ("B", (0, 2))]);
    let before = design.joined();
    let symbol = design.project.schematic.symbols.get_mut(&id).unwrap();
    symbol.swaps.swap("2", "7");
    let findings = check_design(&design.project);
    let found = findings
        .iter()
        .find(|found| found.kind == FindingKind::UnknownPin);
    let message = &found.unwrap().message;
    assert!(message.contains("has no pin 7"), "{message}");
    // The pins are where the library has them then.
    assert_eq!(design.joined(), before);
}
