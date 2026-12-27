//! Numbering by place on the board, and what that writes on the schematic.

mod common;

use std::collections::BTreeSet;

use common::Design;
use nova_core::{
    Command, FIRST_SHEET, Id, LabelKind, Part, Point, Project, Renumbering, Side, Sweep,
    change_part, id_in, rename_parts, renumber, whole,
};

fn id(number: u128) -> Id {
    Id::from_u128(number)
}

const HOW: Renumbering = Renumbering {
    sweep: Sweep::Rows,
    together: 2,
    front: 1,
    back: None,
};

fn put(project: &mut Project, number: u128, reference: &str, (x, y): (i64, i64), side: Side) {
    let part = Part {
        reference: reference.into(),
        at: Point { x, y },
        side,
        ..Part::default()
    };
    project.board.parts.insert(id(number), part);
}

/// Two rows at the front, of which the second is not quite straight, and three
/// parts at the back.
fn board() -> Project {
    let mut project = Project::default();
    put(&mut project, 1, "R9", (50, 0), Side::Top);
    put(&mut project, 2, "C4", (0, 1), Side::Top);
    put(&mut project, 3, "R5", (0, 20), Side::Top);
    put(&mut project, 4, "R1", (30, 18), Side::Top);
    put(&mut project, 5, "R2", (0, 0), Side::Bottom);
    put(&mut project, 6, "R3", (50, 0), Side::Bottom);
    put(&mut project, 7, "LOGO", (0, 0), Side::Bottom);
    project
}

fn apply(project: &mut Project, commands: Vec<Command>) {
    for command in commands {
        command.apply(project).unwrap();
    }
}

fn called(project: &Project) -> Vec<&str> {
    let parts = project.board.parts.values();
    parts.map(|part| part.reference.as_str()).collect()
}

fn numbered(how: Renumbering, only: Option<&BTreeSet<Id>>) -> Vec<String> {
    let mut project = board();
    let names = renumber(&project, &how, only);
    let commands = rename_parts(&project, &names);
    apply(&mut project, commands);
    called(&project).into_iter().map(str::to_string).collect()
}

#[test]
fn parts_are_numbered_row_by_row_and_the_back_from_behind() {
    // `R1` is a little above `R5`, and still in the same row.
    let expected = ["R1", "C1", "R2", "R3", "R5", "R4", "LOGO"];
    assert_eq!(numbered(HOW, None), expected);
    let strict = Renumbering { together: 0, ..HOW };
    assert_eq!(numbered(strict, None)[2..4], ["R3", "R2"]);
}

#[test]
fn parts_are_numbered_column_by_column_from_any_number() {
    let how = Renumbering {
        sweep: Sweep::Columns,
        front: 10,
        back: Some(101),
        ..HOW
    };
    let expected = ["R12", "C10", "R10", "R11", "R102", "R101", "LOGO"];
    assert_eq!(numbered(how, None), expected);
}

#[test]
fn some_of_them_take_only_numbers_that_are_free() {
    let only = BTreeSet::from([id(1), id(3)]);
    let expected = ["R4", "C4", "R5", "R1", "R2", "R3", "LOGO"];
    assert_eq!(numbered(HOW, Some(&only)), expected);
}

#[test]
fn what_is_in_order_already_does_not_change() {
    let mut project = board();
    let names = renumber(&project, &HOW, None);
    let commands = rename_parts(&project, &names);
    apply(&mut project, commands);
    assert!(renumber(&project, &HOW, None).is_empty());
}

/// `R1` on the first sheet, and `R2` on one that is shown by two blocks and is
/// `R3` in the second. All of them are on the board, from the right.
fn channels() -> (Project, [Id; 3]) {
    let mut design = Design::new();
    let channel = design.sheet("Channel");
    let alone = design.resistor("R1", (0, 0));
    let left = design.block("Left", "Channel", (10, 0), &[("IN", 0)]);
    let right = design.block("Right", "Channel", (20, 0), &[("IN", 0)]);
    design.on(channel);
    let inside = design.resistor("R2", (0, 0));
    design.label("IN", LabelKind::Port, (0, -2));
    let mut project = design.project;
    let commands = nova_core::number_copies(&project, &project.schematic);
    apply(&mut project, commands);
    let ids = [alone, id_in(&[left], inside), id_in(&[right], inside)];
    for (number, symbol) in ids.into_iter().enumerate() {
        let part = Part {
            symbol: Some(symbol),
            reference: format!("R{}", number + 1),
            at: Point {
                x: -10 * number as i64,
                y: 0,
            },
            ..Part::default()
        };
        project.board.parts.insert(id(number as u128 + 1), part);
    }
    (project, ids)
}

fn on_sheets(project: &Project, ids: [Id; 3]) -> [String; 3] {
    let whole = whole(&project.schematic);
    ids.map(|id| whole.schematic.symbols[&id].reference.clone())
}

#[test]
fn symbols_get_the_references_that_their_parts_get() {
    let (mut project, ids) = channels();
    assert_eq!(on_sheets(&project, ids), ["R1", "R2", "R3"]);
    let names = renumber(&project, &HOW, None);
    let commands = rename_parts(&project, &names);
    apply(&mut project, commands);
    assert_eq!(called(&project), ["R3", "R2", "R1"]);
    assert_eq!(on_sheets(&project, ids), ["R3", "R2", "R1"]);
}

#[test]
fn a_symbol_that_is_not_on_the_board_keeps_its_number() {
    let (mut project, ids) = channels();
    project.board.parts.remove(&id(1));
    let names = renumber(&project, &HOW, None);
    let commands = rename_parts(&project, &names);
    apply(&mut project, commands);
    assert_eq!(on_sheets(&project, ids), ["R1", "R3", "R2"]);
}

#[test]
fn a_part_that_only_moves_leaves_the_schematic_alone() {
    let (project, _) = channels();
    let mut part = project.board.parts[&id(1)].clone();
    part.at.x = 70;
    let commands = change_part(&project, id(1), part, None);
    assert_eq!(commands.len(), 1);
}

#[test]
fn reference_and_value_of_a_part_are_written_on_its_symbol() {
    let (mut project, ids) = channels();
    let part = Part {
        reference: "R30".into(),
        ..project.board.parts[&id(3)].clone()
    };
    let commands = change_part(&project, id(3), part, Some(("4k7", None)));
    apply(&mut project, commands);
    assert_eq!(called(&project), ["R1", "R2", "R30"]);
    assert_eq!(on_sheets(&project, ids), ["R1", "R2", "R30"]);
    // The value is that of the sheet, wherever it is used.
    let whole = whole(&project.schematic);
    let values = ids.map(|id| whole.schematic.symbols[&id].value.clone());
    assert_eq!(values[1..], ["4k7", "4k7"]);
    assert_ne!(values[0], "4k7");
    assert_eq!(project.schematic.sheets[0].id, FIRST_SHEET);
}

#[test]
fn a_value_can_be_that_of_one_variant() {
    let (mut project, ids) = channels();
    let part = project.board.parts[&id(1)].clone();
    let before = project.schematic.symbols[&ids[0]].value.clone();
    let commands = change_part(&project, id(1), part, Some(("0R", Some("Lite"))));
    apply(&mut project, commands);
    let symbol = &project.schematic.symbols[&ids[0]];
    assert_eq!(symbol.value_in(None), before);
    assert_eq!(symbol.value_in(Some("Lite")), "0R");
}
