use nova_core::{
    Command, Direction, Entry, History, Id, Label, LabelKind, NoConnect, Object, Pin, PinKind,
    PlacedSymbol, Point, Project, Shape, SymbolInfo, SymbolLibrary, Wire, nets,
};

fn pin(number: &str, y: i64) -> Shape {
    Shape::Pin(Pin {
        number: number.into(),
        kind: PinKind::Passive,
        name: None,
        at: Point { x: 0, y },
        length: 0,
        toward: Direction::Down,
    })
}

/// The library `basic` with `R`, which has pin 1 two units above its origin
/// and pin 2 two units below.
fn project() -> Project {
    let resistor = SymbolInfo {
        name: "R".into(),
        shapes: vec![pin("1", -2), pin("2", 2)],
        ..SymbolInfo::default()
    };
    let mut project = Project::default();
    project.libraries.symbols.push(SymbolLibrary {
        name: "basic".into(),
        entries: vec![Entry::Symbol(resistor)],
    });
    project
}

/// Places `basic/R`, turned by `degrees`.
fn turned(project: &mut Project, reference: &str, (x, y): (i64, i64), degrees: u32) {
    let id = Id::from_u128(1000 + project.schematic.symbols.len() as u128);
    let symbol = PlacedSymbol {
        sheet: Id::nil(),
        lib: Some("basic/R".into()),
        unit: None,
        reference: reference.into(),
        value: String::new(),
        fields: Default::default(),
        at: Point { x, y },
        turn: degrees * 1000,
        flip: false,
        footprint: None,
        build: Default::default(),
        spice: Default::default(),
        swaps: Default::default(),
    };
    project.schematic.symbols.insert(id, symbol);
}

fn place(project: &mut Project, reference: &str, at: (i64, i64)) {
    turned(project, reference, at, 0);
}

/// Adds the wire `w<number>`.
fn wire(project: &mut Project, number: u128, from: (i64, i64), to: (i64, i64)) {
    let point = |(x, y)| Point { x, y };
    let wire = Wire {
        sheet: Id::nil(),
        from: point(from),
        to: point(to),
    };
    project.schematic.wires.insert(Id::from_u128(number), wire);
}

/// Each net as text, such as `R1.2 R2.1 w1`.
fn joined(project: &Project) -> Vec<String> {
    let symbols = &project.schematic.symbols;
    (nets(project).iter())
        .map(|net| {
            let pins = (net.pins.iter())
                .map(|pin| format!("{}.{}", symbols[&pin.symbol].reference, pin.number));
            let wires = net.wires.iter().map(|id| format!("w{}", id.as_u128()));
            pins.chain(wires).collect::<Vec<_>>().join(" ")
        })
        .collect()
}

#[test]
fn a_wire_joins_the_pins_at_its_ends() {
    let mut project = project();
    place(&mut project, "R1", (0, 0));
    place(&mut project, "R2", (0, 10));
    wire(&mut project, 1, (0, 2), (0, 8));
    assert_eq!(joined(&project), ["R1.1", "R1.2 R2.1 w1", "R2.2"]);
}

#[test]
fn a_net_runs_along_a_chain_of_wires() {
    let mut project = project();
    place(&mut project, "R1", (0, 0));
    place(&mut project, "R2", (20, 0));
    wire(&mut project, 3, (20, 5), (20, 2));
    wire(&mut project, 1, (0, 2), (0, 5));
    wire(&mut project, 2, (0, 5), (20, 5));
    assert_eq!(joined(&project), ["R1.1", "R1.2 R2.2 w1 w2 w3", "R2.1"]);
}

#[test]
fn an_end_on_the_middle_of_a_wire_joins_it() {
    let mut project = project();
    wire(&mut project, 1, (0, 0), (10, 0));
    wire(&mut project, 2, (5, 0), (5, 5));
    assert_eq!(joined(&project), ["w1 w2"]);
}

#[test]
fn wires_that_only_cross_stay_apart() {
    let mut project = project();
    wire(&mut project, 1, (0, 0), (10, 0));
    wire(&mut project, 2, (5, -5), (5, 5));
    assert_eq!(joined(&project), ["w1", "w2"]);
}

#[test]
fn a_pin_on_the_middle_of_a_wire_joins_it() {
    let mut project = project();
    place(&mut project, "R1", (0, 0));
    wire(&mut project, 1, (-5, 2), (5, 2));
    assert_eq!(joined(&project), ["R1.1", "R1.2 w1"]);
}

#[test]
fn a_slanted_wire_joins_only_what_lies_exactly_on_it() {
    let mut project = project();
    place(&mut project, "R1", (0, 0));
    wire(&mut project, 1, (10, 3), (-10, -7));
    // Passes half a unit below pin 2.
    wire(&mut project, 2, (-10, -2), (10, 7));
    assert_eq!(joined(&project), ["R1.1 w1", "R1.2", "w2"]);
}

#[test]
fn pins_that_touch_are_joined_without_a_wire() {
    let mut project = project();
    place(&mut project, "R10", (0, 4));
    place(&mut project, "R2", (0, 0));
    // In the order of a parts list: R2 before R10.
    assert_eq!(joined(&project), ["R2.1", "R2.2 R10.1", "R10.2"]);
}

