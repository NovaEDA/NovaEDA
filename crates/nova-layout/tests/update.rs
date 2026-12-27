//! Bringing the board up to date with the schematic.

use std::collections::{BTreeMap, BTreeSet};

use nova_core::{
    Area, Block, Contour, FIRST_SHEET, Footprint, History, Id, Label, LabelKind, Land, Layer,
    NetClass, Part, PlacedSymbol, Point, Project, Sheet, Side, Size, Sizes, Track, Via, Wire, Zone,
    id_in, number_copies,
};
use nova_layout::{BoardUpdate, Place, UpdateOptions, area_of, footprint_marks, update_board};
use nova_parser::parser::sym_parser::parse_sym_str;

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

const ALL: UpdateOptions = UpdateOptions {
    removes: true,
    keeps_footprints: false,
};

const SYMBOLS: &str = r#"(symbols "std"
  (format 1)
  (symbol "R" :prefix "R" :footprint "R_0603"
    (pin 1 :passive :at 0mm -5mm :len 1mm :toward down)
    (pin 2 :passive :at 0mm 5mm :len 1mm :toward up))
  (symbol "X" :prefix "X"
    (pin 1 :passive :at 0mm 0mm :len 1mm :toward down)))"#;

fn symbol(reference: &str, x: i64) -> PlacedSymbol {
    PlacedSymbol {
        sheet: FIRST_SHEET,
        lib: Some("std/R".into()),
        unit: None,
        reference: reference.into(),
        value: String::new(),
        footprint: None,
        fields: Default::default(),
        at: mm(x, 0),
        turn: 0,
        flip: false,
        build: Default::default(),
        spice: Default::default(),
        swaps: Default::default(),
    }
}

fn label(name: &str, at: Point) -> Label {
    Label {
        sheet: FIRST_SHEET,
        name: name.into(),
        kind: LabelKind::Signal,
        at,
    }
}

/// `R1`, `R2` and `R3` in a row: a wire joins the lower pins of the first two,
/// `SDA` is on the upper pins of all, and the lower one of `R3` is open.
fn project() -> Project {
    let mut project = Project::default();
    project
        .libraries
        .symbols
        .push(parse_sym_str(SYMBOLS).unwrap());
    for (name, width) in [("R_0603", 1), ("R_1206", 3)] {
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
            name: name.into(),
            lands: vec![land("1", -width), land("2", width)],
            ..Footprint::default()
        });
    }
    for number in 1..=3 {
        let x = number as i64 * 10;
        let symbols = &mut project.schematic.symbols;
        symbols.insert(id(number), symbol(&format!("R{number}"), x));
        let sda = label("SDA", mm(x, -5));
        project.schematic.labels.insert(id(10 + number), sda);
    }
    let wire = Wire {
        sheet: FIRST_SHEET,
        from: mm(10, 5),
        to: mm(20, 5),
    };
    project.schematic.wires.insert(id(20), wire);
    project
}

fn apply(project: &mut Project, options: UpdateOptions) -> BoardUpdate {
    let update = update_board(project, options);
    if let Some(step) = &update.step {
        let mut history = History::default();
        (history.execute_group(project, step.name.clone(), step.commands.clone())).unwrap();
    }
    update
}

/// The project with its board up to date.
fn laid_out() -> Project {
    let mut project = project();
    apply(&mut project, ALL);
    project
}

fn part<'p>(project: &'p Project, reference: &str) -> &'p Part {
    let mut parts = project.board.parts.values();
    (parts.find(|part| part.reference == reference)).expect("the part is on the board")
}

fn part_mut<'p>(project: &'p mut Project, reference: &str) -> &'p mut Part {
    let mut parts = project.board.parts.values_mut();
    (parts.find(|part| part.reference == reference)).expect("the part is on the board")
}

fn nets<'p>(project: &'p Project, reference: &str) -> Vec<(&'p str, &'p str)> {
    let nets = part(project, reference).nets.iter();
    nets.map(|(land, net)| (land.as_str(), net.as_str()))
        .collect()
}

/// What an update changes.
fn said(update: &BoardUpdate) -> Vec<&str> {
    (update.changes.iter())
        .map(|change| change.what.as_str())
        .collect()
}

