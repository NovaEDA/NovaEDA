use nova_core::{
    Command, Direction, Entry, FindingKind, Frame, Heading, History, Id, Label, LabelKind,
    NoConnect, Object, Pin, PinKind, PlacedSymbol, Point, Project, Schematic, Shape, Sheet, Size,
    SymbolInfo, SymbolLibrary, Wire, annotate, diff_schematics, erc, merge_schematics, nets,
};

/// A design with the sheets `Power` and `Audio` after the first one, and the
/// library symbol `basic/R` with a pin above and one below its origin.
fn project() -> Project {
    let pin = |number: &str, y| {
        Shape::Pin(Pin {
            number: number.into(),
            kind: PinKind::Passive,
            name: None,
            at: Point { x: 0, y },
            length: 0,
            toward: Direction::Down,
        })
    };
    let resistor = SymbolInfo {
        name: "R".into(),
        prefix: Some("R".into()),
        shapes: vec![pin("1", -2), pin("2", 2)],
        ..SymbolInfo::default()
    };
    let mut project = Project::default();
    project.libraries.symbols.push(SymbolLibrary {
        name: "basic".into(),
        entries: vec![Entry::Symbol(resistor)],
    });
    let sheets = &mut project.schematic.sheets;
    sheets.push(Sheet::new("Power", "power.nva_sch"));
    sheets.push(Sheet::new("Audio", "audio.nva_sch"));
    project
}

/// The IDs of the sheets, the first one first.
fn sheets(project: &Project) -> [Id; 3] {
    [0, 1, 2].map(|index: usize| project.schematic.sheets[index].id)
}

/// A new ID, one after the other.
fn next(project: &Project) -> Id {
    Id::from_u128(1 + project.schematic.ids().count() as u128)
}

