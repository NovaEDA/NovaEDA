use nova_core::{
    Direction, Entry, History, Id, Label, LabelKind, NoConnect, Part, Pin, PinKind, PlacedSymbol,
    Point, Project, Shape, SymbolInfo, SymbolLibrary, Wire, annotate, annotation_commands, erc,
    netlist_errors,
};

fn symbol(name: &str, prefix: &str, pins: &[(&str, PinKind, i64, i64)]) -> Entry {
    let shapes = pins.iter().map(|&(number, kind, x, y)| {
        Shape::Pin(Pin {
            number: number.into(),
            kind,
            name: None,
            at: Point { x, y },
            length: 0,
            toward: Direction::Down,
        })
    });
    Entry::Symbol(SymbolInfo {
        name: name.into(),
        prefix: Some(prefix.into()),
        shapes: shapes.collect(),
        ..SymbolInfo::default()
    })
}

/// `basic/R` with two passive pins, and `basic/IC` with a pin of each other
/// kind that the checks look at.
fn project() -> Project {
    let resistor = symbol(
        "R",
        "R",
        &[
            ("1", PinKind::Passive, 0, -2),
            ("2", PinKind::Passive, 0, 2),
        ],
    );
    let chip = symbol(
        "IC",
        "U",
        &[
            ("1", PinKind::PowerIn, 0, 0),
            ("2", PinKind::Output, 10, 0),
            ("3", PinKind::PowerOut, 0, 10),
            ("4", PinKind::Unconnected, 10, 10),
        ],
    );
    let mut project = Project::default();
    project.libraries.symbols.push(SymbolLibrary {
        name: "basic".into(),
        entries: vec![resistor, chip],
    });
    project
}

fn place(project: &mut Project, number: u128, lib: &str, reference: &str, (x, y): (i64, i64)) {
    let symbol = PlacedSymbol {
        sheet: Id::nil(),
        lib: Some(format!("basic/{lib}")),
        unit: None,
        reference: reference.into(),
        value: String::new(),
        footprint: None,
        fields: Default::default(),
        at: Point { x, y },
        turn: 0,
        flip: false,
        build: Default::default(),
        spice: Default::default(),
        swaps: Default::default(),
    };
    project
        .schematic
        .symbols
        .insert(Id::from_u128(number), symbol);
}

fn wire(project: &mut Project, number: u128, from: (i64, i64), to: (i64, i64)) {
    let point = |(x, y)| Point { x, y };
    let wire = Wire {
        sheet: Id::nil(),
        from: point(from),
        to: point(to),
    };
    project.schematic.wires.insert(Id::from_u128(number), wire);
}

fn label(project: &mut Project, number: u128, name: &str, kind: LabelKind, at: (i64, i64)) {
    let label = Label {
        sheet: Id::nil(),
        name: name.into(),
        kind,
        at: Point { x: at.0, y: at.1 },
    };
    project
        .schematic
        .labels
        .insert(Id::from_u128(number), label);
}

fn mark(project: &mut Project, number: u128, (x, y): (i64, i64)) {
    let mark = NoConnect {
        sheet: Id::nil(),
        at: Point { x, y },
    };
    project
        .schematic
        .no_connects
        .insert(Id::from_u128(number), mark);
}

fn found(project: &Project) -> Vec<String> {
    erc(project)
        .into_iter()
        .map(|finding| finding.message)
        .collect()
}

#[test]
fn reports_a_pin_that_nothing_touches_unless_it_is_marked() {
    let mut project = project();
    place(&mut project, 1, "R", "R1", (0, 0));
    mark(&mut project, 90, (0, 2));
    assert_eq!(found(&project), ["R1: pin 1 is not connected"]);
}

#[test]
fn reports_marks_that_are_wrong() {
    let mut project = project();
    place(&mut project, 1, "R", "R1", (0, 0));
    place(&mut project, 2, "R", "R2", (0, 4));
    mark(&mut project, 90, (0, 2));
    mark(&mut project, 91, (50, 50));
    mark(&mut project, 92, (0, -2));
    mark(&mut project, 93, (0, 6));
    assert_eq!(
        found(&project),
        [
            "R1: pin 2 is marked as not connected, but is connected",
            "a no-connect mark is on no pin",
        ]
    );
}

/// Two chips, fully wired, to which a test adds what it is about.
fn chips() -> Project {
    let mut project = project();
    place(&mut project, 1, "IC", "U1", (0, 0));
    place(&mut project, 2, "IC", "U2", (100, 0));
    // Supplies: pin 3 of each chip feeds its own pin 1.
    wire(&mut project, 10, (0, 0), (0, 10));
    wire(&mut project, 11, (100, 0), (100, 10));
    project
}

#[test]
fn reports_two_outputs_that_drive_one_net() {
    let mut project = chips();
    wire(&mut project, 12, (10, 0), (110, 0));
    assert_eq!(found(&project), ["net N_U1_2: U1.2 and U2.2 both drive it"]);
}

