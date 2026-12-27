//! Showing one net apart from the others.

use nova_core::{Id, LabelKind, NetPin, Point, Project};
use nova_parser::parser::sym_parser::parse_sym_str;
use nova_schematic::{DEFAULT_SYMBOLS, Editor, Figure, GRID, Layer, Tool};

const R: &str = "std/Passive/R";
const NEAR: i64 = GRID / 4;

/// A point so many grid steps right of and below the origin.
fn g(x: i64, y: i64) -> Point {
    Point {
        x: x * GRID,
        y: y * GRID,
    }
}

/// `R1` and `R2` side by side, with their lower pins joined by a wire that has
/// a corner and a dot, and a third part `R3` that is not connected.
fn editor() -> (Editor, [Id; 3]) {
    let mut project = Project::default();
    project.libraries.symbols = vec![parse_sym_str(DEFAULT_SYMBOLS).unwrap()];
    let mut editor = Editor::new(project);
    let parts = [0, 10, 20].map(|x| editor.place_symbol(R, g(x, 0), 0, false).unwrap());
    editor.add_wire(g(0, 3), g(0, 6)).unwrap();
    editor.add_wire(g(0, 6), g(10, 6)).unwrap();
    editor.add_wire(g(10, 6), g(10, 3)).unwrap();
    editor.add_wire(g(5, 6), g(5, 9)).unwrap();
    (editor, parts)
}

fn name(editor: &Editor) -> Option<&str> {
    editor.highlight().map(|shown| shown.net().name.as_str())
}

