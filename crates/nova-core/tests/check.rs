use nova_core::{
    Entry, Finding, FindingKind, Footprint, Group, Id, Layer, Module, Part, PlacedSymbol, Point,
    Project, SymbolInfo, SymbolLibrary, Track, Via, Wire, Zone, check_design,
};

fn id(number: u128) -> Id {
    Id::from_u128(number)
}

fn at(x: i64, y: i64) -> Point {
    Point { x, y }
}

/// A library holding the symbol `Resistor/0603`.
fn resistors(name: &str) -> SymbolLibrary {
    let named = |name: &str| SymbolInfo {
        name: name.into(),
        ..SymbolInfo::default()
    };
    SymbolLibrary {
        name: name.into(),
        entries: vec![Entry::Group(Group {
            info: named("Resistor"),
            entries: vec![Entry::Symbol(named("0603"))],
        })],
    }
}

fn footprint(name: &str) -> Footprint {
    Footprint {
        name: name.into(),
        ..Footprint::default()
    }
}

/// The symbol library `basic`, the module `R_0603` and the footprint `R_0402`.
fn project() -> Project {
    let mut project = Project::default();
    project.libraries.symbols.push(resistors("basic"));
    project.libraries.footprints.push(footprint("R_0402"));
    project.libraries.modules.modules.push(Module {
        name: "R_0603".into(),
        symbols: resistors("inside"),
        footprint: footprint("R_0603"),
    });
    project
}

fn add_symbol(project: &mut Project, number: u128, reference: &str, lib: Option<&str>) {
    let symbol = PlacedSymbol {
        sheet: Id::nil(),
        lib: lib.map(Into::into),
        unit: None,
        reference: reference.into(),
        value: String::new(),
        fields: Default::default(),
        at: at(0, 0),
        turn: 0,
        flip: false,
        footprint: None,
        build: Default::default(),
        spice: Default::default(),
        swaps: Default::default(),
    };
    project.schematic.symbols.insert(id(number), symbol);
}

fn add_part(
    project: &mut Project,
    number: u128,
    reference: &str,
    symbol: Option<u128>,
    footprint: Option<&str>,
) {
    let part = Part {
        symbol: symbol.map(id),
        footprint: footprint.map(Into::into),
        reference: reference.into(),
        ..Part::default()
    };
    project.board.parts.insert(id(number), part);
}

fn add_wire(project: &mut Project, number: u128, to: Point) {
    let wire = Wire {
        sheet: Id::nil(),
        from: at(0, 0),
        to,
    };
    project.schematic.wires.insert(id(number), wire);
}

fn add_track(project: &mut Project, number: u128, to: Point, width: i64) {
    let track = Track {
        to,
        width,
        ..Track::default()
    };
    project.board.tracks.insert(id(number), track);
}

/// The findings without their messages.
fn found(findings: &[Finding]) -> Vec<(FindingKind, Vec<Id>)> {
    findings
        .iter()
        .map(|finding| (finding.kind, finding.ids.clone()))
        .collect()
}

fn messages(findings: &[Finding]) -> Vec<&str> {
    findings.iter().map(|f| f.message.as_str()).collect()
}

#[test]
fn a_correct_design_has_no_findings() {
    assert!(check_design(&Project::default()).is_empty());

    let mut project = project();
    add_symbol(&mut project, 1, "R1", Some("basic/Resistor/0603"));
    add_symbol(&mut project, 2, "R2", Some("R_0603/Resistor/0603"));
    add_symbol(&mut project, 3, "R3", None);
    // A part has the reference of its symbol.
    add_part(&mut project, 4, "R1", Some(1), Some("R_0402"));
    add_part(&mut project, 5, "R2", Some(2), Some("R_0603"));
    add_part(&mut project, 6, "H1", None, None);
    add_wire(&mut project, 7, at(1, 0));
    add_track(&mut project, 8, at(0, 1), 1);
    assert_eq!(check_design(&project), []);
}

#[test]
fn finds_references_used_more_than_once() {
    let mut project = Project::default();
    let symbols = [
        "R10", "R2", "R1", "R2", "R10", "R2", "R1", "R?", "R?", "", "",
    ];
    for (number, reference) in symbols.iter().enumerate() {
        add_symbol(&mut project, number as u128, reference, None);
    }
    add_part(&mut project, 100, "C1", None, None);
    add_part(&mut project, 101, "C1", None, None);

    let findings = check_design(&project);
    assert_eq!(
        messages(&findings),
        [
            "reference R1 is used by 2 symbols",
            "reference R2 is used by 3 symbols",
            "reference R10 is used by 2 symbols",
            "reference C1 is used by 2 parts",
        ]
    );
    assert_eq!(findings[1].kind, FindingKind::DuplicateReference);
    assert_eq!(findings[1].ids, [id(1), id(3), id(5)]);
}