#[test]
fn pins_turn_counter_clockwise_with_their_symbol() {
    let mut project = project();
    // Pin 1 is above at first: then to the left, below and to the right.
    turned(&mut project, "R1", (0, 0), 90);
    turned(&mut project, "R2", (100, 0), 180);
    turned(&mut project, "R3", (200, 0), 270);
    wire(&mut project, 1, (-2, 0), (-9, 0));
    wire(&mut project, 2, (100, 2), (100, 9));
    wire(&mut project, 3, (202, 0), (209, 0));
    assert_eq!(
        joined(&project),
        ["R1.1 w1", "R1.2", "R2.1 w2", "R2.2", "R3.1 w3", "R3.2"]
    );
}

#[test]
fn a_symbol_at_another_angle_joins_nothing() {
    let mut project = project();
    turned(&mut project, "R1", (0, 0), 45);
    wire(&mut project, 1, (0, -2), (0, -9));
    assert_eq!(joined(&project), ["R1.1", "R1.2", "w1"]);
}

#[test]
fn a_symbol_that_no_library_has_brings_no_pins() {
    let mut project = project();
    place(&mut project, "R1", (0, 0));
    place(&mut project, "R2", (0, 0));
    let mut libs = [Some("basic/Nothing".to_string()), None].into_iter();
    for symbol in project.schematic.symbols.values_mut() {
        symbol.lib = libs.next().unwrap();
    }
    wire(&mut project, 1, (0, -2), (0, 2));
    assert_eq!(joined(&project), ["w1"]);
}

#[test]
fn coordinates_at_the_limits_are_handled() {
    let mut project = project();
    place(&mut project, "R1", (0, 0));
    // The line `y = x + 2` from one end of the sheet to the other.
    wire(
        &mut project,
        1,
        (i64::MIN, i64::MIN + 2),
        (i64::MAX - 2, i64::MAX),
    );
    assert_eq!(joined(&project), ["R1.1", "R1.2 w1"]);
}

/// Adds a signal label.
fn label(project: &mut Project, number: u128, name: &str, (x, y): (i64, i64)) {
    let label = Label {
        sheet: Id::nil(),
        name: name.into(),
        kind: LabelKind::Signal,
        at: Point { x, y },
    };
    project
        .schematic
        .labels
        .insert(Id::from_u128(number), label);
}

#[test]
fn labels_of_one_name_make_one_net() {
    let mut project = project();
    place(&mut project, "R1", (0, 0));
    place(&mut project, "R2", (100, 0));
    wire(&mut project, 1, (0, 2), (10, 2));
    // On the middle of the wire, and on the pin itself.
    label(&mut project, 7, "OUT", (5, 2));
    label(&mut project, 8, "OUT", (100, -2));
    let found = nets(&project);
    assert_eq!(joined(&project), ["R1.1", "R1.2 R2.1 w1", "R2.2"]);
    assert_eq!(found[1].name, "OUT");
    assert_eq!(found[1].labels, [Id::from_u128(7), Id::from_u128(8)]);
    // A net without a label is named after its first pin.
    assert_eq!(found[0].name, "N_R1_1");
}

#[test]
fn a_label_alone_is_a_net_without_pins() {
    let mut project = project();
    label(&mut project, 7, "A", (0, 0));
    label(&mut project, 8, "B", (5, 0));
    let found = nets(&project);
    assert_eq!(found.len(), 2);
    assert_eq!((found[0].name.as_str(), found[0].pins.len()), ("A", 0));
}

#[test]
fn a_mark_for_no_connection_joins_nothing() {
    let mut project = project();
    for (number, x) in [(1, 0), (2, 5)] {
        let mark = NoConnect {
            sheet: Id::nil(),
            at: Point { x, y: 0 },
        };
        (project.schematic.no_connects).insert(Id::from_u128(number), mark);
    }
    assert_eq!(nets(&project), []);
}

#[test]
fn a_flipped_symbol_is_mirrored_before_it_turns() {
    let mut project = project();
    // A pin to the right of the origin.
    let side = SymbolInfo {
        name: "S".into(),
        shapes: vec![Shape::Pin(Pin {
            number: "1".into(),
            kind: PinKind::Passive,
            name: None,
            at: Point { x: 3, y: 0 },
            length: 0,
            toward: Direction::Left,
        })],
        ..SymbolInfo::default()
    };
    project.libraries.symbols[0]
        .entries
        .push(Entry::Symbol(side));
    turned(&mut project, "S1", (0, 0), 0);
    turned(&mut project, "S2", (100, 0), 90);
    for symbol in project.schematic.symbols.values_mut() {
        symbol.lib = Some("basic/S".into());
        symbol.flip = true;
    }
    // Mirrored, the pin is on the left; turned from there, below.
    wire(&mut project, 1, (-3, 0), (-9, 0));
    wire(&mut project, 2, (100, 3), (100, 9));
    assert_eq!(joined(&project), ["S1.1 w1", "S2.1 w2"]);
}

#[test]
fn labels_and_marks_are_changed_by_commands() {
    let mut project = project();
    let mut history = History::default();
    let mut add = |project: &mut Project, number, object| {
        history
            .execute(project, Command::Add(Id::from_u128(number), object))
            .unwrap();
        history.undo_names().next().unwrap().to_string()
    };
    let label = Object::Label(Label {
        sheet: Id::nil(),
        name: "VCC".into(),
        kind: LabelKind::Power,
        at: Point::default(),
    });
    assert_eq!(add(&mut project, 1, label), "Add label VCC");
    let mark = Object::NoConnect(NoConnect {
        sheet: Id::nil(),
        at: Point::default(),
    });
    assert_eq!(add(&mut project, 2, mark), "Add no-connect mark");
    history.go_to(&mut project, 0).unwrap();
    assert!(project.schematic.labels.is_empty());
    assert!(project.schematic.no_connects.is_empty());
}
