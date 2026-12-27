//! Putting the boards of designs beside one another, and taking parts out.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use nova_core::{
    Bundle, Command, Contour, Drawing, FIRST_SHEET, Footprint, Id, Ink, InkShape, Label, LabelKind,
    Land, Layer, NetClass, Object, Part, PlacedSymbol, Plane, Point, Project, Schematic, Size,
    Sizes, Track, Via, Wire, Zone,
};
use nova_layout::{JoinError, UpdateOptions, board_of, join_board, update_board};
use nova_parser::parser::sym_parser::parse_sym_str;

const MM: i64 = 1_000_000;

const SYMBOLS: &str = r#"(symbols "std"
  (format 1)
  (symbol "R" :prefix "R" :footprint "TWO"
    (pin 1 :passive :at 0mm -5mm :len 1mm :toward down)
    (pin 2 :passive :at 0mm 5mm :len 1mm :toward up)))"#;

/// How much higher the IDs of another design are once it is in this one.
const FURTHER: u128 = 1000;

fn mm(x: i64, y: i64) -> Point {
    Point {
        x: x * MM,
        y: y * MM,
    }
}

fn id(number: u128) -> Id {
    Id::from_u128(number)
}

/// Two resistors, whose lower pins are joined and whose upper ones are on
/// ground, 10 mm from one another on a board of 30 by 20 mm.
fn design() -> Project {
    let mut project = Project::default();
    project.libraries.symbols = vec![parse_sym_str(SYMBOLS).unwrap()];
    let land = |number: &str, x| Land {
        number: number.into(),
        at: mm(x, 0),
        size: Size {
            width: MM,
            height: MM,
        },
        ..Land::default()
    };
    project.libraries.footprints.push(Footprint {
        name: "TWO".into(),
        lands: vec![land("1", -2), land("2", 2)],
        ..Footprint::default()
    });
    let schematic = &mut project.schematic;
    for number in 1..=2 {
        let at = mm(number as i64 * 10, 0);
        let symbol = PlacedSymbol {
            sheet: FIRST_SHEET,
            lib: Some("std/R".into()),
            reference: format!("R{number}"),
            at,
            ..PlacedSymbol::default()
        };
        schematic.symbols.insert(id(number), symbol);
        let label = Label {
            sheet: FIRST_SHEET,
            name: "GND".into(),
            kind: LabelKind::Ground,
            at: mm(number as i64 * 10, -5),
        };
        schematic.labels.insert(id(10 + number), label);
        let nets = [("1", "GND"), ("2", "N_R1_2")];
        let part = Part {
            symbol: Some(id(number)),
            footprint: Some("TWO".into()),
            reference: format!("R{number}"),
            at,
            nets: nets.map(|(land, net)| (land.into(), net.into())).into(),
            ..Part::default()
        };
        project.board.parts.insert(id(30 + number), part);
    }
    let wire = Wire {
        sheet: FIRST_SHEET,
        from: mm(10, 5),
        to: mm(20, 5),
    };
    schematic.wires.insert(id(20), wire);
    project.board.outline = Some(Contour::rectangle(mm(0, -10), mm(30, 10)));
    let update = update_board(&project, UpdateOptions::default());
    assert_eq!(update.changes, []);
    project
}

fn track(net: &str, from: Point, to: Point) -> Track {
    Track {
        from,
        to,
        width: MM / 4,
        net: Some(net.into()),
        ..Track::default()
    }
}

/// A design with copper on its board: a track between the lower pins, one from
/// ground to a via, a zone on ground around all, and `H1`, which is on the
/// board only.
fn supply() -> Project {
    let mut project = design();
    let board = &mut project.board;
    let tracks = [
        track("N_R1_2", mm(12, 0), mm(22, 0)),
        track("GND", mm(8, 0), mm(8, 4)),
        track("TEST", mm(1, 0), mm(2, 0)),
    ];
    for (number, track) in (40..).zip(tracks) {
        board.tracks.insert(id(number), track);
    }
    let via = Via {
        at: mm(8, 4),
        size: MM,
        drill: MM / 2,
        net: Some("GND".into()),
        ..Via::default()
    };
    board.vias.insert(id(50), via);
    let zone = Zone {
        contour: Contour::rectangle(mm(1, -9), mm(29, 9)),
        layers: [Layer::Bottom].into(),
        net: Some("GND".into()),
        ..Zone::default()
    };
    board.zones.insert(id(51), zone);
    let hole = Part {
        footprint: Some("TWO".into()),
        reference: "H1".into(),
        at: mm(5, 7),
        nets: [("1".to_string(), "GND".to_string())].into(),
        ..Part::default()
    };
    board.parts.insert(id(52), hole);
    project
}