#[test]
fn reports_power_that_nothing_supplies() {
    let mut project = project();
    place(&mut project, 1, "IC", "U1", (0, 0));
    place(&mut project, 2, "R", "R1", (0, 2));
    wire(&mut project, 10, (10, 0), (0, 4));
    wire(&mut project, 11, (0, 10), (0, 20));
    mark(&mut project, 90, (0, 10));
    let mut without = found(&project);
    without.retain(|message| message.contains("power"));
    assert_eq!(
        without,
        ["net N_R1_1: U1.1 takes power, but nothing supplies it"]
    );

    // A power symbol says that the net is a supply.
    label(&mut project, 20, "VCC", LabelKind::Power, (0, 0));
    assert!(!found(&project).iter().any(|text| text.contains("supplies")));
}

#[test]
fn reports_labels_that_join_nothing_or_disagree() {
    let mut project = project();
    place(&mut project, 1, "R", "R1", (0, 0));
    place(&mut project, 2, "R", "R2", (0, 4));
    label(&mut project, 20, "A", LabelKind::Signal, (0, -2));
    label(&mut project, 21, "B", LabelKind::Signal, (0, 6));
    label(&mut project, 22, "C", LabelKind::Signal, (0, 6));
    label(&mut project, 23, "D", LabelKind::Signal, (70, 70));
    assert_eq!(
        found(&project),
        [
            "label A connects only R1.1",
            "label B connects only R2.2",
            "net B is also named C",
            "label D is on no pin",
        ]
    );
}

#[test]
fn reports_references_without_a_number_or_used_twice() {
    let mut project = project();
    place(&mut project, 1, "R", "R?", (0, 0));
    place(&mut project, 2, "R", "R1", (0, 40));
    place(&mut project, 3, "R", "R1", (0, 80));
    let messages = found(&project);
    for expected in ["R?: has no number", "reference R1 is used by 2 symbols"] {
        assert!(messages.iter().any(|text| text == expected), "{messages:?}");
    }
}

#[test]
fn numbers_symbols_in_reading_order() {
    let mut project = project();
    place(&mut project, 1, "R", "R?", (0, 10));
    place(&mut project, 2, "R", "R?", (5, 0));
    place(&mut project, 3, "R", "R1", (100, 100));
    place(&mut project, 4, "IC", "", (0, 50));
    let names = |changes: Vec<(Id, String)>| -> Vec<(u128, String)> {
        (changes.into_iter())
            .map(|(id, name)| (id.as_u128(), name))
            .collect()
    };
    assert_eq!(
        names(annotate(&project, false)),
        [(2, "R2".into()), (1, "R3".into()), (4, "U1".into())]
    );
    assert_eq!(
        names(annotate(&project, true)),
        [
            (2, "R1".into()),
            (1, "R2".into()),
            (4, "U1".into()),
            (3, "R3".into())
        ]
    );
}

#[test]
fn numbering_also_renames_the_parts_on_the_board() {
    let mut project = project();
    place(&mut project, 1, "R", "R?", (0, 0));
    let part = Part {
        symbol: Some(Id::from_u128(1)),
        reference: "R?".into(),
        ..Part::default()
    };
    project.board.parts.insert(Id::from_u128(2), part);

    let commands = annotation_commands(&project, false);
    let mut history = History::default();
    history
        .execute_group(&mut project, "Number the symbols", commands)
        .unwrap();
    let symbol = &project.schematic.symbols[&Id::from_u128(1)];
    let part = &project.board.parts[&Id::from_u128(2)];
    assert_eq!(
        (symbol.reference.as_str(), part.reference.as_str()),
        ("R1", "R1")
    );
}

#[test]
fn reports_a_footprint_of_a_symbol_that_no_library_has() {
    let mut project = project();
    place(&mut project, 1, "R", "R1", (0, 0));
    for symbol in project.schematic.symbols.values_mut() {
        symbol.footprint = Some("R_9999".into());
    }
    assert_eq!(
        found(&project)[0],
        "R1: no footprint \"R_9999\" in the libraries"
    );
}

#[test]
fn a_netlist_is_wrong_only_for_what_changes_the_circuit() {
    let mut project = project();
    place(&mut project, 1, "R", "R1", (0, 0));
    // Loose pins are a mistake, but the netlist still says what is there.
    assert!(netlist_errors(&project).is_empty());
    place(&mut project, 2, "R", "R?", (50_000_000, 0));
    place(&mut project, 3, "Nothing", "U1", (90_000_000, 0));
    let kinds: Vec<_> = netlist_errors(&project)
        .into_iter()
        .map(|finding| format!("{:?}", finding.kind))
        .collect();
    assert_eq!(kinds, ["MissingLibrarySymbol", "UnnumberedReference"]);
}
