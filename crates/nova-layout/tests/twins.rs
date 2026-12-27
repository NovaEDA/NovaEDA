//! Copying how a block is laid out to others that show the same sheet.

use std::collections::{BTreeMap, BTreeSet};

use nova_core::{
    Block, Contour, FIRST_SHEET, Footprint, History, Id, Label, LabelKind, Land, Layer, Part,
    PlacedSymbol, Point, Project, Sheet, Side, Size, Track, Via, Wire, Zone, number_copies,
};
use nova_layout::{Twin, UpdateOptions, copy_layout, twins, update_board};
use nova_parser::parser::sym_parser::parse_sym_str;

const MM: i64 = 1_000_000;

const SYMBOLS: &str = r#"(symbols "std"
  (format 1)
  (symbol "R" :prefix "R" :footprint "TWO"
    (pin 1 :passive :at 0mm -5mm :len 1mm :toward down)
    (pin 2 :passive :at 0mm 5mm :len 1mm :toward up)))"#;

fn mm(x: i64, y: i64) -> Point {
    Point {
        x: x * MM,
        y: y * MM,
    }
}

fn id(number: u128) -> Id {
    Id::from_u128(number)
}

/// The nets of the parts in the block `Left`.
const INNER: &str = "N_R1_2";
const GROUND: &str = "GND";

/// A sheet with `R1` and `R2`, whose lower pins are joined and whose upper ones
/// are on ground, in the blocks `Left`, `Right` and `Third`. Its parts are on
/// the board beside each other, and those of `Left` are laid out: `R1` at
/// 10, 10 and `R2` 5 mm below, turned, on the back.
fn project() -> Project {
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
    let sheet = Sheet::new("Channel", "sheets/Channel.nva_sch");
    let schematic = &mut project.schematic;
    for number in 1..=2 {
        let x = number as i64 * 10;
        let symbol = PlacedSymbol {
            sheet: sheet.id,
            lib: Some("std/R".into()),
            unit: None,
            reference: format!("R{number}"),
            value: String::new(),
            footprint: None,
            fields: Default::default(),
            at: mm(x, 0),
            turn: 0,
            flip: false,
            build: Default::default(),
            spice: Default::default(),
            swaps: Default::default(),
        };
        schematic.symbols.insert(id(number), symbol);
        let label = Label {
            sheet: sheet.id,
            name: GROUND.into(),
            kind: LabelKind::Power,
            at: mm(x, -5),
        };
        schematic.labels.insert(id(10 + number), label);
    }
    let wire = Wire {
        sheet: sheet.id,
        from: mm(10, 5),
        to: mm(20, 5),
    };
    schematic.wires.insert(id(20), wire);
    for (number, name) in [(101, "Left"), (102, "Right"), (103, "Third")] {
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
    let before = project.schematic.clone();
    for command in number_copies(&project, &before) {
        command.apply(&mut project).unwrap();
    }
    let step = update_board(&project, UpdateOptions::default()).step;
    for command in step.unwrap().commands {
        command.apply(&mut project).unwrap();
    }
    put(&mut project, "R1", mm(10, 10), 0, Side::Top);
    put(&mut project, "R2", mm(10, 15), 90_000, Side::Bottom);
    // Those of the other blocks have one part where it is to be.
    put(&mut project, "R3", mm(50, 10), 0, Side::Top);
    let inner = part(&project, "R1").nets["2"].clone();
    assert_eq!(inner, INNER);

    let track = |from, to, layer, net: &str| Track {
        from,
        to,
        width: MM / 4,
        layer,
        net: Some(net.into()),
    };
    let board = &mut project.board;
    let tracks = [
        track(mm(12, 10), mm(12, 13), Layer::Top, INNER),
        track(mm(12, 13), mm(10, 13), Layer::Bottom, INNER),
        // Between the parts, and to somewhere else.
        track(mm(9, 10), mm(9, 14), Layer::Top, GROUND),
        track(mm(8, 10), mm(0, 10), Layer::Top, GROUND),
    ];
    for (number, track) in tracks.into_iter().enumerate() {
        board.tracks.insert(id(201 + number as u128), track);
    }
    let via = Via {
        at: mm(12, 13),
        size: MM,
        drill: MM / 2,
        net: Some(INNER.into()),
        ..Via::default()
    };
    board.vias.insert(id(210), via);
    let zone = Zone {
        net: Some(GROUND.into()),
        layers: BTreeSet::from([Layer::Top]),
        contour: Contour::rectangle(mm(0, 0), mm(100, 100)),
        ..Zone::default()
    };
    board.zones.insert(id(220), zone);
    project
}

fn id_of(project: &Project, reference: &str) -> Id {
    let mut parts = project.board.parts.iter();
    let found = parts.find(|(_, part)| part.reference == reference);
    *found.expect("the part is on the board").0
}

fn part<'p>(project: &'p Project, reference: &str) -> &'p Part {
    &project.board.parts[&id_of(project, reference)]
}

