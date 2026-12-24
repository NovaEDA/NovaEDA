//! Drawing a symbol.

use std::collections::BTreeSet;

use nova_core::{Direction, Pin, PinKind, Point, Shape, SymbolInfo};
use nova_schematic::{FINE_GRID as FINE, GRID, SymbolEditor, SymbolError, SymbolTool};

const NEAR: i64 = GRID / 8;

/// A point so many grid steps right of and below the origin.
fn g(x: i64, y: i64) -> Point {
    Point {
        x: x * GRID,
        y: y * GRID,
    }
}

fn f(x: i64, y: i64) -> Point {
    Point {
        x: x * FINE,
        y: y * FINE,
    }
}

fn empty() -> SymbolEditor {
    let symbol = SymbolInfo {
        name: "LDR".into(),
        prefix: Some("R".into()),
        ..SymbolInfo::default()
    };
    SymbolEditor::new(symbol, SymbolInfo::default())
}

fn pin(number: &str, at: Point, toward: Direction) -> Shape {
    Shape::Pin(Pin {
        number: number.into(),
        kind: PinKind::Passive,
        name: None,
        at,
        length: 2 * GRID,
        toward,
    })
}

/// A box with a pin on its left and one on its right.
fn chip() -> SymbolEditor {
    let symbol = SymbolInfo {
        name: "Chip".into(),
        shapes: vec![
            Shape::Box {
                from: g(-2, -2),
                to: g(2, 2),
            },
            pin("1", g(-4, 0), Direction::Right),
            pin("2", g(4, 0), Direction::Left),
        ],
        ..SymbolInfo::default()
    };
    SymbolEditor::new(symbol, SymbolInfo::default())
}

fn names(editor: &SymbolEditor) -> Vec<&str> {
    let mut names: Vec<&str> = editor.steps().undo_names().collect();
    names.reverse();
    names
}

fn pins(editor: &SymbolEditor) -> Vec<(&str, Point, Direction)> {
    (editor.shapes().iter())
        .filter_map(|shape| match shape {
            Shape::Pin(pin) => Some((pin.number.as_str(), pin.at, pin.toward)),
            _ => None,
        })
        .collect()
}

fn select(editor: &mut SymbolEditor, shapes: &[usize]) {
    editor.select(shapes.iter().copied());
}

#[test]
fn lines_are_drawn_from_point_to_point_on_a_fine_grid() {
    let mut editor = empty();
    editor.set_tool(SymbolTool::Line { from: None });
    let near = Point {
        x: 3 * FINE + 9,
        y: -9,
    };
    for at in [f(0, 0), near, f(3, 4), f(3, 4)] {
        editor.click(at, NEAR, false);
    }
    let line = |from, to| Shape::Stroke { from, to };
    assert_eq!(
        editor.shapes(),
        [line(f(0, 0), f(3, 0)), line(f(3, 0), f(3, 4))]
    );
    // The second click in one place has ended it.
    assert_eq!(*editor.tool(), SymbolTool::Line { from: None });
    assert_eq!(names(&editor), ["Draw line", "Draw line"]);
}

#[test]
fn a_box_is_drawn_from_corner_to_corner() {
    let mut editor = empty();
    editor.set_tool(SymbolTool::Box { from: None });
    editor.click(f(-5, -5), NEAR, false);
    // A box has to have an inside.
    editor.click(f(-5, 5), NEAR, false);
    assert!(editor.shapes().is_empty());
    assert_eq!(editor.preview(f(5, 5)).len(), 4);
    editor.click(f(5, 5), NEAR, false);
    let expected = Shape::Box {
        from: f(-5, -5),
        to: f(5, 5),
    };
    assert_eq!(editor.shapes(), [expected]);
    assert_eq!(*editor.tool(), SymbolTool::Box { from: None });
    assert_eq!(names(&editor), ["Draw box"]);
}