#[test]
fn new_parts_come_beside_the_board() {
    let mut project = project();
    project.board.outline = Some(Contour::rectangle(mm(0, 0), mm(50, 40)));
    let update = apply(&mut project, ALL);
    assert_eq!(
        said(&update),
        ["Add R1 (R_0603)", "Add R2 (R_0603)", "Add R3 (R_0603)"]
    );
    assert_eq!(update.step.unwrap().name, "Update the board");
    assert_eq!(update.added.len(), 3);
    assert!(
        update
            .added
            .iter()
            .all(|id| project.board.parts.contains_key(id))
    );

    let r1 = part(&project, "R1");
    assert_eq!(r1.symbol, Some(id(1)));
    assert_eq!(r1.footprint.as_deref(), Some("R_0603"));
    assert_eq!((r1.side, r1.turn), (Side::Top, 0));
    assert!(r1.caption.is_some());
    assert_eq!(nets(&project, "R1"), [("1", "SDA"), ("2", "N_R1_2")]);
    assert_eq!(nets(&project, "R2"), [("1", "SDA"), ("2", "N_R1_2")]);
    // Nothing is on the other pin, so it needs no net.
    assert_eq!(nets(&project, "R3"), [("1", "SDA")]);

    let footprint = project.libraries.footprint("R_0603").unwrap();
    let areas: Vec<Area> = (project.board.parts.values())
        .map(|part| area_of(&footprint_marks(footprint, &Place::from(part))).unwrap())
        .collect();
    for (number, a) in areas.iter().enumerate() {
        assert!(a.from.x > mm(50, 0).x, "{a:?} is on the board");
        for b in &areas[number + 1..] {
            let apart =
                a.to.x < b.from.x || b.to.x < a.from.x || a.to.y < b.from.y || b.to.y < a.from.y;
            assert!(apart, "{a:?} and {b:?}");
        }
    }
}

#[test]
fn a_board_that_is_up_to_date_needs_nothing() {
    let project = laid_out();
    let update = update_board(&project, ALL);
    assert_eq!(said(&update), [""; 0]);
    assert!(update.step.is_none() && update.problems.is_empty());
}

#[test]
fn many_new_parts_are_put_in_rows() {
    let mut project = project();
    for number in 100..200 {
        let symbols = &mut project.schematic.symbols;
        symbols.insert(
            id(number),
            symbol(&format!("R{number}"), number as i64 * 10),
        );
    }
    apply(&mut project, ALL);
    let at = |along: fn(&Part) -> i64| {
        let places: BTreeSet<i64> = project.board.parts.values().map(along).collect();
        (
            places.len(),
            places.last().unwrap() - places.first().unwrap(),
        )
    };
    let ((columns, width), (rows, height)) = (at(|part| part.at.x), at(|part| part.at.y));
    assert!(columns > 3 && rows > 3, "{columns} by {rows}");
    assert!(
        width < 3 * height && height < 3 * width,
        "{width} by {height}"
    );
}

#[test]
fn known_parts_stay_where_they_are() {
    let mut project = laid_out();
    let r1 = part_mut(&mut project, "R1");
    (r1.at, r1.turn, r1.side) = (mm(7, 8), 90_000, Side::Bottom);
    let symbols = &mut project.schematic.symbols;
    symbols.get_mut(&id(1)).unwrap().reference = "R9".into();
    symbols.get_mut(&id(1)).unwrap().footprint = Some("R_1206".into());
    let update = apply(&mut project, ALL);
    assert_eq!(
        said(&update),
        [
            "Rename R1 to R9",
            "Change the footprint of R9 from R_0603 to R_1206"
        ]
    );
    let r9 = part(&project, "R9");
    assert_eq!((r9.at, r9.turn, r9.side), (mm(7, 8), 90_000, Side::Bottom));
    assert_eq!(r9.footprint.as_deref(), Some("R_1206"));
    assert!(update.added.is_empty());
    // The net that is named after its first pin kept its name.
    assert_eq!(nets(&project, "R9"), [("1", "SDA"), ("2", "N_R1_2")]);
}

#[test]
fn footprints_can_be_kept() {
    let mut project = laid_out();
    part_mut(&mut project, "R1").footprint = Some("R_1206".into());
    let keeping = UpdateOptions {
        keeps_footprints: true,
        ..ALL
    };
    assert_eq!(update_board(&project, keeping).changes, []);
    assert_eq!(update_board(&project, ALL).changes.len(), 1);
}

#[test]
fn parts_without_their_symbol_go_only_if_asked_for() {
    let mut project = laid_out();
    // One that was put on the board by itself is not from the schematic.
    let hole = Part {
        reference: "H1".into(),
        ..Part::default()
    };
    project.board.parts.insert(id(500), hole);
    project.schematic.symbols.remove(&id(3));
    let keeping = UpdateOptions {
        removes: false,
        ..ALL
    };
    assert_eq!(update_board(&project, keeping).changes, []);
    let update = apply(&mut project, ALL);
    assert_eq!(said(&update), ["Remove R3"]);
    assert!(update.changes[0].part.is_some());
    let left: Vec<&str> = (project.board.parts.values())
        .map(|part| part.reference.as_str())
        .collect();
    assert_eq!(left.len(), 3);
    assert!(left.contains(&"H1") && !left.contains(&"R3"));
}

