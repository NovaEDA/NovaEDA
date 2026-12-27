//! Things that are picked as one, and things that are not picked.

mod common;

use std::collections::BTreeSet;

use nova_core::{Array, Contour, Id, Ink, InkShape, Object, Plane, Point, Project, Side};
use nova_layout::{BoardEditor, BoardItem, BoardKind, Step, UpdateOptions, update_board};

use common::*;

const REACH: i64 = MM / 10;

/// A board with a group of R1 and the track 100, and the track 101 beside it.
fn bench() -> Bench {
    let near = track("X", mm(8, 17), mm(12, 17));
    let far = track("X", mm(20, 5), mm(24, 5));
    let mut bench = Bench::around(vec![near, far]);
    bench.editor.select(items(&[1, 100]));
    act(&mut bench, |editor, project| editor.make_group(project));
    bench.editor.select([]);
    bench
}

fn items(ids: &[u128]) -> Vec<BoardItem> {
    ids.iter()
        .map(|id| BoardItem::Object(common::id(*id)))
        .collect()
}

fn act(bench: &mut Bench, act: impl FnOnce(&mut BoardEditor, &Project) -> Option<Step>) {
    let step = act(&mut bench.editor, &bench.project);
    assert!(step.is_some());
    bench.done(step);
}

/// Clicks with nothing in hand, and says what is selected then.
fn click(bench: &mut Bench, at: Point, add: bool) -> Vec<BoardItem> {
    let step = bench.editor.click(&bench.project, at, REACH, add).unwrap();
    assert!(step.is_none());
    selected(bench)
}

fn selected(bench: &Bench) -> Vec<BoardItem> {
    bench.editor.selection().iter().copied().collect()
}

/// The names and the sizes of the groups.
fn groups(bench: &Bench) -> BTreeSet<(String, usize)> {
    let groups = bench.project.board.groups.values();
    let groups = groups.map(|group| (group.name.clone(), group.members.len()));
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
    let mut bench = bench();
    assert_eq!(groups(&bench), named(&[("Group 1", 2)]));
    let on_track = mm(10, 17);
    assert_eq!(click(&mut bench, on_track, false), items(&[1, 100]));
    assert_eq!(bench.editor.group().unwrap().1.name, "Group 1");
    // A further click is about the track alone, and so is the next one.
    assert_eq!(click(&mut bench, on_track, false), items(&[100]));
    assert_eq!(click(&mut bench, on_track, false), items(&[100]));
    assert!(bench.editor.group().is_none());
    // Beside something else, it is all or nothing.
    assert_eq!(click(&mut bench, mm(22, 5), false), items(&[101]));
    assert_eq!(click(&mut bench, on_track, true), items(&[1, 100, 101]));
    assert_eq!(click(&mut bench, on_track, true), items(&[101]));
}

#[test]
fn a_box_takes_whole_groups() {
    let mut bench = bench();
    // To the left, what it touches counts, which is the outer edge too.
    bench.editor.set_pickable(BoardKind::Edge, false);
    bench.editor.pick_box(mm(9, 18), mm(7, 16), false);
    assert_eq!(selected(&bench), items(&[1, 100]));
    bench.editor.pick_box(mm(7, 16), mm(13, 18), false);
    assert_eq!(selected(&bench), []);
    bench.editor.pick_box(mm(19, 4), mm(25, 6), false);
    bench.editor.pick_box(mm(1, 1), mm(16, 19), true);
    assert_eq!(selected(&bench), items(&[1, 100, 101]));
}

#[test]
fn copies_of_a_group_are_groups() {
    let mut bench = bench();
    bench.editor.select(items(&[1, 100, 101]));
    act(&mut bench, |editor, project| editor.duplicate(project));
    assert_eq!(groups(&bench), named(&[("Group 1", 2), ("Group 2", 2)]));
    // Not if only some of it is copied.
    bench.editor.select(items(&[100]));
    assert_eq!(bench.editor.copy(), 1);
    act(&mut bench, |editor, project| {
        editor.paste(project, mm(1, 1))
    });
    assert_eq!(bench.project.board.groups.len(), 2);
    bench.editor.select(items(&[1, 100]));
    let array = Array::Grid {
        columns: 3,
        rows: 1,
        pitch: mm(0, 12),
    };
    act(&mut bench, |editor, project| {
        editor.repeat(project, &array).unwrap()
    });
    let expected = [1, 2, 3, 4].map(|number| (format!("Group {number}"), 2));
    assert_eq!(groups(&bench), expected.into());
}

#[test]
fn what_leaves_a_group_is_in_it_no_longer() {
    let mut bench = bench();
    bench.editor.select(items(&[100, 101]));
    act(&mut bench, |editor, project| editor.make_group(project));
    assert_eq!(groups(&bench), named(&[("Group 1", 1), ("Group 2", 2)]));
    let before = bench.project.clone();
    // What is taken away with a group takes it along.
    bench.editor.select(items(&[1, 100]));
    act(&mut bench, |editor, project| {
        editor.delete_selection(project)
    });
    assert_eq!(groups(&bench), named(&[("Group 2", 1)]));
    bench.show(before);
    bench.editor.select(items(&[100, 101]));
    act(&mut bench, |editor, project| editor.ungroup(project));
    assert_eq!(groups(&bench), named(&[("Group 1", 1)]));
    assert!(bench.editor.ungroup(&bench.project).is_none());
    bench.editor.select(items(&[101]));
    assert!(bench.editor.make_group(&bench.project).is_none());
}

