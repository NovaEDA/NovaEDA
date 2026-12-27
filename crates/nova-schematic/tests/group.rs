//! Things that are picked as one, and things that are not picked.

use std::collections::BTreeSet;

use nova_core::{Contour, Id, Ink, InkShape, LabelKind, Point, Project, SymbolLibrary};
use nova_parser::parser::sym_parser::parse_sym_str;
use nova_schematic::{DEFAULT_SYMBOLS, Editor, GRID, SheetKind};

const R: &str = "std/Passive/R";

/// A symbol of two units.
const PAIR: &str = r#"(symbols "pair"
  (format 1)
  (symbol "PAIR" :prefix "U"
    (unit "A" (pin 1 :input :at 0mm 0mm :len 2.54mm :toward right))
    (unit "B" (pin 2 :input :at 0mm 0mm :len 2.54mm :toward right))))
"#;

/// A point so many grid steps right of and below the origin.
fn g(x: i64, y: i64) -> Point {
    Point {
        x: x * GRID,
        y: y * GRID,
    }
}

/// A sheet with a group of a resistor and a label far right of it, and a
/// further label.
fn sheet() -> (Editor, [Id; 3]) {
    let mut project = Project::default();
    let symbols: SymbolLibrary = parse_sym_str(DEFAULT_SYMBOLS).unwrap();
    project.libraries.symbols.push(symbols);
    let mut editor = Editor::new(project);
    let part = editor.place_symbol(R, g(10, 10), 0, false).unwrap();
    let label = editor.add_label("A", LabelKind::Signal, g(30, 10)).unwrap();
    let other = editor.add_label("B", LabelKind::Signal, g(30, 30)).unwrap();
    editor.select([part, label]);
    assert!(editor.make_group().unwrap());
    editor.select([]);
    (editor, [part, label, other])
}

/// The names of the groups, and how much of what is there is in them.
fn groups(editor: &Editor) -> BTreeSet<(String, usize)> {
    let schematic = &editor.project().schematic;
    let groups = schematic.groups.values().map(|group| {
        let sheet = |id: &&Id| schematic.sheet_of(**id) == Some(group.sheet);
        assert_eq!(
            group.members.iter().filter(sheet).count(),
            group.members.len()
        );
        (group.name.clone(), group.members.len())
    });
    groups.collect()
}

fn named(names: &[(&str, usize)]) -> BTreeSet<(String, usize)> {
    let names = names.iter();
    names
        .map(|(name, count)| (name.to_string(), *count))
        .collect()
}

#[test]
fn a_group_is_picked_as_one_and_then_a_part_of_it() {
    let (mut editor, [part, label, other]) = sheet();
    let mut click = |at, add| {
        editor.click(at, GRID / 4, add).unwrap();
        editor.selection().clone()
    };
    assert_eq!(click(g(10, 10), false), [part, label].into());
    assert_eq!(click(g(10, 10), false), [part].into());
    assert_eq!(click(g(30, 10), false), [label].into());
    assert_eq!(click(g(30, 30), false), [other].into());
    assert_eq!(click(g(30, 10), true), [part, label, other].into());
    assert_eq!(click(g(30, 10), true), [other].into());
    editor.pick(part, false);
    assert_eq!(editor.group().unwrap().1.name, "Group 1");
    assert!(!editor.make_group().unwrap());
}

#[test]
fn a_box_takes_whole_groups() {
    let (mut editor, [part, label, other]) = sheet();
    editor.pick_box(g(0, 0), g(20, 20), false);
    assert_eq!(editor.selection(), &[].into());
    editor.pick_box(g(20, 20), g(0, 0), false);
    assert_eq!(editor.selection(), &[part, label].into());
    editor.pick_box(g(25, 25), g(40, 40), true);
    assert_eq!(editor.selection(), &[part, label, other].into());
}

#[test]
fn copies_of_a_group_are_groups() {
    let (mut editor, [part, label, other]) = sheet();
    editor.select([part, label, other]);
    editor.duplicate().unwrap();
    assert_eq!(groups(&editor), named(&[("Group 1", 2), ("Group 2", 2)]));
    let (group, _) = {
        editor.pick(part, false);
        editor.group().unwrap()
    };
    editor.rename_group(group, "Input").unwrap();
    editor.cut().unwrap();
    assert_eq!(groups(&editor), named(&[("Group 2", 2)]));
    editor.paste(g(50, 50)).unwrap();
    assert_eq!(groups(&editor), named(&[("Group 2", 2), ("Input", 2)]));
    assert_eq!(editor.group().unwrap().1.name, "Input");
    editor.paste(g(60, 60)).unwrap();
    assert_eq!(editor.group().unwrap().1.name, "Input 2");
    // Not if only some of it is copied.
    let first = *editor.selection().first().unwrap();
    editor.select([first]);
    editor.duplicate().unwrap();
    assert_eq!(editor.project().schematic.groups.len(), 3);
}