#[test]
fn pins_are_numbered_and_lie_on_the_grid_of_wires() {
    let mut editor = empty();
    let toward = Direction::Right;
    editor.set_tool(SymbolTool::Pin { toward });
    let near = Point {
        x: -4 * GRID + FINE,
        y: 0,
    };
    editor.click(near, NEAR, false);
    // The one just placed is selected, to give it a name.
    assert_eq!(*editor.selection(), BTreeSet::from([0]));
    let mut first = match &editor.shapes()[0] {
        Shape::Pin(pin) => pin.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!((first.kind, first.length), (PinKind::Passive, 2 * GRID));
    first.kind = PinKind::Input;
    first.number = "7".into();
    editor.set_shape(0, Shape::Pin(first)).unwrap();

    // The next one is like it, and the tool turns.
    editor.rotate();
    editor.click(g(0, 4), NEAR, false);
    editor.flip();
    editor.click(g(2, 4), NEAR, false);
    assert_eq!(
        pins(&editor),
        [
            ("7", g(-4, 0), Direction::Right),
            ("8", g(0, 4), Direction::Up),
            ("9", g(2, 4), Direction::Up)
        ]
    );
    let kinds = editor.shapes().iter().map(|shape| match shape {
        Shape::Pin(pin) => pin.kind,
        other => panic!("{other:?}"),
    });
    assert!(kinds.into_iter().all(|kind| kind == PinKind::Input));
    assert_eq!(
        names(&editor),
        ["Place pin 1", "Change pin 7", "Place pin 8", "Place pin 9"]
    );
}

#[test]
fn the_number_of_a_pin_is_a_word_of_its_own() {
    let mut editor = chip();
    let mut change = |number: &str| editor.set_shape(1, pin(number, g(-4, 0), Direction::Right));
    assert_eq!(change("2"), Err(SymbolError::Taken("2".into())));
    for bad in ["", "1 2", "(1", "\"", ":1"] {
        assert_eq!(change(bad), Err(SymbolError::BadNumber(bad.into())));
    }
    assert_eq!(change("A1"), Ok(()));
    let long = Shape::Pin(Pin {
        number: "A1".into(),
        kind: PinKind::Passive,
        name: None,
        at: g(-4, 0),
        length: -1,
        toward: Direction::Right,
    });
    assert_eq!(editor.set_shape(1, long), Err(SymbolError::NegativeLength));
    let missing = editor.set_shape(9, pin("9", g(0, 0), Direction::Up));
    assert_eq!(missing, Err(SymbolError::Missing));
    assert_eq!(names(&editor), ["Change pin A1"]);
}

#[test]
fn a_click_takes_the_pin_or_line_before_the_box_around_it() {
    let mut editor = chip();
    // On a pin, on the edge of the box, inside it and beside everything.
    for (at, expected) in [
        (g(-3, 0), Some(1)),
        (g(0, -2), Some(0)),
        (g(1, 1), Some(0)),
        (g(6, 6), None),
    ] {
        assert_eq!(editor.hit(at, NEAR), expected, "{at:?}");
        editor.click(at, NEAR, false);
        assert_eq!(*editor.selection(), expected.into_iter().collect());
    }
    editor.click(g(-3, 0), NEAR, true);
    editor.click(g(3, 0), NEAR, true);
    assert_eq!(*editor.selection(), BTreeSet::from([1, 2]));
    editor.click(g(3, 0), NEAR, true);
    assert_eq!(*editor.selection(), BTreeSet::from([1]));

    // To the right what is wholly inside, to the left what is touched.
    assert_eq!(editor.hit_box(g(-3, -3), g(5, 3)), [0, 2]);
    assert_eq!(editor.hit_box(g(5, 3), g(-3, -3)), [0, 1, 2]);
}

#[test]
fn what_is_selected_is_moved_turned_and_mirrored() {
    let mut editor = chip();
    select(&mut editor, &[1]);
    // A pin stays on the grid of wires, a line needs only the fine one.
    editor.move_selection(f(6, 0));
    assert_eq!(pins(&editor)[0].1, g(-3, 0));
    select(&mut editor, &[0]);
    editor.move_selection(f(1, 0));
    assert!(matches!(editor.shapes()[0], Shape::Box { from, .. } if from == f(-9, -10)));
    editor.go_to(0);

    select(&mut editor, &[2]);
    editor.rotate();
    // A pin alone turns about its end.
    assert_eq!(pins(&editor)[1], ("2", g(4, 0), Direction::Down));
    editor.go_to(0);

    editor.select_all();
    editor.rotate();
    assert_eq!(
        pins(&editor),
        [
            ("1", g(0, 4), Direction::Up),
            ("2", g(0, -4), Direction::Down)
        ]
    );
    for _ in 0..3 {
        editor.rotate();
    }
    editor.flip();
    assert_eq!(
        pins(&editor),
        [
            ("1", g(4, 0), Direction::Left),
            ("2", g(-4, 0), Direction::Right)
        ]
    );
    assert_eq!(names(&editor).last(), Some(&"Flip 3 shapes"));

    editor.delete_selection();
    assert!(editor.shapes().is_empty());
    assert_eq!(names(&editor).last(), Some(&"Delete 3 shapes"));
}

#[test]
fn steps_are_undone_and_redone_by_name() {
    let mut editor = chip();
    assert!(!editor.steps().is_changed());
    let revision = editor.revision();
    select(&mut editor, &[1]);
    editor.move_selection(g(-1, 0));
    editor.delete_selection();
    assert_eq!(names(&editor), ["Move pin 1", "Delete pin 1"]);
    assert_ne!(editor.revision(), revision);
    assert!(editor.steps().is_changed());
    editor.mark_saved();

    assert!(editor.undo());
    assert!(editor.steps().is_changed());
    assert_eq!(pins(&editor)[0].1, g(-5, 0));
    assert_eq!(
        editor.steps().redo_names().collect::<Vec<_>>(),
        ["Delete pin 1"]
    );
    assert!(editor.redo());
    assert!(!editor.steps().is_changed());
    assert!(!editor.redo());
    editor.go_to(0);
    assert_eq!((editor.steps().position(), pins(&editor).len()), (0, 2));
    assert!(!editor.undo());

    // A new step drops those that were undone, the saved one among them.
    editor.select_all();
    editor.delete_selection();
    assert_eq!(names(&editor), ["Delete 3 shapes"]);
    assert!(editor.steps().redo_names().next().is_none() && editor.steps().is_changed());
    // What changes nothing is no step.
    editor.delete_selection();
    editor.move_selection(g(1, 0));
    assert_eq!(editor.steps().position(), 1);
}

#[test]
fn the_drawing_of_a_group_is_shown_until_the_symbol_gets_its_own() {
    let group = SymbolInfo {
        prefix: Some("R".into()),
        tags: vec!["resistor".into()],
        shapes: vec![
            pin("1", g(-2, 0), Direction::Right),
            pin("2", g(2, 0), Direction::Left),
        ],
        ..SymbolInfo::default()
    };
    let symbol = SymbolInfo {
        name: "0603".into(),
        ..SymbolInfo::default()
    };
    let mut editor = SymbolEditor::new(symbol.clone(), group);
    assert_eq!(editor.shapes().len(), 2);
    assert_eq!(*editor.symbol(), symbol);
    // Only the words are changed: the drawing stays that of the group.
    let words = SymbolInfo {
        about: Some("small".into()),
        ..symbol
    };
    editor.set_properties(words.clone());
    assert_eq!(*editor.symbol(), words);
    assert_eq!(names(&editor), ["Change properties"]);

    select(&mut editor, &[0]);
    editor.move_selection(g(-1, 0));
    assert_eq!(editor.symbol().shapes.len(), 2);
    assert_eq!(pins(&editor)[0].1, g(-3, 0));

    // In another place it keeps all it had.
    editor.go_to(0);
    editor.mark_saved();
    editor.move_to("0402", SymbolInfo::default());
    assert!(editor.steps().is_changed());
    let moved = editor.symbol();
    assert_eq!(moved.name, "0402");
    assert_eq!(moved.prefix.as_deref(), Some("R"));
    assert_eq!((moved.tags.len(), moved.shapes.len()), (1, 2));
}

#[test]
fn escape_ends_the_line_then_the_tool_then_the_selection() {
    let mut editor = chip();
    select(&mut editor, &[0]);
    editor.set_tool(SymbolTool::Line { from: None });
    editor.click(f(0, 0), NEAR, false);
    editor.cancel();
    assert_eq!(*editor.tool(), SymbolTool::Line { from: None });
    editor.cancel();
    assert_eq!(*editor.tool(), SymbolTool::Select);
    editor.cancel();
    assert!(editor.selection().is_empty());
}

#[test]
fn every_shape_has_its_figures_and_the_symbol_its_reference() {
    let editor = chip();
    let counts: Vec<usize> = (editor.drawings().iter())
        .map(|drawing| drawing.items.len())
        .collect();
    // Four edges, and a line and a number for each pin.
    assert_eq!(counts, [4, 2, 2]);
    assert_eq!(editor.titles().items.len(), 2);
    let (low, high) = editor.bounds().unwrap();
    assert!(low.x <= -4 * GRID && high.x >= 4 * GRID);
    assert!(empty().bounds().is_some());
}
