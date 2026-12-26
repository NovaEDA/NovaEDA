//! Drawing a symbol that has units.

use nova_core::{Direction, PinKind, Point, Shape, SymbolInfo, SymbolUnit};
use nova_schematic::{Figure, GRID, PinLine, SymbolEditor, SymbolError, SymbolTool};

/// A point so many grid steps right of and below the origin.
fn g(x: i64, y: i64) -> Point {
    Point {
        x: x * GRID,
        y: y * GRID,
    }
}

/// An amplifier in one piece: a box with an input and an output.
fn amplifier() -> SymbolEditor {
    let symbol = SymbolInfo {
        name: "AMP".into(),
        shapes: vec![Shape::Box {
            from: g(-2, -2),
            to: g(2, 2),
        }],
        ..SymbolInfo::default()
    };
    let mut editor = SymbolEditor::new(symbol, SymbolInfo::default());
    for (x, toward) in [(-4, Direction::Right), (4, Direction::Left)] {
        editor.set_tool(SymbolTool::Pin { toward });
        editor.click(g(x, 0), 0, false);
    }
    editor.cancel();
    editor.cancel();
    editor
}

/// The name of each unit with the numbers of its pins, such as `A: 1 2`, after
/// those that all units share.
fn units(editor: &SymbolEditor) -> Vec<String> {
    let numbers = |shapes: &[Shape]| {
        let pins = shapes.iter().filter_map(Shape::pin);
        let numbers: Vec<&str> = pins.map(|pin| &*pin.number).collect();
        numbers.join(" ")
    };
    let symbol = editor.symbol();
    let shared = [format!("all: {}", numbers(&symbol.shapes))];
    let units = symbol.units.iter();
    let units = units.map(|unit| format!("{}: {}", unit.name, numbers(&unit.shapes)));
    shared.into_iter().chain(units).collect()
}

/// The reference that is written beside the drawing.
fn title(editor: &SymbolEditor) -> &str {
    match &editor.titles().items[0].figure {
        Figure::Text { text, .. } => text,
        other => panic!("{other:?} is not a text"),
    }
}

fn last_step(editor: &SymbolEditor) -> &str {
    editor.steps().undo_names().next().unwrap()
}

#[test]
fn a_part_in_one_piece_becomes_the_first_unit() {
    let mut editor = amplifier();
    assert_eq!((editor.units().len(), editor.unit()), (0, None));
    assert_eq!(title(&editor), "U?");
    editor.add_unit(true);
    assert_eq!(units(&editor), ["all: ", "A: 1 2", "B: 3 4"]);
    assert_eq!((editor.unit(), last_step(&editor)), (Some(1), "Add unit B"));
    assert_eq!((editor.shapes().len(), title(&editor)), (3, "U?B"));
    editor.add_unit(false);
    assert_eq!(units(&editor)[3], "C: ");
    assert!(editor.shapes().is_empty());

    // A pin goes on from those of all units, and is of the last type.
    editor.set_tool(SymbolTool::Pin {
        toward: Direction::Down,
    });
    editor.click(g(0, -4), 0, false);
    assert_eq!(units(&editor)[3], "C: 5");
    editor.show_unit(Some(0));
    assert_eq!((editor.shapes().len(), title(&editor)), (3, "U?A"));
    // The one that is there stays if there is none to go to.
    editor.show_unit(Some(9));
    assert_eq!(editor.unit(), Some(0));
}

#[test]
fn the_unit_that_a_step_changed_is_shown_when_it_is_taken_back() {
    let mut editor = amplifier();
    editor.add_unit(true);
    editor.select([0]);
    editor.delete_selection();
    editor.show_unit(Some(0));
    editor.undo();
    assert_eq!((editor.unit(), editor.shapes().len()), (Some(1), 3));
    editor.undo();
    assert_eq!(
        (editor.unit(), units(&editor)),
        (None, vec!["all: 1 2".into()])
    );
    editor.redo();
    assert_eq!(editor.unit(), Some(0));
    editor.show_unit(None);
    assert!(editor.shapes().is_empty());
    editor.redo();
    assert_eq!((editor.unit(), editor.shapes().len()), (Some(1), 2));
}