fn place(project: &mut Project, sheet: Id, reference: &str, (x, y): (i64, i64)) -> Id {
    let symbol = PlacedSymbol {
        sheet,
        lib: Some("basic/R".into()),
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
    let id = next(project);
    project.schematic.symbols.insert(id, symbol);
    id
}

fn label(project: &mut Project, sheet: Id, name: &str, kind: LabelKind, (x, y): (i64, i64)) -> Id {
    let label = Label {
        sheet,
        name: name.into(),
        kind,
        at: Point { x, y },
    };
    let id = next(project);
    project.schematic.labels.insert(id, label);
    id
}

/// The name of each net with several pins, and its pins.
fn joined(project: &Project) -> Vec<(String, String)> {
    let symbols = &project.schematic.symbols;
    (nets(project).into_iter())
        .filter(|net| net.pins.len() > 1)
        .map(|net| {
            let pins = net.pins.iter();
            let pins = pins.map(|pin| format!("{}.{}", symbols[&pin.symbol].reference, pin.number));
            (net.name, pins.collect::<Vec<_>>().join(" "))
        })
        .collect()
}

fn texts(pairs: &[(String, String)]) -> Vec<(&str, &str)> {
    let pairs = pairs.iter();
    pairs.map(|(a, b)| (a.as_str(), b.as_str())).collect()
}

#[test]
fn the_first_sheet_is_always_there() {
    let schematic = Schematic::default();
    assert_eq!(schematic.sheets.len(), 1);
    assert_eq!(schematic.sheets[0].id, Id::nil());
    let power = Sheet::new("Power", "power.nva_sch");
    assert_eq!(power, Sheet::new("Power", "power.nva_sch"));
    assert_ne!(power.id, Sheet::new("Power", "other.nva_sch").id);
}

#[test]
fn a_sheet_without_a_name_is_called_after_its_file() {
    let title = |name, file| Sheet::new(name, file).title().to_string();
    assert_eq!(title("Power", "a/power.nva_sch"), "Power");
    assert_eq!(title("", "a/power.nva_sch"), "power");
    assert_eq!(title("", ""), "Main");
}

#[test]
fn what_is_at_one_place_on_two_sheets_does_not_touch() {
    let mut project = project();
    let [first, power, _] = sheets(&project);
    place(&mut project, first, "R1", (0, 0));
    place(&mut project, power, "R2", (0, 0));
    place(&mut project, power, "R3", (0, 10));
    let wire = Wire {
        sheet: power,
        from: Point { x: 0, y: 2 },
        to: Point { x: 0, y: 8 },
    };
    let id = next(&project);
    project.schematic.wires.insert(id, wire);
    assert_eq!(texts(&joined(&project)), [("N_R2_2", "R2.2 R3.1")]);
}

#[test]
fn a_signal_is_only_for_its_own_sheet() {
    let mut project = project();
    let [first, power, audio] = sheets(&project);
    for (sheet, reference) in [(first, "R1"), (power, "R3"), (audio, "R5")] {
        place(&mut project, sheet, reference, (0, 0));
        label(&mut project, sheet, "OUT", LabelKind::Signal, (0, 2));
    }
    for (sheet, reference) in [(first, "R2"), (power, "R4")] {
        place(&mut project, sheet, reference, (0, 10));
        label(&mut project, sheet, "OUT", LabelKind::Signal, (0, 8));
    }
    assert_eq!(
        texts(&joined(&project)),
        [("OUT", "R1.2 R2.1"), ("Power/OUT", "R3.2 R4.1")]
    );
}

#[test]
fn global_names_and_supplies_reach_every_sheet() {
    let mut project = project();
    let [first, power, _] = sheets(&project);
    place(&mut project, first, "R1", (0, 0));
    place(&mut project, power, "R2", (0, 0));
    label(&mut project, first, "CLOCK", LabelKind::Global, (0, 2));
    label(&mut project, power, "CLOCK", LabelKind::Global, (0, 2));
    label(&mut project, first, "VCC", LabelKind::Power, (0, -2));
    label(&mut project, power, "VCC", LabelKind::Global, (0, -2));
    assert_eq!(
        texts(&joined(&project)),
        [("VCC", "R1.1 R2.1"), ("CLOCK", "R1.2 R2.2")]
    );
}

#[test]
fn a_name_of_one_sheet_is_not_the_global_net_of_that_name() {
    let mut project = project();
    let [first, power, audio] = sheets(&project);
    // The one of the first sheet comes first, but the global one has the name.
    place(&mut project, first, "R1", (0, 0));
    place(&mut project, first, "R2", (0, 10));
    let local = label(&mut project, first, "OUT", LabelKind::Signal, (0, 2));
    label(&mut project, first, "OUT", LabelKind::Signal, (0, 8));
    place(&mut project, power, "R3", (0, 0));
    label(&mut project, power, "OUT", LabelKind::Global, (0, 2));
    place(&mut project, audio, "R4", (0, 0));
    label(&mut project, audio, "OUT", LabelKind::Global, (0, 2));
    assert_eq!(
        texts(&joined(&project)),
        [("/OUT", "R1.2 R2.1"), ("OUT", "R3.2 R4.2")]
    );
    let findings = erc(&project);
    let found = (findings.iter()).find(|finding| finding.kind == FindingKind::LocalAndGlobal);
    let found = found.expect("it is easily taken for the global one");
    assert_eq!(found.ids, [local]);
    assert_eq!(
        found.message,
        "label OUT is only for its sheet, but another sheet has a global one"
    );
}

#[test]
fn a_net_with_a_name_for_all_sheets_is_called_that() {
    let mut project = project();
    let [_, power, _] = sheets(&project);
    place(&mut project, power, "R1", (0, 0));
    place(&mut project, power, "R2", (0, 0));
    label(&mut project, power, "LOCAL", LabelKind::Signal, (0, 2));
    label(&mut project, power, "GLOBAL", LabelKind::Global, (0, 2));
    let names: Vec<String> = joined(&project).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["N_R1_1", "GLOBAL"]);
}