fn put(project: &mut Project, reference: &str, at: Point, turn: u32, side: Side) {
    let id = id_of(project, reference);
    let part = project.board.parts.get_mut(&id).unwrap();
    (part.at, part.turn, part.side) = (at, turn, side);
}

/// The twin of the block `Left` with this title.
fn twin(project: &Project, title: &str) -> Twin {
    let mut twins = twins(project, id_of(project, "R1")).into_iter();
    twins.find(|twin| twin.to_title == title).unwrap()
}

/// Copies what `Left` looks like to another block. Returns the step's name.
fn copy(project: &mut Project, titles: &[&str]) -> Option<String> {
    let to: Vec<Twin> = titles.iter().map(|title| twin(project, title)).collect();
    let step = copy_layout(project, id_of(project, "R1"), &to)?;
    let mut history = History::default();
    (history.execute_group(project, step.name.clone(), step.commands)).unwrap();
    Some(step.name)
}

/// The tracks of a net as `from to layer`, in millimeters.
fn tracks(project: &Project, net: &str) -> BTreeSet<String> {
    let tracks = project.board.tracks.values();
    let tracks = tracks.filter(|track| track.net.as_deref() == Some(net));
    let shown = |at: Point| format!("{},{}", at.x / MM, at.y / MM);
    let shown =
        |track: &Track| format!("{} {} {}", shown(track.from), shown(track.to), track.layer);
    tracks.map(shown).collect()
}

#[test]
fn a_part_knows_the_twins_of_its_block() {
    let project = project();
    let of = |reference| -> Vec<(String, String)> {
        let twins = twins(&project, id_of(&project, reference)).into_iter();
        twins.map(|twin| (twin.title, twin.to_title)).collect()
    };
    let pair = |from: &str, to: &str| (from.to_string(), to.to_string());
    assert_eq!(of("R1"), [pair("Left", "Right"), pair("Left", "Third")]);
    assert_eq!(of("R4"), [pair("Right", "Left"), pair("Right", "Third")]);
    assert_eq!(twins(&project, id(9999)), []);
}

#[test]
fn parts_and_copper_are_copied_beside_the_first_part() {
    let mut project = project();
    let name = copy(&mut project, &["Right"]);
    assert_eq!(name.as_deref(), Some("Copy the layout of Left to Right"));
    // The part that stands for the one it was asked for stays.
    let (r3, r4) = (part(&project, "R3"), part(&project, "R4"));
    assert_eq!((r3.at, r3.turn, r3.side), (mm(50, 10), 0, Side::Top));
    assert_eq!(
        (r4.at, r4.turn, r4.side),
        (mm(50, 15), 90_000, Side::Bottom)
    );
    let inner = r3.nets["2"].clone();
    assert_ne!(inner, INNER);
    let copied = ["52,10 52,13 top", "52,13 50,13 bottom"].map(str::to_string);
    assert_eq!(tracks(&project, &inner), copied.into());
    let vias = project.board.vias.values();
    let vias: Vec<_> = vias.map(|via| (via.at, via.net.clone().unwrap())).collect();
    assert!(vias.contains(&(mm(52, 13), inner)) && vias.len() == 2);
    // Of what others are on too, only what is between the parts.
    let ground = tracks(&project, GROUND);
    assert!(ground.contains("49,10 49,14 top") && ground.len() == 3);
    assert_eq!(project.board.zones.len(), 1);
}