/// The sheet of one design with that of another one on it, whose parts are
/// called `R3` and `R4`, and what the symbols of that are here.
fn with_sheet(own: &Project, other: &Project) -> (Project, HashMap<Id, Id>) {
    let mut project = own.clone();
    let further = |id: &Id| Id::from_u128(id.as_u128() + FURTHER);
    let Schematic {
        symbols,
        labels,
        wires,
        ..
    } = &other.schematic;
    let schematic = &mut project.schematic;
    let below = |at: Point| Point {
        y: at.y + 100 * MM,
        ..at
    };
    for (number, (id, symbol)) in (3..).zip(symbols) {
        let symbol = PlacedSymbol {
            reference: format!("R{number}"),
            at: below(symbol.at),
            ..symbol.clone()
        };
        schematic.symbols.insert(further(id), symbol);
    }
    for (id, label) in labels {
        let at = below(label.at);
        let label = Label {
            at,
            ..label.clone()
        };
        schematic.labels.insert(further(id), label);
    }
    for (id, wire) in wires {
        let (from, to) = (below(wire.from), below(wire.to));
        schematic
            .wires
            .insert(further(id), Wire { from, to, ..*wire });
    }
    let ids = symbols.keys().map(|id| (*id, further(id)));
    (project, ids.collect())
}

fn join(own: &Project, other: &Project, name: &str) -> Result<Project, JoinError> {
    let (mut project, symbols) = with_sheet(own, other);
    for command in join_board(&project, other, &symbols, name)? {
        command.apply(&mut project).unwrap();
    }
    Ok(project)
}

/// The parts of a board by their references.
fn parts(project: &Project) -> BTreeMap<&str, &Part> {
    let parts = project.board.parts.values();
    parts.map(|part| (part.reference.as_str(), part)).collect()
}

/// The nets of the lands of a part.
fn nets(part: &Part) -> Vec<&str> {
    part.nets.values().map(String::as_str).collect()
}

#[test]
fn a_board_comes_with_all_that_is_on_it() {
    let (own, other) = (design(), supply());
    let project = join(&own, &other, "Supply").unwrap();
    let all = parts(&project);
    let names: Vec<&str> = all.keys().copied().collect();
    assert_eq!(names, ["H1", "R1", "R2", "R3", "R4"]);
    // Right of the board, which ends at 30, with the zone first.
    assert_eq!(all["R3"].at, mm(44, -1));
    assert_eq!(all["R4"].at, mm(54, -1));
    assert_eq!(all["H1"].at, mm(39, 6));
    assert_eq!(all["R3"].symbol, Some(id(1 + FURTHER)));
    assert_eq!(nets(all["R3"]), ["GND", "N_R3_2"]);
    assert_eq!(nets(all["R1"]), ["GND", "N_R1_2"]);
    assert_eq!(nets(all["H1"]), ["GND"]);

    let board = &project.board;
    let tracks: BTreeSet<_> = (board.tracks.values())
        .map(|track| (track.net.as_deref().unwrap(), track.from.x))
        .collect();
    let expected = [("GND", 42 * MM), ("N_R3_2", 46 * MM), ("TEST", 35 * MM)];
    assert_eq!(tracks, expected.into());
    assert!(board.vias.values().all(|via| via.at == mm(42, 3)));
    assert_eq!(board.zones.len(), 1);
    assert_eq!(board.outline, own.board.outline);
    let group = board.groups.values().next().unwrap();
    assert_eq!((group.name.as_str(), group.members.len()), ("Supply", 8));
    // The schematic says nothing else about the board.
    let update = update_board(&project, UpdateOptions::default());
    assert_eq!(update.changes, []);

    // What nothing on the sheets is on has a name of its own the next time.
    let again = join_board(&project, &other, &HashMap::new(), "Supply").unwrap();
    let mut twice = project.clone();
    for command in &again {
        command.apply(&mut twice).unwrap();
    }
    let test = |net: &str| {
        let mut tracks = twice.board.tracks.values();
        tracks.any(|track| track.net.as_deref() == Some(net))
    };
    assert!(test("TEST") && test("TEST_2") && test("N_R1_2_2"));
    assert!(parts(&twice).contains_key("H2") && parts(&twice).contains_key("R5"));
    let groups: BTreeSet<&str> = (twice.board.groups.values())
        .map(|group| group.name.as_str())
        .collect();
    assert_eq!(groups, ["Supply", "Supply 2"].into());
}

#[test]
fn a_part_that_only_has_the_name_of_its_symbol_is_joined_with_it() {
    let (own, mut other) = (design(), supply());
    for part in other.board.parts.values_mut() {
        part.symbol = None;
    }
    let project = join(&own, &other, "Supply").unwrap();
    assert_eq!(parts(&project)["R4"].symbol, Some(id(2 + FURTHER)));
    assert_eq!(parts(&project)["H1"].symbol, None);
}