#[test]
fn no_two_nets_have_the_same_name() {
    let mut project = project();
    let [first, power, _] = sheets(&project);
    // A second sheet called `Power`, and a net that is called like one there.
    let twin = Sheet::new("Power", "twin.nva_sch");
    let twin_id = twin.id;
    project.schematic.sheets.push(twin);
    label(&mut project, first, "Power/OUT", LabelKind::Global, (0, 0));
    label(&mut project, power, "OUT", LabelKind::Signal, (0, 0));
    label(&mut project, twin_id, "OUT", LabelKind::Signal, (0, 0));
    let mut names: Vec<String> = nets(&project).into_iter().map(|net| net.name).collect();
    names.sort();
    assert_eq!(names, ["/Power/OUT", "/Power/OUT_2", "Power/OUT"]);
}

#[test]
fn marks_are_for_the_pins_of_their_sheet() {
    let mut project = project();
    let [first, power, _] = sheets(&project);
    let symbol = place(&mut project, first, "R1", (0, 0));
    for (sheet, y) in [(power, -2), (first, 2)] {
        let at = Point { x: 0, y };
        let id = next(&project);
        (project.schematic.no_connects).insert(id, NoConnect { sheet, at });
    }
    let findings = erc(&project);
    let kinds: Vec<FindingKind> = findings.iter().map(|finding| finding.kind).collect();
    assert_eq!(
        kinds,
        [FindingKind::PinNotConnected, FindingKind::StrayNoConnect]
    );
    assert_eq!(findings[0].ids, [symbol]);
    assert_eq!(findings[0].message, "R1: pin 1 is not connected");
}

#[test]
fn symbols_are_numbered_sheet_by_sheet() {
    let mut project = project();
    let [first, power, audio] = sheets(&project);
    let third = place(&mut project, audio, "R?", (0, 0));
    let second = place(&mut project, power, "R?", (0, 5));
    let one = place(&mut project, first, "R?", (0, 90));
    let numbers: Vec<(Id, String)> = annotate(&project, false);
    let numbers: Vec<(Id, &str)> = (numbers.iter())
        .map(|(id, reference)| (*id, reference.as_str()))
        .collect();
    assert_eq!(numbers, [(one, "R1"), (second, "R2"), (third, "R3")]);
}

#[test]
fn a_sheet_is_taken_apart_and_put_back() {
    let mut project = project();
    let [first, power, audio] = sheets(&project);
    place(&mut project, first, "R1", (0, 0));
    let symbol = place(&mut project, power, "R2", (0, 0));
    let name = label(&mut project, power, "OUT", LabelKind::Signal, (0, 2));
    let page = project.schematic.page(power);
    assert_eq!(page.sheets, [project.schematic.sheets[1].clone()]);
    assert_eq!(page.ids().collect::<Vec<_>>(), [symbol, name]);
    assert_eq!(project.schematic.page(audio).ids().count(), 0);

    let mut again = Schematic {
        sheets: project.schematic.sheets.clone(),
        ..Schematic::default()
    };
    for sheet in [first, power, audio] {
        again.add_page(sheet, project.schematic.page(sheet));
    }
    assert_eq!(again, project.schematic);
}

#[test]
fn an_object_tells_its_sheet() {
    let project = project();
    let [_, power, _] = sheets(&project);
    let wire = Wire {
        sheet: power,
        from: Point::default(),
        to: Point::default(),
    };
    let mut object = Object::Wire(wire);
    assert_eq!(object.sheet(), Some(power));
    object.set_sheet(Id::nil());
    assert_eq!(object.sheet(), Some(Id::nil()));
    let part = Object::Part(nova_core::Part::default());
    assert_eq!(part.sheet(), None);
}