/// What is shown highlighted: pins as `R1.2`, and the layers of the rest.
fn highlighted(editor: &Editor) -> Vec<String> {
    let Some(shown) = editor.highlight() else {
        return Vec::new();
    };
    let symbols = &editor.project().schematic.symbols;
    let items = editor.drawing().items.iter().enumerate();
    let mut found: Vec<String> = items
        .filter(|(number, _)| shown.contains(*number))
        .map(|(_, item)| match (item.pin, item.id) {
            (Some(pin), Some(id)) => format!("{}.{}", symbols[&id].reference, pin + 1),
            _ => format!("{:?}", item.layer),
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

#[test]
fn a_wire_shows_its_whole_net_with_the_pins_and_dots() {
    let (mut editor, _) = editor();
    assert!(editor.highlight().is_none());
    assert!(editor.highlight_at(g(3, 6), NEAR));
    assert_eq!(name(&editor), Some("N_R1_2"));
    assert_eq!(highlighted(&editor), ["Junction", "R1.2", "R2.2", "Wire"]);
}

#[test]
fn a_pin_shows_its_net_and_no_other_pin_of_the_symbol() {
    let (mut editor, _) = editor();
    // On the line of the pin, away from its end.
    let at = Point {
        x: 0,
        y: 3 * GRID - GRID / 2,
    };
    assert!(editor.highlight_at(at, NEAR));
    assert_eq!(highlighted(&editor), ["Junction", "R1.2", "R2.2", "Wire"]);
    // A pin that nothing touches is a net of its own.
    assert!(editor.highlight_at(g(20, -3), NEAR));
    assert_eq!(highlighted(&editor), ["R3.1"]);
}

#[test]
fn labels_of_one_name_are_shown_together() {
    let (mut editor, _) = editor();
    editor.add_label("OUT", LabelKind::Signal, g(5, 9)).unwrap();
    editor
        .add_label("OUT", LabelKind::Signal, g(20, 3))
        .unwrap();
    assert!(editor.highlight_at(g(20, 3), NEAR));
    assert_eq!(name(&editor), Some("OUT"));
    let shown = highlighted(&editor);
    assert_eq!(shown, ["Junction", "Label", "R1.2", "R2.2", "R3.2", "Wire"]);
}

#[test]
fn where_no_net_is_nothing_is_shown() {
    let (mut editor, _) = editor();
    editor.highlight_at(g(3, 6), NEAR);
    // The middle of a symbol belongs to no net.
    assert!(!editor.highlight_at(g(0, 0), NEAR));
    assert!(editor.highlight().is_none());

    editor.highlight_at(g(3, 6), NEAR);
    editor.clear_highlight();
    assert!(editor.highlight().is_none());
}

#[test]
fn it_follows_the_design() {
    let (mut editor, _) = editor();
    let wire = editor.hit(g(3, 6), NEAR).unwrap();
    editor.highlight_at(g(3, 6), NEAR);
    editor.add_wire(g(10, 6), g(20, 6)).unwrap();
    editor.add_wire(g(20, 6), g(20, 3)).unwrap();
    assert_eq!(
        highlighted(&editor),
        ["Junction", "R1.2", "R2.2", "R3.2", "Wire"]
    );
    // The wire that was clicked is gone: what is left of the net stays.
    editor.select([wire]);
    editor.delete_selection().unwrap();
    assert_eq!(highlighted(&editor), ["R1.2", "Wire"]);
    editor.undo();
    assert!(highlighted(&editor).contains(&"R3.2".to_string()));

    editor.select_all();
    editor.delete_selection().unwrap();
    assert!(editor.highlight().is_none());
}

#[test]
fn a_tool_highlights_what_is_clicked_until_escape() {
    let (mut editor, _) = editor();
    editor.set_tool(Tool::Highlight);
    editor.click(g(3, 6), NEAR, false).unwrap();
    assert_eq!(name(&editor), Some("N_R1_2"));
    assert!(editor.selection().is_empty());
    // It is not a step that could be undone.
    assert_eq!(editor.history().undo_names().next(), Some("Draw wire"));

    // Putting the tool away keeps what is shown, and once more ends it.
    editor.cancel();
    assert_eq!(*editor.tool(), Tool::Select);
    assert!(editor.highlight().is_some());
    editor.cancel();
    assert!(editor.highlight().is_none());
}

#[test]
fn the_drawing_says_which_pin_a_figure_is_of() {
    let (editor, parts) = editor();
    let pins: Vec<(usize, Layer)> = (editor.drawing().items.iter())
        .filter(|item| item.id == Some(parts[0]))
        .filter_map(|item| Some((item.pin?, item.layer)))
        .collect();
    let expected = [
        (0, Layer::Pin),
        (1, Layer::Pin),
        (0, Layer::PinText),
        (1, Layer::PinText),
    ];
    assert_eq!(pins, expected);
    let ends = editor.drawing().items.iter().filter(|item| {
        item.pin == Some(1) && matches!(item.figure, Figure::Line { from, .. } if from == g(0, 3))
    });
    assert_eq!(ends.count(), 1);
}

#[test]
fn a_net_is_highlighted_by_its_name() {
    let (mut editor, _) = editor();
    assert!(editor.highlight_net("N_R1_2"));
    assert_eq!(name(&editor), Some("N_R1_2"));
    let by_name = highlighted(&editor);
    editor.highlight_at(g(0, 5), NEAR);
    assert_eq!(highlighted(&editor), by_name);
    // It is found again after a change, as one that was clicked is.
    editor.highlight_net("N_R1_2");
    editor.add_wire(g(5, 9), g(9, 9)).unwrap();
    assert_eq!(name(&editor), Some("N_R1_2"));
    assert!(!editor.highlight_net("GND"));
    assert_eq!(name(&editor), None);
}

#[test]
fn pins_that_have_changed_places_are_shown_where_they_are() {
    let (editor, [first, ..]) = editor();
    let mut project = editor.project().clone();
    let symbol = project.schematic.symbols.get_mut(&first).unwrap();
    symbol.swaps.swap("1", "2");
    let mut editor = Editor::new(project);
    let pin = editor.pin_at(g(0, 3), NEAR).unwrap();
    assert_eq!((pin.symbol, pin.number.as_str()), (first, "1"));
    assert_eq!(editor.pin_end(&pin), Some(g(0, 3)));
    // Its place in the drawing is that of the pin that the library has there.
    editor.highlight_at(g(0, 5), NEAR);
    let shown = highlighted(&editor);
    assert!(shown.contains(&"R1.2".to_string()), "{shown:?}");
    assert!(!shown.contains(&"R1.1".to_string()), "{shown:?}");
    let net = editor.highlight().unwrap().net();
    assert!(net.pins.contains(&pin));

    // It stays so for another symbol that has these pins, but no longer.
    let swaps = |editor: &Editor| editor.project().schematic.symbols[&first].swaps.clone();
    editor.set_symbol([first], "std/Passive/C").unwrap();
    assert_eq!(swaps(&editor).to_string(), "1 2");
    let mut project = editor.project().clone();
    let symbol = project.schematic.symbols.get_mut(&first).unwrap();
    symbol.swaps.swap("3", "4");
    let mut editor = Editor::new(project);
    editor.set_symbol([first], R).unwrap();
    assert_eq!(swaps(&editor).to_string(), "1 2");
}

#[test]
fn pins_are_found_by_place_and_places_by_pin() {
    let (editor, [first, ..]) = editor();
    let pin = editor.pin_at(g(0, 3), NEAR).unwrap();
    assert_eq!((pin.symbol, pin.number.as_str()), (first, "2"));
    assert_eq!(editor.pin_end(&pin), Some(g(0, 3)));
    assert_eq!(editor.pin_at(g(0, 6), NEAR), None, "only a wire is there");
    let none = NetPin {
        number: "9".into(),
        ..pin
    };
    assert_eq!(editor.pin_end(&none), None);
}