#[test]
fn a_group_gets_another_name() {
    let mut bench = bench();
    let (id, _) = bench.project.board.groups.first_key_value().unwrap();
    let id = *id;
    act(&mut bench, |editor, project| {
        editor.rename_group(project, id, " Power ")
    });
    assert_eq!(groups(&bench), named(&[("Power", 2)]));
    let same = bench.editor.rename_group(&bench.project, id, "Power");
    assert!(same.is_none());
}

#[test]
fn a_part_without_its_symbol_takes_its_group_along() {
    let mut bench = Bench::new();
    let second = id(2);
    for part in bench.project.board.parts.values_mut() {
        part.symbol = None;
    }
    let part = bench.project.board.parts.get_mut(&second).unwrap();
    part.symbol = Some(id(77));
    bench.show(bench.project.clone());
    bench.editor.select(items(&[1, 2]));
    act(&mut bench, |editor, project| editor.make_group(project));
    let options = UpdateOptions {
        removes: true,
        ..UpdateOptions::default()
    };
    let step = update_board(&bench.project, options).step;
    bench.done(step);
    assert!(!bench.project.board.parts.contains_key(&second));
    assert_eq!(groups(&bench), named(&[("Group 1", 1)]));
}

#[test]
fn something_that_is_gone_is_not_missed() {
    let mut bench = bench();
    let gone = Id::from_u128(500);
    let group = bench.project.board.groups.values_mut().next().unwrap();
    group.members.insert(gone);
    let project = bench.project.clone();
    bench.show(project);
    click(&mut bench, mm(10, 17), false);
    assert_eq!(selected(&bench), items(&[1, 100]));
    assert!(bench.editor.group().is_some());
    act(&mut bench, |editor, project| {
        editor.delete_selection(project)
    });
    assert!(bench.project.board.groups.is_empty());
}

#[test]
fn some_kinds_can_be_passed_over() {
    let mut bench = Bench::around(vec![wall(mm(8, 10), mm(12, 10))]);
    let on_both = mm(8, 10);
    let editor = &mut bench.editor;
    assert!(editor.is_all_pickable());
    editor.select_all();
    let all = editor.selection().len();
    editor.set_pickable(BoardKind::Track, false);
    // What was selected is not any more.
    assert_eq!(editor.selection().len(), all - 1);
    editor.select_all();
    assert_eq!(editor.selection().len(), all - 1);
    assert_eq!(editor.hit(on_both, REACH), Some(items(&[1])[0]));
    editor.set_pickable(BoardKind::Part, false);
    assert_eq!(editor.hit(on_both, REACH), None);
    assert!(editor.hit_box(mm(1, 1), mm(59, 39)).iter().all(|item| {
        !matches!(item, BoardItem::Object(_)) || !items(&[1, 2, 100]).contains(item)
    }));
    editor.set_pickable(BoardKind::Track, true);
    assert_eq!(editor.hit(on_both, REACH), Some(items(&[100])[0]));
    // A locked part is of another kind.
    bench.project.board.parts.get_mut(&id(1)).unwrap().locked = true;
    let project = bench.project.clone();
    bench.show(project);
    bench.editor.set_pickable(BoardKind::Track, false);
    assert_eq!(bench.editor.hit(on_both, REACH), Some(items(&[1])[0]));
}

#[test]
fn a_drawing_of_several_pieces_is_placed_as_a_group() {
    let mut bench = bench();
    let circle = |x: i64| Ink {
        shape: InkShape::Circle {
            at: mm(x, 3),
            radius: MM,
            filled: true,
        },
        width: 0,
    };
    let before = bench.project.board.drawings.len();
    let plane = Plane::Ink(Side::Top);
    act(&mut bench, |editor, project| {
        editor.place_artwork(project, vec![circle(3), circle(6)], plane, "logo")
    });
    assert_eq!(bench.project.board.drawings.len(), before + 2);
    assert_eq!(groups(&bench), named(&[("Group 1", 2), ("logo", 2)]));
    assert_eq!(bench.editor.group().unwrap().1.name, "logo");
    // One piece needs no group, and nothing is no step.
    act(&mut bench, |editor, project| {
        editor.place_artwork(project, vec![circle(9)], plane, "dot")
    });
    assert_eq!(selected(&bench).len(), 1);
    assert_eq!(bench.project.board.groups.len(), 2);
    let nothing = (bench.editor).place_artwork(&bench.project, vec![], plane, "none");
    assert!(nothing.is_none());
}

#[test]
fn another_outline_takes_the_place_of_all_edges() {
    let hole = Object::Cut(Contour::circle(mm(4, 4), MM));
    let mut bench = Bench::around(vec![hole]);
    let outline = Contour::rectangle(mm(0, 0), mm(50, 40));
    let holes = [mm(5, 5), mm(45, 35)].map(|at| Contour::circle(at, 2 * MM));
    let contours = std::iter::once(outline.clone()).chain(holes.clone());
    let contours: Vec<Contour> = contours.collect();
    act(&mut bench, |editor, project| {
        editor.take_edges(project, contours)
    });
    let board = &bench.project.board;
    assert_eq!(board.outline.as_ref(), Some(&outline));
    let cuts: Vec<&Contour> = board.cuts.values().collect();
    assert!(cuts.len() == 2 && holes.iter().all(|hole| cuts.contains(&hole)));
    assert_eq!(selected(&bench).len(), 3);
    assert!(bench.editor.take_edges(&bench.project, vec![]).is_none());
}
