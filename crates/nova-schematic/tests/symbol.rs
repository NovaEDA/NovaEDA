//! Drawing a symbol.

use std::collections::BTreeSet;

use nova_core::{
    Align, Arrangement, Contour, Direction, PenKind, Pin, PinKind, Point, Shape, SymbolInfo, Text,
};
use nova_schematic::{
    FINE_GRID as FINE, GRID, PinLine, SymbolEditor, SymbolError, SymbolTool, read_pin_lines,
};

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
    editor.set_tool(editor.pen_tool(PenKind::Line));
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
    assert_eq!(*editor.tool(), editor.pen_tool(PenKind::Line));
    assert_eq!(names(&editor), ["Draw line", "Draw line"]);
}

#[test]
fn a_box_is_drawn_from_corner_to_corner() {
    let mut editor = empty();
    editor.set_tool(editor.pen_tool(PenKind::Box));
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
    assert_eq!(*editor.tool(), editor.pen_tool(PenKind::Box));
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
    editor.set_tool(editor.pen_tool(PenKind::Line));
    editor.click(f(0, 0), NEAR, false);
    editor.cancel();
    assert_eq!(*editor.tool(), editor.pen_tool(PenKind::Line));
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

/// Clicks at points with a pen in hand.
fn draw(editor: &mut SymbolEditor, kind: PenKind, points: &[Point]) {
    editor.set_tool(editor.pen_tool(kind));
    for at in points {
        editor.click(*at, NEAR, false);
    }
}

#[test]
fn arcs_circles_polygons_and_texts_are_drawn() {
    let mut editor = empty();
    draw(&mut editor, PenKind::Arc, &[f(0, 0), f(10, 0), f(5, 5)]);
    draw(&mut editor, PenKind::Circle, &[f(0, 0), f(3, 4)]);
    let corners = [f(0, 0), f(5, 0), f(5, 5)];
    let clicks = [corners[0], corners[1], corners[2], corners[0]];
    draw(&mut editor, PenKind::Polygon, &clicks);
    draw(&mut editor, PenKind::Text, &[f(1, 2)]);
    let filled = false;
    let text = Text {
        text: "Text".into(),
        at: f(1, 2),
        align: Align::Middle,
        size: GRID,
        turn: 0,
    };
    let expected = [
        Shape::Arc {
            from: f(0, 0),
            over: f(5, 5),
            to: f(10, 0),
        },
        Shape::Circle {
            at: f(0, 0),
            radius: 5 * FINE,
            filled,
        },
        Shape::Polygon {
            contour: Contour::polygon(corners),
            filled,
        },
        Shape::Text(text.clone()),
    ];
    assert_eq!(editor.shapes(), expected);
    let steps = ["Draw arc", "Draw circle", "Draw polygon", "Draw text"];
    assert_eq!(names(&editor), steps);
    // What it says can be typed right away, and the next one is as large.
    assert_eq!(*editor.selection(), BTreeSet::from([3]));
    let large = Text {
        size: 3 * GRID,
        ..text
    };
    editor.set_shape(3, Shape::Text(large)).unwrap();
    draw(&mut editor, PenKind::Text, &[f(9, 9)]);
    assert!(matches!(&editor.shapes()[4], Shape::Text(text) if text.size == 3 * GRID));
}

#[test]
fn what_is_begun_with_a_pen_is_shown_until_it_ends() {
    let mut editor = empty();
    draw(&mut editor, PenKind::Polygon, &[f(0, 0), f(5, 0)]);
    assert_eq!(editor.preview(f(5, 5)).len(), 2);
    editor.cancel();
    assert!(editor.preview(f(5, 5)).is_empty());
    assert_eq!(*editor.tool(), editor.pen_tool(PenKind::Polygon));
    draw(&mut editor, PenKind::Text, &[]);
    assert_eq!(editor.preview(f(5, 5)).len(), 1);
}

fn named(number: &str, name: &str, at: Point, kind: PinKind) -> Shape {
    Shape::Pin(Pin {
        number: number.into(),
        kind,
        name: Some(name.into()),
        at,
        length: 2 * GRID,
        toward: Direction::Right,
    })
}

fn with_shapes(shapes: Vec<Shape>) -> SymbolEditor {
    let symbol = SymbolInfo {
        name: "Port".into(),
        shapes,
        ..SymbolInfo::default()
    };
    SymbolEditor::new(symbol, SymbolInfo::default())
}

/// The number, the name and the end of every pin.
fn labels(editor: &SymbolEditor) -> Vec<(&str, &str, Point)> {
    let pins = editor.shapes().iter().filter_map(|shape| match shape {
        Shape::Pin(pin) => Some(pin),
        _ => None,
    });
    pins.map(|pin| {
        (
            &*pin.number,
            pin.name.as_deref().unwrap_or_default(),
            pin.at,
        )
    })
    .collect()
}

#[test]
fn copies_of_pins_get_the_next_free_numbers_and_names() {
    let mut editor = with_shapes(vec![
        named("1", "PA0", g(-4, 0), PinKind::Bidirectional),
        named("2", "PA1", g(-4, 2), PinKind::Bidirectional),
        named("3", "VDD3", g(-4, 4), PinKind::PowerIn),
    ]);
    editor.select_all();
    editor.duplicate();
    // Many pins for power have one name.
    let copies = [
        ("4", "PA2", g(-3, 1)),
        ("5", "PA3", g(-3, 3)),
        ("6", "VDD3", g(-3, 5)),
    ];
    assert_eq!(labels(&editor)[3..], copies);
    assert_eq!(*editor.selection(), BTreeSet::from([3, 4, 5]));
    assert_eq!(names(&editor), ["Duplicate 3 shapes"]);
    assert!(editor.undo());
    editor.duplicate();
    assert_eq!(editor.steps().position(), 0);
}

#[test]
fn shapes_are_repeated_in_columns_and_rows() {
    let first = named("1", "D7", g(-4, 0), PinKind::Input);
    let mut editor = with_shapes(vec![first]);
    editor.select_all();
    editor.repeat(1, 3, g(0, 2)).unwrap();
    let pins = [
        ("1", "D7", g(-4, 0)),
        ("2", "D8", g(-4, 2)),
        ("3", "D9", g(-4, 4)),
    ];
    assert_eq!(labels(&editor), pins);
    assert_eq!(editor.selection().len(), 3);
    assert_eq!(names(&editor), ["Repeat pin 1"]);
    assert_eq!(
        editor.repeat(1000, 1000, g(1, 1)),
        Err(SymbolError::TooMany)
    );
    // Pins stay where wires can reach them.
    editor.go_to(0);
    editor.select_all();
    editor.repeat(2, 1, f(6, 0)).unwrap();
    assert_eq!(labels(&editor)[1].2, g(-3, 0));
}

fn line(number: &str, name: &str, kind: PinKind, toward: Direction) -> PinLine {
    PinLine {
        number: number.into(),
        name: (!name.is_empty()).then(|| name.into()),
        kind,
        toward,
    }
}

#[test]
fn pins_are_lined_up_and_spread_on_the_grid() {
    let right = Direction::Right;
    let shapes = [g(0, 0), g(1, 3), g(-1, 7)]
        .into_iter()
        .zip(["1", "2", "3"]);
    let mut editor = with_shapes(shapes.map(|(at, number)| pin(number, at, right)).collect());
    editor.select_all();
    editor.arrange(Arrangement::Left);
    editor.arrange(Arrangement::Down);
    let places: Vec<Point> = pins(&editor).into_iter().map(|(_, at, _)| at).collect();
    assert_eq!(places, [g(-1, 0), g(-1, 4), g(-1, 7)]);
    assert_eq!(names(&editor)[..2], ["Align 3 shapes", "Spread 3 shapes"]);
}

#[test]
fn a_symbol_is_made_of_a_list_of_pins() {
    let (left, right) = (Direction::Right, Direction::Left);
    let mut editor = empty();
    let lines = [
        line("1", "VCC", PinKind::PowerIn, left),
        line("2", "GND", PinKind::PowerIn, left),
        line("3", "OUT", PinKind::Output, right),
        line("4", "", PinKind::Input, Direction::Down),
    ];
    editor.set_pins(&lines).unwrap();
    assert_eq!(editor.pin_lines(), lines);
    assert_eq!(names(&editor), ["Change pins"]);
    let Shape::Box { from, to } = editor.shapes()[0] else {
        panic!("{:?}", editor.shapes());
    };
    // Every pin ends at the edge of the body on its side, and on the grid.
    for shape in &editor.shapes()[1..] {
        let Shape::Pin(pin) = shape else {
            panic!("{shape:?}");
        };
        assert!(pin.at.x % GRID == 0 && pin.at.y % GRID == 0, "{pin:?}");
        let inner = match pin.toward {
            Direction::Right => (pin.at.x + pin.length, from.x),
            Direction::Left => (pin.at.x - pin.length, to.x),
            Direction::Down => (pin.at.y + pin.length, from.y),
            Direction::Up => (pin.at.y - pin.length, to.y),
        };
        assert_eq!(inner.0, inner.1, "{pin:?}");
        let (along, low, high) = match pin.toward {
            Direction::Right | Direction::Left => (pin.at.y, from.y, to.y),
            _ => (pin.at.x, from.x, to.x),
        };
        assert!(low < along && along < high, "{pin:?}");
    }
    let ends: BTreeSet<_> = labels(&editor)
        .iter()
        .map(|(.., at)| (at.x, at.y))
        .collect();
    assert_eq!(ends.len(), 4);
}

#[test]
fn a_list_of_pins_changes_those_that_are_there() {
    let mut editor = chip();
    let mut lines = editor.pin_lines();
    lines[0].name = Some("IN".into());
    lines[0].kind = PinKind::Input;
    lines.remove(1);
    for number in ["3", "4", "5"] {
        lines.push(line(number, "", PinKind::Output, Direction::Right));
    }
    editor.set_pins(&lines).unwrap();
    // The first stays where it is, and the new ones go below it.
    let left: Vec<_> = pins(&editor)
        .iter()
        .map(|(number, at, _)| (*number, *at))
        .collect();
    let expected = [
        ("1", g(-4, 0)),
        ("3", g(-4, 2)),
        ("4", g(-4, 4)),
        ("5", g(-4, 6)),
    ];
    let expected = expected.map(|(number, at)| (number.to_string(), at));
    let left: Vec<_> = left
        .into_iter()
        .map(|(n, at)| (n.to_string(), at))
        .collect();
    assert_eq!(left, expected);
    let Shape::Box { from, to } = editor.shapes()[0] else {
        panic!("{:?}", editor.shapes());
    };
    assert_eq!((from, to), (g(-2, -2), g(2, 8)));
    assert_eq!(editor.pin_lines(), lines);

    // One that goes to another side leaves its place.
    lines[0].toward = Direction::Left;
    editor.set_pins(&lines).unwrap();
    assert_eq!(pins(&editor)[0], ("1", g(4, 0), Direction::Left));
    // What changes nothing is no step.
    editor.set_pins(&lines).unwrap();
    assert_eq!(names(&editor).len(), 2);

    lines[1].number = "4".into();
    assert_eq!(editor.set_pins(&lines), Err(SymbolError::Taken("4".into())));
    lines[1].number = "a b".into();
    let bad = Err(SymbolError::BadNumber("a b".into()));
    assert_eq!(editor.set_pins(&lines), bad);
    editor.set_pins(&[]).unwrap();
    assert!(pins(&editor).is_empty() && editor.shapes().len() == 1);
}

#[test]
fn a_long_list_of_pins_with_long_names_has_room() {
    let mut editor = empty();
    let name = |at: usize| format!("PERIPHERAL_SIGNAL_{at}");
    let lines: Vec<PinLine> = (0..200)
        .map(|at| {
            let toward = [Direction::Right, Direction::Left][at % 2];
            line(&at.to_string(), &name(at), PinKind::Passive, toward)
        })
        .collect();
    editor.set_pins(&lines).unwrap();
    let Shape::Box { from, to } = editor.shapes()[0] else {
        panic!("{:?}", editor.shapes());
    };
    // The names of two pins that face each other do not touch.
    let width = nova_core::text_width(&name(100), 900_000);
    assert!(to.x - from.x > 2 * width);
    assert_eq!((from.x % GRID, from.y % GRID), (0, 0));
}

#[test]
fn a_list_of_pins_is_read_from_a_table() {
    let (left, right) = (Direction::Right, Direction::Left);
    let table = "Pin\tName\tType\n1\tPA 0\tI/O\n2\tVDD\tPower input\tRight\n\n3\n";
    let expected = [
        line("1", "PA 0", PinKind::Bidirectional, left),
        line("2", "VDD", PinKind::PowerIn, right),
        line("3", "", PinKind::Passive, right),
    ];
    assert_eq!(read_pin_lines(table), expected);
    // Without sides the first half is on the left. Any space or a comma
    // parts the words as well.
    let read = read_pin_lines("A1, CLK, in\nA2  OUT  out\nB1 NC nc\nB2 GND gnd-ish top");
    let expected = [
        line("A1", "CLK", PinKind::Input, left),
        line("A2", "OUT", PinKind::Output, left),
        line("B1", "NC", PinKind::Unconnected, right),
        line("B2", "GND", PinKind::Passive, Direction::Down),
    ];
    assert_eq!(read, expected);
    assert!(read_pin_lines(" \n\t\n").is_empty());
}
