//! Tests for the sizes that are written on a board.

use nova_core::{
    Board, Contour, Dimension, Hole, Id, Measure, Object, Plane, Point, Project, Side, Size,
};
use nova_layout::fab::{Content, Fabrication, Sheet};
use nova_layout::{BoardEditor, BoardItem, BoardTool, Film, object_of};

const MM: i64 = 1_000_000;

fn at(x: i64, y: i64) -> Point {
    Point {
        x: x * MM,
        y: y * MM,
    }
}

/// A board of 40 by 20 with a hole.
fn project() -> Project {
    let mut board = Board {
        outline: Some(Contour::rectangle(at(0, 0), at(40, 20))),
        ..Board::default()
    };
    let drill = Size {
        width: 3 * MM,
        height: 3 * MM,
    };
    let hole = Hole {
        at: at(5, 5),
        drill,
        turn: 0,
    };
    board.holes.insert(Id::from_u128(1), hole);
    Project {
        board,
        ..Project::default()
    }
}

fn click(editor: &mut BoardEditor, project: &mut Project, point: Point) {
    let step = editor.click(project, point, MM / 2, false).unwrap();
    for command in step.into_iter().flat_map(|step| step.commands) {
        command.apply(project).unwrap();
    }
    let revision = editor.revision() + 1;
    editor.follow(project, revision);
}

fn only(project: &Project) -> &Dimension {
    assert_eq!(project.board.dimensions.len(), 1);
    project.board.dimensions.values().next().unwrap()
}

#[test]
fn three_clicks_measure_what_is_there() {
    let mut project = project();
    let mut editor = BoardEditor::new(&project, 0);
    editor.set_tool(editor.measure_tool(Measure::Level, false));
    // They find the corners of the board.
    let near = |point: Point| Point {
        x: point.x + 200_000,
        y: point.y - 200_000,
    };
    click(&mut editor, &mut project, near(at(0, 0)));
    assert!(!editor.preview(&project, at(3, 3), MM / 2).marks.is_empty());
    click(&mut editor, &mut project, near(at(40, 0)));
    assert!(project.board.dimensions.is_empty());
    click(&mut editor, &mut project, at(13, -5));
    let level = only(&project);
    assert_eq!(
        (level.from, level.to, level.away),
        (at(0, 0), at(40, 0), -5 * MM)
    );
    assert_eq!((level.text(), level.plane), ("40".to_string(), Plane::Note));
    // The next one can begin at once, and escape gives up what is begun first.
    click(&mut editor, &mut project, at(0, 0));
    editor.cancel();
    assert!(matches!(editor.tool(), BoardTool::Measure { points, .. } if points.is_empty()));
    editor.cancel();
    assert_eq!(*editor.tool(), BoardTool::Select);
}

#[test]
fn two_points_in_one_place_are_no_dimension() {
    let mut project = project();
    let mut editor = BoardEditor::new(&project, 0);
    editor.set_tool(editor.measure_tool(Measure::Direct, false));
    for point in [at(10, 10), at(10, 10), at(12, 12)] {
        click(&mut editor, &mut project, point);
    }
    assert!(project.board.dimensions.is_empty());
}

#[test]
fn a_dimension_is_moved_turned_and_flipped() {
    let mut project = project();
    let id = Id::from_u128(9);
    let level = Dimension {
        plane: Plane::Ink(Side::Top),
        measure: Measure::Level,
        from: at(10, 10),
        to: at(20, 10),
        away: 3 * MM,
        size: MM,
        width: 150_000,
    };
    project.board.dimensions.insert(id, level.clone());
    let mut editor = BoardEditor::new(&project, 0);
    let item = BoardItem::Object(id);
    assert_eq!(editor.hit(at(12, 13), 100_000), Some(item));
    editor.select([item]);
    let mut run = |step: Option<nova_layout::Step>, editor: &mut BoardEditor| {
        let step = step.expect("there is something to do");
        for command in &step.commands {
            command.apply(&mut project).unwrap();
        }
        let revision = editor.revision() + 1;
        editor.follow(&project, revision);
        (step.name, only(&project).clone(), project.clone())
    };
    let step = editor.move_selection(&project_of(&level, id), at(1, 1));
    let (name, moved, project) = run(step, &mut editor);
    assert_eq!((name.as_str(), moved.from), ("Move dimension", at(11, 11)));
    let step = editor.rotate(&project);
    let (_, turned, project) = run(step, &mut editor);
    assert_eq!(
        (turned.measure, turned.text()),
        (Measure::Upright, "10".to_string())
    );
    let step = editor.flip(&project);
    let (_, flipped, project) = run(step, &mut editor);
    assert_eq!(flipped.plane, Plane::Ink(Side::Bottom));
    assert_eq!(flipped.away, -turned.away);
    let step = editor.delete_selection(&project).unwrap();
    assert_eq!(step.name, "Delete dimension");
    assert!(matches!(
        object_of(&project.board, id),
        Some(Object::Dimension(_))
    ));
}

fn project_of(dimension: &Dimension, id: Id) -> Project {
    let mut project = project();
    project.board.dimensions.insert(id, dimension.clone());
    project
}

#[test]
fn one_in_ink_is_printed_and_a_note_is_not() {
    let mut level = Dimension {
        plane: Plane::Ink(Side::Top),
        measure: Measure::Level,
        from: at(10, 10),
        to: at(20, 10),
        away: 3 * MM,
        size: MM,
        width: 150_000,
    };
    let id = Id::from_u128(9);
    let printed = |project: &Project| {
        let is_print = |content| content == Content::Sheet(Sheet::Ink(Side::Top));
        let files = Fabrication::new(project).files("a", is_print);
        files
            .iter()
            .map(|(_, text)| text.lines().count())
            .sum::<usize>()
    };
    let without = printed(&project());
    assert!(printed(&project_of(&level, id)) > without + 3);
    let editor = BoardEditor::new(&project_of(&level, id), 0);
    assert!(editor.films().any(|film| film == Film::Ink(Side::Top)));
    level.plane = Plane::Note;
    assert_eq!(printed(&project_of(&level, id)), without);
}