#[test]
fn a_copy_is_turned_with_its_first_part() {
    let mut project = project();
    put(&mut project, "R3", mm(50, 10), 90_000, Side::Top);
    copy(&mut project, &["Right"]).unwrap();
    let r4 = part(&project, "R4");
    // A quarter counter-clockwise, what was below is to the right.
    assert_eq!(
        (r4.at, r4.turn, r4.side),
        (mm(55, 10), 180_000, Side::Bottom)
    );
    let inner = part(&project, "R3").nets["2"].clone();
    let copied = ["50,8 53,8 top", "53,8 53,10 bottom"].map(str::to_string);
    assert_eq!(tracks(&project, &inner), copied.into());
}

#[test]
fn a_copy_on_the_other_side_is_mirrored() {
    let mut project = project();
    put(&mut project, "R3", mm(50, 10), 0, Side::Bottom);
    copy(&mut project, &["Right"]).unwrap();
    let r4 = part(&project, "R4");
    assert_eq!((r4.at, r4.turn, r4.side), (mm(50, 15), 270_000, Side::Top));
    let inner = part(&project, "R3").nets["2"].clone();
    let copied = ["48,10 48,13 bottom", "48,13 50,13 top"].map(str::to_string);
    assert_eq!(tracks(&project, &inner), copied.into());
}

#[test]
fn a_second_copy_takes_the_place_of_the_first() {
    let mut project = project();
    copy(&mut project, &["Right"]).unwrap();
    assert_eq!(copy(&mut project, &["Right"]), None);
    // A track of the block itself goes another way.
    let mut track = project.board.tracks[&id(202)].clone();
    track.width = MM;
    project.board.tracks.insert(id(202), track);
    let count = project.board.tracks.len();
    copy(&mut project, &["Right"]).unwrap();
    assert_eq!(project.board.tracks.len(), count);
    let inner = part(&project, "R3").nets["2"].clone();
    let of_block = |track: &&Track| track.net.as_ref() == Some(&inner);
    let widths = project.board.tracks.values().filter(of_block);
    let widths: BTreeSet<i64> = widths.map(|track| track.width).collect();
    assert_eq!(widths, [MM / 4, MM].into());
}

#[test]
fn a_locked_part_is_not_moved() {
    let mut project = project();
    let r4 = id_of(&project, "R4");
    let at = mm(70, 70);
    let part = project.board.parts.get_mut(&r4).unwrap();
    (part.at, part.locked) = (at, true);
    copy(&mut project, &["Right"]).unwrap();
    assert_eq!(project.board.parts[&r4].at, at);
}

#[test]
fn several_blocks_are_laid_out_in_one_step() {
    let mut project = project();
    put(&mut project, "R5", mm(70, 10), 0, Side::Top);
    let name = copy(&mut project, &["Right", "Third"]);
    assert_eq!(name.as_deref(), Some("Copy the layout of Left to 2 others"));
    assert_eq!(part(&project, "R4").at, mm(50, 15));
    assert_eq!(part(&project, "R6").at, mm(70, 15));
}

#[test]
fn blocks_that_are_not_on_the_board_get_nothing() {
    let mut project = project();
    for reference in ["R3", "R4"] {
        let id = id_of(&project, reference);
        nova_core::Command::Remove(id).apply(&mut project).unwrap();
    }
    assert_eq!(copy(&mut project, &["Right"]), None);
}

#[test]
fn another_part_leads_if_the_first_is_missing() {
    let mut project = project();
    let r3 = id_of(&project, "R3");
    nova_core::Command::Remove(r3).apply(&mut project).unwrap();
    put(&mut project, "R4", mm(50, 15), 90_000, Side::Bottom);
    copy(&mut project, &["Right"]).unwrap();
    assert_eq!(part(&project, "R4").at, mm(50, 15));
    let ground = tracks(&project, GROUND);
    assert!(ground.contains("49,10 49,14 top"), "{ground:?}");
}