#[test]
fn finds_what_points_at_nothing() {
    let mut project = project();
    add_symbol(&mut project, 1, "R1", Some("basic/Resistor/9999"));
    add_symbol(&mut project, 2, "R2", Some("nothing/Resistor/0603"));
    // A group is not a symbol, and a library alone is not one either.
    add_symbol(&mut project, 3, "R3", Some("basic/Resistor"));
    add_symbol(&mut project, 4, "R4", Some("basic"));
    // The library inside a module goes by the name of the module.
    add_symbol(&mut project, 5, "R5", Some("inside/Resistor/0603"));
    add_part(&mut project, 6, "R1", Some(99), Some("R_0201"));

    let findings = check_design(&project);
    use FindingKind::{MissingFootprint, MissingLibrarySymbol, MissingSymbol};
    assert_eq!(
        found(&findings),
        [
            (MissingLibrarySymbol, vec![id(1)]),
            (MissingLibrarySymbol, vec![id(2)]),
            (MissingLibrarySymbol, vec![id(3)]),
            (MissingLibrarySymbol, vec![id(4)]),
            (MissingLibrarySymbol, vec![id(5)]),
            (MissingSymbol, vec![id(6)]),
            (MissingFootprint, vec![id(6)]),
        ]
    );
    assert_eq!(
        findings[0].message,
        "R1: no symbol \"basic/Resistor/9999\" in the libraries"
    );
    assert_eq!(
        findings[5].message,
        "R1: its symbol is not on the schematic"
    );
    assert_eq!(
        findings[6].message,
        "R1: no footprint \"R_0201\" in the libraries"
    );
}

#[test]
fn finds_lines_without_length_or_width() {
    let mut project = Project::default();
    add_wire(&mut project, 1, at(0, 0));
    add_track(&mut project, 2, at(0, 0), 1);
    add_track(&mut project, 3, at(1, 0), 0);
    add_track(&mut project, 4, at(1, 0), -1);

    use FindingKind::{NonPositiveWidth, ZeroLength};
    assert_eq!(
        found(&check_design(&project)),
        [
            (ZeroLength, vec![id(1)]),
            (ZeroLength, vec![id(2)]),
            (NonPositiveWidth, vec![id(3)]),
            (NonPositiveWidth, vec![id(4)]),
        ]
    );
}

#[test]
fn finds_copper_on_layers_that_the_board_does_not_have() {
    let mut project = Project::default();
    let on = |layer| Track {
        to: at(1, 0),
        width: 1,
        layer,
        ..Track::default()
    };
    let board = &mut project.board;
    board.tracks.insert(id(1), on(Layer::Bottom));
    board.tracks.insert(id(2), on(Layer::Inner(2)));
    let via = Via {
        to: Layer::Inner(3),
        ..Via::default()
    };
    board.vias.insert(id(3), via);
    let zone = Zone {
        layers: [Layer::Top, Layer::Inner(1), Layer::Inner(4)].into(),
        ..Zone::default()
    };
    board.zones.insert(id(4), zone);

    use FindingKind::MissingLayer;
    let findings = check_design(&project);
    let missing = [2, 3, 4].map(|number| (MissingLayer, vec![id(number)]));
    assert_eq!(found(&findings), missing);
    let expected = "the board has no layer inner2, which a track is on";
    assert_eq!(findings[0].message, expected);
    let expected = "the board has no layer inner1, which a zone is on";
    assert_eq!(findings[2].message, expected);
    // With all of them it is as it should be.
    project.board.layers = 6;
    assert_eq!(check_design(&project), []);
}

#[test]
fn reports_a_symbol_that_is_not_at_a_quarter_turn() {
    let mut project = project();
    add_symbol(&mut project, 1, "R1", Some("basic/Resistor/0603"));
    add_symbol(&mut project, 2, "R2", Some("basic/Resistor/0603"));
    let symbols = &mut project.schematic.symbols;
    symbols.get_mut(&id(1)).unwrap().turn = 45_000;
    symbols.get_mut(&id(2)).unwrap().turn = 270_000;

    let found = check_design(&project);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, FindingKind::UnsupportedTurn);
    assert_eq!(found[0].ids, [id(1)]);
    assert_eq!(
        found[0].message,
        "R1: turned by 45deg, but pins are placed at quarter turns only"
    );
}