#[test]
fn a_part_that_names_no_symbol_is_found_by_its_reference() {
    let mut project = laid_out();
    let r2 = part_mut(&mut project, "R2");
    r2.symbol = None;
    let at = r2.at;
    let update = apply(&mut project, ALL);
    assert_eq!(said(&update), ["Join R2 with its symbol"]);
    assert_eq!(project.board.parts.len(), 3);
    assert_eq!(part(&project, "R2").symbol, Some(id(2)));
    assert_eq!(part(&project, "R2").at, at);
}

#[test]
fn copper_goes_with_the_net_of_its_pads() {
    let mut project = laid_out();
    let sda = Some("SDA".to_string());
    let track = |net: &Option<String>| Track {
        to: mm(1, 1),
        width: MM,
        net: net.clone(),
        ..Track::default()
    };
    let other = Some("OTHER".to_string());
    project.board.tracks.insert(id(100), track(&sda));
    project.board.tracks.insert(id(101), track(&other));
    let via = Via {
        net: sda.clone(),
        ..Via::default()
    };
    project.board.vias.insert(id(102), via);
    let zone = Zone {
        net: sda.clone(),
        layers: BTreeSet::from([Layer::Top]),
        ..Zone::default()
    };
    project.board.zones.insert(id(103), zone);
    project.board.rules.classes.push(NetClass {
        name: "Bus".into(),
        sizes: Sizes::default(),
        nets: vec!["SDA".into()],
    });
    for label in project.schematic.labels.values_mut() {
        label.name = "DATA".into();
    }
    let update = apply(&mut project, ALL);
    assert_eq!(
        said(&update),
        [
            "Change the net of R1.1 from SDA to DATA",
            "Change the net of R2.1 from SDA to DATA",
            "Change the net of R3.1 from SDA to DATA",
            "Rename the net SDA to DATA on 3 things"
        ]
    );
    let board = &project.board;
    let data = Some("DATA".to_string());
    assert_eq!(board.tracks[&id(100)].net, data);
    assert_eq!(board.tracks[&id(101)].net, other);
    assert_eq!(board.vias[&id(102)].net, data);
    assert_eq!(board.zones[&id(103)].net, data);
    assert_eq!(board.rules.classes[0].nets, ["DATA"]);
    assert_eq!(update_board(&project, ALL).changes, []);
}

#[test]
fn parts_of_the_board_alone_go_with_their_nets_too() {
    let mut project = laid_out();
    project.schematic.symbols.remove(&id(3));
    let point = Part {
        reference: "TP1".into(),
        nets: [("1".to_string(), "SDA".to_string())].into(),
        ..Part::default()
    };
    project.board.parts.insert(id(500), point);
    for label in project.schematic.labels.values_mut() {
        label.name = "DATA".into();
    }
    // One of these parts goes in the same step.
    let mut kept = project.clone();
    apply(&mut project, ALL);
    assert_eq!(nets(&project, "TP1"), [("1", "DATA")]);
    assert_eq!(project.board.parts.len(), 3);
    let keeping = UpdateOptions {
        removes: false,
        ..ALL
    };
    apply(&mut kept, keeping);
    assert_eq!(nets(&kept, "R3"), [("1", "DATA")]);
}

#[test]
fn copper_keeps_a_net_that_is_still_there() {
    let mut project = laid_out();
    let track = Track {
        to: mm(1, 1),
        width: MM,
        net: Some("SDA".into()),
        ..Track::default()
    };
    project.board.tracks.insert(id(100), track);
    // Only one of three pads leaves the net.
    project.schematic.labels.get_mut(&id(13)).unwrap().name = "SCL".into();
    let update = apply(&mut project, ALL);
    assert_eq!(said(&update), ["Change the net of R3.1 from SDA to SCL"]);
    assert_eq!(project.board.tracks[&id(100)].net.as_deref(), Some("SDA"));
}

#[test]
fn nets_without_a_label_keep_the_name_that_the_board_has() {
    let mut project = laid_out();
    for reference in ["R1", "R2"] {
        let nets = &mut part_mut(&mut project, reference).nets;
        nets.insert("2".into(), "Net-(R1-Pad2)".into());
    }
    // So does the net of a pad that is alone.
    let alone = "unconnected-(R3-Pad2)";
    let nets = &mut part_mut(&mut project, "R3").nets;
    nets.insert("2".into(), alone.into());
    assert_eq!(update_board(&project, ALL).changes, []);

    // One more pin joins; the net keeps its name.
    let wire = Wire {
        sheet: FIRST_SHEET,
        from: mm(20, 5),
        to: mm(30, 5),
    };
    project.schematic.wires.insert(id(21), wire);
    let update = apply(&mut project, ALL);
    assert_eq!(
        said(&update),
        [format!(
            "Change the net of R3.2 from {alone} to Net-(R1-Pad2)"
        )]
    );
    // A pad that comes off it does not stay in it.
    project.schematic.wires.remove(&id(21));
    let update = apply(&mut project, ALL);
    let gone = "Take R3.2 out of the net Net-(R1-Pad2)";
    assert_eq!(said(&update), [gone]);
    assert_eq!(project.board.parts.len(), 3);
}