#[test]
fn a_board_needs_the_layers_of_what_comes() {
    let (own, mut other) = (design(), supply());
    other.board.layers = 6;
    assert!(join(&own, &other, "").is_ok());
    let zone = other.board.zones.get_mut(&id(51)).unwrap();
    zone.layers = [Layer::Inner(2)].into();
    let error = join(&own, &other, "").unwrap_err();
    assert_eq!(
        error,
        JoinError::Layers {
            needed: 4,
            there: 2
        }
    );
    assert_eq!(
        error.to_string(),
        "it needs 4 layers of copper, and this board has 2"
    );

    // An empty board gets them, and the rules, and nothing is moved.
    other.board.rules.limits.clearance = MM / 5;
    let project = join(&Project::default(), &other, "").unwrap();
    assert_eq!(project.board.layers, 6);
    assert_eq!(project.board.rules, other.board.rules);
    assert_eq!(project.board.outline, None);
    assert_eq!(parts(&project)["R3"].at, mm(10, 0));
    let group = project.board.groups.values().next().unwrap();
    assert_eq!(group.name, "Group 1");

    // Rules that were made for it stay.
    let mut own = Project::default();
    own.board.rules.limits.width = MM;
    let project = join(&own, &other, "").unwrap();
    assert_eq!(project.board.layers, 6);
    assert_eq!(project.board.rules, own.board.rules);
}

/// A class with tracks of this width.
fn class(name: &str, nets: &[&str], width: i64) -> NetClass {
    NetClass {
        name: name.into(),
        nets: nets.iter().map(|net| net.to_string()).collect(),
        sizes: Sizes {
            width,
            ..Sizes::default()
        },
    }
}

#[test]
fn nets_come_with_their_classes() {
    let (mut own, mut other) = (design(), supply());
    other.board.rules.classes = vec![
        class("fast", &["N_*"], MM),
        class("power", &["GND"], 2 * MM),
        class("test", &["TEST"], 3 * MM),
        class("idle", &["NOTHING"], MM),
    ];
    own.board.rules.classes = vec![
        class("ground", &["GND"], 5 * MM),
        class("test", &["A"], 6 * MM),
    ];
    let project = join(&own, &other, "Supply").unwrap();
    let rules = &project.board.rules;
    assert_eq!(
        rules.classes,
        [
            class("ground", &["GND"], 5 * MM),
            class("test", &["A", "TEST"], 6 * MM),
            class("fast", &["N_R3_2"], MM),
        ]
    );
}

#[test]
fn an_empty_board_adds_nothing() {
    let (own, mut other) = (design(), design());
    let outline = other.board.outline.take();
    other.board = Default::default();
    other.board.outline = outline;
    let (project, symbols) = with_sheet(&own, &other);
    assert_eq!(join_board(&project, &other, &symbols, "A"), Ok(Vec::new()));
}

#[test]
fn a_part_of_a_board_has_what_is_between_its_parts() {
    let mut whole = supply();
    let board = &mut whole.board;
    board.rules.classes = vec![class("fast", &["N_*"], MM), class("test", &["TEST"], MM)];
    let text = Drawing {
        plane: Plane::Note,
        ink: Ink {
            shape: InkShape::Line {
                from: mm(0, 0),
                to: mm(1, 0),
            },
            width: MM / 10,
        },
        net: None,
    };
    board.drawings.insert(id(60), text);
    let group = |members: &[u128]| Bundle {
        name: "Both".into(),
        members: members.iter().map(|number| id(*number)).collect(),
        ..Bundle::default()
    };
    board.groups.insert(id(61), group(&[31, 52, 60]));

    let both = HashMap::from([(id(1), id(71)), (id(2), id(72))]);
    let part = board_of(&whole, &both);
    assert_eq!(part.parts.len(), 2);
    assert_eq!(part.parts[&id(31)].symbol, Some(id(71)));
    // Ground goes on to `H1`, and the zone is around more than the parts.
    let tracks: Vec<&Id> = part.tracks.keys().collect();
    assert_eq!(tracks, [&id(40)]);
    assert_eq!((part.vias.len(), part.zones.len()), (0, 0));
    assert_eq!((part.outline.as_ref(), part.drawings.len()), (None, 1));
    assert_eq!(part.groups[&id(61)], group(&[31, 60]));
    assert_eq!(part.rules.classes, [class("fast", &["N_R1_2"], MM)]);

    // Alone, a part has no copper to another one.
    let one = board_of(&whole, &HashMap::from([(id(2), id(2))]));
    assert_eq!((one.parts.len(), one.tracks.len()), (1, 0));
    assert!(one.groups.is_empty() && one.drawings.is_empty());

    // It can be put into a design again.
    let mut other = design();
    other.board = part;
    let symbols = other.board.parts.values_mut().zip([1, 2]);
    symbols.for_each(|(part, number)| part.symbol = Some(id(number)));
    let project = join(&design(), &other, "Part").unwrap();
    assert_eq!(parts(&project).len(), 4);
    let objects = join_board(&project, &other, &HashMap::new(), "").unwrap();
    let is_group = |command: &Command| matches!(command, Command::Add(_, Object::BoardGroup(_)));
    assert_eq!(
        objects.iter().filter(|command| is_group(command)).count(),
        1
    );
}