#[test]
fn no_two_units_have_the_same_pin_or_name() {
    let mut editor = amplifier();
    editor.add_unit(true);
    let Shape::Pin(mut pin) = editor.shapes()[1].clone() else {
        panic!("a pin comes after the box");
    };
    pin.number = "2".into();
    let taken = SymbolError::Taken("2".into());
    assert_eq!(editor.set_shape(1, Shape::Pin(pin)), Err(taken.clone()));
    let line = |number: &str| PinLine {
        number: number.into(),
        name: None,
        kind: PinKind::Passive,
        toward: Direction::Right,
    };
    assert_eq!(editor.set_pins(&[line("3"), line("2")]), Err(taken));
    editor.set_pins(&[line("3"), line("7")]).unwrap();
    assert_eq!(units(&editor), ["all: ", "A: 1 2", "B: 3 7"]);

    let taken = Err(SymbolError::UnitTaken("A".into()));
    assert_eq!(editor.rename_unit(1, " A "), taken);
    assert_eq!(editor.rename_unit(1, " "), Err(SymbolError::NoUnitName));
    assert_eq!(editor.rename_unit(5, "X"), Err(SymbolError::Missing));
    editor.rename_unit(1, "PWR").unwrap();
    assert_eq!(last_step(&editor), "Rename unit B to PWR");
    assert_eq!(title(&editor), "U?.PWR");
    let count = editor.steps().position();
    editor.rename_unit(1, "PWR").unwrap();
    assert_eq!(editor.steps().position(), count);
    // The letter is free again.
    editor.add_unit(false);
    assert_eq!(editor.units()[2].name, "B");
}

#[test]
fn shapes_are_moved_to_another_unit_or_to_all() {
    let mut editor = amplifier();
    editor.add_unit(false);
    editor.show_unit(Some(0));
    editor.select([2]);
    editor.move_to_unit(Some(1));
    assert_eq!(last_step(&editor), "Move pin 2 to unit B");
    assert_eq!(units(&editor), ["all: ", "A: 1", "B: 2"]);
    // It is shown there, still selected.
    assert_eq!(editor.unit(), Some(1));
    assert_eq!(editor.selection().iter().collect::<Vec<_>>(), [&0]);

    editor.show_unit(Some(0));
    editor.select_all();
    editor.move_to_unit(None);
    assert_eq!(last_step(&editor), "Move 2 shapes to all units");
    assert_eq!(units(&editor), ["all: 1", "A: ", "B: 2"]);
    // Every unit shows the box, but only the first one the pin.
    let shared = |editor: &SymbolEditor| {
        let texts = |item: &&nova_schematic::Item| matches!(item.figure, Figure::Text { .. });
        let items = &editor.shared().items;
        (!items.is_empty(), items.iter().filter(texts).count())
    };
    assert_eq!(shared(&editor), (false, 0));
    editor.show_unit(Some(0));
    assert_eq!(shared(&editor), (true, 1));
    editor.show_unit(Some(1));
    assert_eq!(shared(&editor), (true, 0));
    // What is shared is not touched here.
    assert_eq!(editor.hit(g(0, 0), 0), None);
}

#[test]
fn a_part_with_one_unit_left_is_in_one_piece() {
    let mut editor = amplifier();
    editor.add_unit(true);
    editor.add_unit(true);
    editor.delete_unit(1);
    assert_eq!(units(&editor), ["all: ", "A: 1 2", "C: 5 6"]);
    assert_eq!(
        (editor.unit(), last_step(&editor)),
        (Some(1), "Delete unit B")
    );
    editor.delete_unit(1);
    assert_eq!(units(&editor), ["all: 1 2"]);
    assert_eq!((editor.unit(), editor.shapes().len()), (None, 3));
}

#[test]
fn units_of_a_group_are_taken_over_until_they_are_changed() {
    let unit = |name: &str| SymbolUnit {
        name: name.into(),
        shapes: vec![Shape::Stroke {
            from: g(0, 0),
            to: g(1, 0),
        }],
    };
    let group = SymbolInfo {
        units: vec![unit("A"), unit("B")],
        ..SymbolInfo::default()
    };
    let mut editor = SymbolEditor::new(SymbolInfo::default(), group.clone());
    assert_eq!((editor.unit(), editor.shapes().len()), (Some(0), 1));
    editor.set_properties(SymbolInfo {
        about: Some("dual".into()),
        ..SymbolInfo::default()
    });
    assert!(editor.symbol().units.is_empty());
    editor.show_unit(Some(1));
    editor.select([0]);
    editor.move_selection(g(1, 0));
    let own = &editor.symbol().units;
    assert_eq!((own.len(), &own[0]), (2, &group.units[0]));
    assert_ne!(own[1], group.units[1]);
    // Its properties can be changed and its units stay.
    editor.set_properties(SymbolInfo::default());
    assert_eq!(editor.symbol().units.len(), 2);
}