#[test]
fn sheets_are_changed_by_a_command() {
    let mut project = project();
    let before = project.schematic.sheets.clone();
    let mut history = History::default();
    let mut after = before.clone();
    after.swap(1, 2);
    let command = Command::SetSheets(after.clone());
    assert_eq!(command.name(&project), "Change the sheets");
    history.execute(&mut project, command).unwrap();
    assert_eq!(project.schematic.sheets, after);
    history.undo(&mut project).unwrap();
    assert_eq!(project.schematic.sheets, before);

    let mut other = project.clone();
    other.schematic.sheets = after.clone();
    assert_eq!(
        Command::between(&project, &other),
        [Command::SetSheets(after)]
    );
}

#[test]
fn sheets_are_compared_and_merged() {
    let old = project().schematic;
    let mut new = old.clone();
    new.sheets[1].name = "Supply".into();
    new.sheets.remove(2);
    new.sheets.push(Sheet::new("Radio", "radio.nva_sch"));
    let changes = diff_schematics(&old, &new);
    let lines: Vec<String> = changes.iter().map(ToString::to_string).collect();
    assert_eq!(
        lines,
        [
            "- sheet Audio: file audio.nva_sch",
            "~ sheet Power: name Power -> Supply",
            "+ sheet Radio: file radio.nva_sch",
        ]
    );
    // A file is one sheet, so there is only its name to merge.
    let mut theirs = old.clone();
    let id = Id::from_u128(9);
    let mark = NoConnect {
        sheet: Id::nil(),
        at: Point::default(),
    };
    theirs.no_connects.insert(id, mark);
    let mut ours = old.clone();
    ours.sheets[0].name = "Top".into();
    let merged = merge_schematics(&old, &ours, &theirs);
    assert_eq!(merged.conflicts, []);
    assert_eq!(merged.design.sheets[0].name, "Top");
    assert_eq!(merged.design.no_connects.len(), 1);
    theirs.sheets[0].name = "Start".into();
    let merged = merge_schematics(&old, &ours, &theirs);
    assert_eq!(
        merged.conflicts[0].message,
        "sheets: they are different in ours and theirs"
    );
    assert_eq!(merged.design.sheets, ours.sheets);
}

#[test]
fn the_paper_and_the_title_block_can_be_undone_compared_and_merged() {
    let mut design = project();
    let base = design.schematic.clone();
    let paper = |width: i64, height: i64| Frame {
        at: Point::default(),
        size: Size {
            width: width * 1_000_000,
            height: height * 1_000_000,
        },
    };
    let mut sheets = base.sheets.clone();
    sheets[0].frame = Some(paper(210, 297));
    let heading = Heading {
        title: "Motor driver".into(),
        notes: vec!["one".into(), "two".into()],
        ..Heading::default()
    };
    let commands = [
        Command::SetSheets(sheets),
        Command::SetHeading(heading.clone()),
    ];
    assert_eq!(commands[1].name(&design), "Change the title block");
    let undo = commands.map(|command| command.apply(&mut design).unwrap());
    let ours = design.schematic.clone();
    let found: Vec<_> = (diff_schematics(&base, &ours).iter())
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        found,
        [
            "~ sheet Main: paper none -> A4 upright at 0mm 0mm",
            "~ title block: title none -> Motor driver, notes none -> one / two",
        ]
    );

    assert_eq!(merge_schematics(&base, &ours, &base).design, ours);
    let mut theirs = base.clone();
    theirs.heading.title = "Pump".into();
    let merged = merge_schematics(&base, &ours, &theirs);
    assert_eq!(merged.design.heading, heading);
    assert_eq!(merged.conflicts.len(), 1);
    assert!(merged.conflicts[0].message.contains("title block"));

    let between = Command::between(&design, &Project::default());
    assert!(between.contains(&Command::SetHeading(Heading::default())));
    for command in undo {
        command.apply(&mut design).unwrap();
    }
    assert_eq!(design.schematic, base);
}