#[test]
fn what_leaves_a_group_is_in_it_no_longer() {
    let (mut editor, [part, label, other]) = sheet();
    editor.select([label, other]);
    editor.make_group().unwrap();
    assert_eq!(groups(&editor), named(&[("Group 1", 1), ("Group 2", 2)]));
    editor.select([part, other]);
    editor.delete_selection().unwrap();
    assert_eq!(groups(&editor), named(&[("Group 2", 1)]));
    editor.undo();
    editor.select([part, label]);
    assert!(editor.ungroup().unwrap());
    assert_eq!(groups(&editor), named(&[("Group 2", 1)]));
    assert!(!editor.ungroup().unwrap());
}

#[test]
fn a_group_goes_to_another_sheet_if_all_of_it_does() {
    let (mut editor, [part, label, other]) = sheet();
    let first = editor.sheet();
    let second = editor.add_sheet("Second", |_| false).unwrap();
    editor.show_sheet(first);
    editor.select([part, label, other]);
    editor.move_to_sheet(second).unwrap();
    assert_eq!(groups(&editor), named(&[("Group 1", 2)]));
    assert_eq!(editor.sheet(), second);
    editor.pick(part, false);
    assert!(editor.group().is_some());
    editor.pick(part, false);
    editor.move_to_sheet(first).unwrap();
    assert_eq!(groups(&editor), named(&[("Group 1", 1)]));
    editor.delete_sheet(second).unwrap();
    assert!(groups(&editor).is_empty());
}

#[test]
fn a_symbol_takes_the_place_of_a_unit_in_a_group() {
    let mut project = Project::default();
    project.libraries.symbols.push(parse_sym_str(PAIR).unwrap());
    let mut editor = Editor::new(project);
    let symbol = editor
        .place_symbol("pair/PAIR", g(10, 10), 0, false)
        .unwrap();
    let unit = editor.place_unit(symbol, "B", g(10, 30), 0, false).unwrap();
    let label = editor.add_label("A", LabelKind::Signal, g(30, 30)).unwrap();
    editor.select([unit, label]);
    editor.make_group().unwrap();
    editor.select([symbol]);
    editor.delete_selection().unwrap();
    let group = editor.project().schematic.groups.values().next().unwrap();
    assert_eq!(group.members, [symbol, label].into());
}

#[test]
fn some_kinds_can_be_passed_over() {
    let (mut editor, [part, label, other]) = sheet();
    assert!(editor.is_all_pickable());
    editor.select_all();
    editor.set_pickable(SheetKind::Label, false);
    assert_eq!(editor.selection(), &[part].into());
    editor.select_all();
    assert_eq!(editor.selection(), &[part].into());
    assert_eq!(editor.hit(g(30, 30), GRID / 4), None);
    // With the group that it is in, it still is.
    editor.pick_box(g(20, 20), g(0, 0), false);
    assert_eq!(editor.selection(), &[part, label].into());
    editor.set_pickable(SheetKind::Symbol, false);
    assert_eq!(editor.hit(g(10, 10), GRID / 4), None);
    editor.set_pickable(SheetKind::Label, true);
    assert_eq!(editor.hit(g(30, 30), GRID / 4), Some(other));
    assert!(!editor.is_pickable(SheetKind::Symbol));
}

#[test]
fn a_drawing_of_several_pieces_is_placed_as_a_group() {
    let (mut editor, _) = sheet();
    let filled = |x: i64| Ink {
        shape: InkShape::Polygon {
            contour: Contour::rectangle(g(x, 0), g(x + 2, 2)),
            filled: true,
        },
        width: 0,
    };
    editor
        .place_artwork(vec![filled(0), filled(5)], "logo")
        .unwrap();
    let expected = [("Group 1", 2), ("logo", 2)].map(|(name, count)| (name.to_string(), count));
    assert_eq!(groups(&editor), expected.into());
    assert_eq!(editor.group().unwrap().1.name, "logo");
    // It is not made larger by the width that other lines have.
    let sketches = editor.project().schematic.sketches.values();
    assert!(sketches.clone().all(|sketch| sketch.ink.width == 1_000));
    assert_eq!(sketches.count(), 2);
    assert!(editor.undo());
    assert!(editor.project().schematic.sketches.is_empty());
}