#[test]
fn a_split_net_gets_a_name_for_each_side() {
    let mut project = project();
    // R1.2 and R2.2 are joined; so are now R3.2 and R4.2.
    project.schematic.symbols.insert(id(4), symbol("R4", 40));
    let wire = |from, to| Wire {
        sheet: FIRST_SHEET,
        from: mm(from, 5),
        to: mm(to, 5),
    };
    project.schematic.wires.insert(id(21), wire(20, 30));
    project.schematic.wires.insert(id(22), wire(30, 40));
    apply(&mut project, ALL);
    assert_eq!(nets(&project, "R4")[0], ("2", "N_R1_2"));
    project.schematic.wires.remove(&id(21));
    apply(&mut project, ALL);
    let of = |reference: &str| part(&project, reference).nets["2"].clone();
    assert_eq!((of("R1"), of("R2")), ("N_R1_2".into(), "N_R1_2".into()));
    assert_eq!(of("R3"), of("R4"));
    assert_ne!(of("R3"), of("R1"));
}

#[test]
fn what_cannot_be_placed_is_said() {
    let mut project = project();
    let mut bare = symbol("X1", 50);
    bare.lib = Some("std/X".into());
    project.schematic.symbols.insert(id(5), bare);
    let mut unknown = symbol("R7", 60);
    unknown.footprint = Some("NOWHERE".into());
    project.schematic.symbols.insert(id(7), unknown);
    let update = apply(&mut project, ALL);
    assert_eq!(update.changes.len(), 3);
    assert_eq!(
        update.problems,
        [
            "R7: no footprint \"NOWHERE\" in the libraries",
            "X1: it has no footprint"
        ]
    );
    assert_eq!(project.board.parts.len(), 3);
}

/// The project with `R1` to `R3` on a sheet of their own, which the blocks 101
/// and 102 show.
fn twice() -> Project {
    let mut project = project();
    let sheet = Sheet::new("Channel", "sheets/Channel.nva_sch");
    let schematic = &mut project.schematic;
    let symbols = schematic.symbols.values_mut();
    symbols.for_each(|symbol| symbol.sheet = sheet.id);
    let labels = schematic.labels.values_mut();
    labels.for_each(|label| label.sheet = sheet.id);
    let wires = schematic.wires.values_mut();
    wires.for_each(|wire| wire.sheet = sheet.id);
    for (number, name) in [(101, "Left"), (102, "Right")] {
        let block = Block {
            sheet: FIRST_SHEET,
            file: sheet.file.clone(),
            name: name.into(),
            at: mm(0, number as i64),
            size: Size {
                width: MM,
                height: MM,
            },
            pins: Vec::new(),
            references: BTreeMap::new(),
            build: Default::default(),
        };
        schematic.blocks.insert(id(number), block);
    }
    schematic.sheets.push(sheet);
    for command in number_copies(&project, &project.schematic.clone()) {
        command.apply(&mut project).unwrap();
    }
    project
}

#[test]
fn a_sheet_that_is_used_twice_has_its_parts_twice() {
    let mut project = twice();
    let update = apply(&mut project, ALL);
    assert_eq!(update.problems, [""; 0]);
    assert_eq!(project.board.parts.len(), 6);
    assert_eq!(part(&project, "R1").symbol, Some(id_in(&[id(101)], id(1))));
    assert_eq!(part(&project, "R4").symbol, Some(id_in(&[id(102)], id(1))));
    assert_eq!(nets(&project, "R1")[0], ("1", "Left/SDA"));
    assert_eq!(nets(&project, "R4")[0], ("1", "Right/SDA"));
    assert_ne!(nets(&project, "R1")[1], nets(&project, "R4")[1]);
    let update = update_board(&project, ALL);
    assert_eq!(said(&update), [""; 0]);
}

#[test]
fn a_part_whose_symbol_was_made_anew_is_found_by_its_reference() {
    let mut project = laid_out();
    let symbols = &mut project.schematic.symbols;
    let r3 = symbols.remove(&id(3)).unwrap();
    symbols.insert(id(30), r3);
    let at = part(&project, "R3").at;
    let update = apply(&mut project, ALL);
    assert_eq!(said(&update), ["Join R3 with its symbol"]);
    assert_eq!(project.board.parts.len(), 3);
    let r3 = part(&project, "R3");
    assert_eq!((r3.symbol, r3.at), (Some(id(30)), at));
}
