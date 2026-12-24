//! Drawing buses, and taking nets out of them.

use nova_core::{Id, LabelKind, Point, Project, Schematic, nets};
use nova_parser::parser::sym_parser::parse_sym_str;
use nova_schematic::{DEFAULT_SYMBOLS, Editor, GRID, Layer, Tool, to_svg};

const R: &str = "std/Passive/R";
const NEAR: i64 = GRID / 4;

/// A point so many grid steps right of and below the origin.
fn g(x: i64, y: i64) -> Point {
    Point {
        x: x * GRID,
        y: y * GRID,
    }
}

fn editor() -> Editor {
    let mut project = Project::default();
    project.libraries.symbols = vec![parse_sym_str(DEFAULT_SYMBOLS).unwrap()];
    Editor::new(project)
}

fn schematic(editor: &Editor) -> &Schematic {
    &editor.project().schematic
}

/// An editor with a bus `D[0..2]` from the origin 20 steps down.
fn with_bus() -> (Editor, Id) {
    let mut editor = editor();
    let bus = editor.add_bus(g(0, 0), g(0, 20)).unwrap()[0];
    (editor.add_label("D[0..2]", LabelKind::Signal, g(0, 0))).unwrap();
    (editor, bus)
}

#[test]
fn a_bus_is_drawn_like_a_wire() {
    let mut editor = editor();
    editor.set_tool(Tool::Bus { from: None });
    editor.click(g(0, 0), NEAR, false).unwrap();
    let preview = editor.preview(g(5, 5), NEAR);
    assert_eq!(preview.len(), 2);
    assert!(preview.iter().all(|item| item.layer == Layer::Bus));
    editor.click(g(5, 5), NEAR, false).unwrap();
    assert_eq!(
        (
            schematic(&editor).buses.len(),
            schematic(&editor).wires.len()
        ),
        (2, 0)
    );
    assert_eq!(editor.history().undo_names().next(), Some("Draw bus"));
    // It goes on from there until a click in the same place.
    assert_eq!(
        *editor.tool(),
        Tool::Bus {
            from: Some(g(5, 5))
        }
    );
    editor.click(g(5, 5), NEAR, false).unwrap();
    assert_eq!(*editor.tool(), Tool::Bus { from: None });

    let items = || editor.drawing().items.iter();
    assert!(items().all(|item| item.layer == Layer::Bus && item.width > 0));
    assert!(to_svg(editor.drawing()).contains("stroke-width"));
    let id = *schematic(&editor).buses.keys().next().unwrap();
    assert!(editor.hit(g(5, 3), NEAR).is_some());
    assert!(editor.is_connection(g(5, 3)));
    editor.select([id]);
    editor.delete_selection().unwrap();
    assert_eq!(schematic(&editor).buses.len(), 1);
}

#[test]
fn a_wire_ends_on_a_bus() {
    let (mut editor, bus) = with_bus();
    editor.set_tool(Tool::Wire { from: None });
    editor.click(g(8, 4), NEAR, false).unwrap();
    editor.click(g(0, 4), NEAR, false).unwrap();
    assert_eq!(*editor.tool(), Tool::Wire { from: None });
    // Where one leaves a bus is no dot.
    let dots = editor.drawing().items.iter();
    assert_eq!(dots.filter(|item| item.layer == Layer::Junction).count(), 0);

    // The end of a bus takes what ends there along.
    editor.add_wire(g(0, 20), g(5, 20)).unwrap();
    editor.select([bus]);
    editor.move_selection(g(-2, 0)).unwrap();
    let ends: Vec<Point> = (schematic(&editor).wires.values())
        .flat_map(|wire| [wire.from, wire.to])
        .collect();
    assert!(ends.contains(&g(-2, 20)), "{ends:?}");
    editor.rotate_selection().unwrap();
    let turned = schematic(&editor).buses[&bus];
    assert_eq!(turned.from.y, turned.to.y);
}

#[test]
fn nets_are_taken_out_of_a_bus() {
    let (mut editor, bus) = with_bus();
    editor.add_bus(g(0, 20), g(20, 20)).unwrap();
    editor.add_bus(g(0, 30), g(20, 30)).unwrap();
    let all = ["D0", "D1", "D2"];
    assert_eq!(editor.members_of(bus), all);
    let ids: Vec<Id> = schematic(&editor).buses.keys().copied().collect();
    let count = |id: &&Id| editor.members_of(**id).len() == 3;
    assert_eq!(ids.iter().filter(count).count(), 2);

    editor.take_out(bus, "D1").unwrap();
    let Tool::Member { names, from } = editor.tool() else {
        panic!("{:?}", editor.tool());
    };
    assert_eq!(
        (names.as_slice(), *from),
        (&all.map(String::from)[1..], None)
    );
    // Only a bus lets one out.
    editor.click(g(9, 9), NEAR, false).unwrap();
    assert!(matches!(editor.tool(), Tool::Member { from: None, .. }));
    editor.click(g(0, 4), NEAR, false).unwrap();
    assert!(!editor.preview(g(6, 4), NEAR).is_empty());
    editor.click(g(6, 4), NEAR, false).unwrap();
    let label = schematic(&editor)
        .labels
        .values()
        .find(|label| label.name == "D1");
    assert_eq!(label.unwrap().at, g(6, 4));
    assert_eq!(
        editor.history().undo_names().next(),
        Some("Take D1 out of a bus")
    );
    // The next one is in hand.
    let Tool::Member { names, .. } = editor.tool() else {
        panic!("{:?}", editor.tool());
    };
    assert_eq!(names.as_slice(), ["D2"]);
    editor.click(g(0, 6), NEAR, false).unwrap();
    editor.cancel();
    assert!(matches!(editor.tool(), Tool::Member { from: None, .. }));
    editor.click(g(0, 6), NEAR, false).unwrap();
    editor.click(g(6, 6), NEAR, false).unwrap();
    assert_eq!(*editor.tool(), Tool::Select);

    editor.place_symbol(R, g(6, 7), 0, false).unwrap();
    let ends = &editor.page().symbols.len();
    assert_eq!(*ends, 1);
    let names: Vec<String> = nets(editor.project())
        .into_iter()
        .map(|net| net.name)
        .collect();
    assert!(
        names.contains(&"D1".to_string()) && names.contains(&"D2".to_string()),
        "{names:?}"
    );
}
