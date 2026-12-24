//! Tests for the texts and figures that are drawn on a schematic.

use nova_core::{
    Align, Command, Contour, FIRST_SHEET, Id, Ink, InkShape, Object, Pen, PenKind, Place, Point,
    Project, Sketch, Text,
};
use nova_schematic::{Editor, Figure, GRID, Item, Layer, Tool, draw, to_pdf, to_svg};

fn at(x: i64, y: i64) -> Point {
    Point {
        x: x * GRID,
        y: y * GRID,
    }
}

fn text(says: &str) -> InkShape {
    InkShape::Text(Text {
        text: says.into(),
        at: at(0, 0),
        align: Align::Left,
        size: 1_000_000,
        turn: 0,
    })
}

fn frame(filled: bool) -> InkShape {
    InkShape::Polygon {
        contour: Contour::rectangle(at(-10, -10), at(10, 10)),
        filled,
    }
}

fn with(shape: InkShape, width: i64) -> (Project, Id) {
    let mut project = Project::default();
    let id = Id::from_u128(1);
    let ink = Ink { shape, width };
    project.schematic.sketches.insert(
        id,
        Sketch {
            sheet: FIRST_SHEET,
            ink,
        },
    );
    (project, id)
}

fn sketches(editor: &Editor) -> Vec<InkShape> {
    let sketches = editor.project().schematic.sketches.values();
    sketches.map(|sketch| sketch.ink.shape.clone()).collect()
}

fn on_sketches(project: &Project) -> Vec<Item> {
    let mut items = draw(project, &Place::default()).items;
    items.retain(|item| item.layer == Layer::Sketch);
    items
}

#[test]
fn a_text_has_a_figure_for_each_of_its_lines() {
    let (project, id) = with(text("Supply\n5 V, 2 A"), 0);
    let items = on_sketches(&project);
    let lines: Vec<(&str, Point)> = (items.iter())
        .map(|item| match &item.figure {
            Figure::Text { text, at, .. } => (text.as_str(), *at),
            other => panic!("{other:?} is no text"),
        })
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!((lines[0].0, lines[1].0), ("Supply", "5 V, 2 A"));
    assert!(lines[1].1.y > lines[0].1.y + 1_000_000);
    assert!(items.iter().all(|item| item.id == Some(id)));
}

#[test]
fn a_figure_is_as_wide_as_it_says_in_files_too() {
    let line = |to| InkShape::Line { from: at(0, 0), to };
    let (mut project, _) = with(line(at(5, 0)), 400_000);
    assert_eq!(on_sketches(&project)[0].width, 400_000);
    let drawing = draw(&project, &Place::default());
    assert!(to_svg(&drawing).contains("stroke-width=\"0.4\"/>"));
    let wide = to_pdf([("", drawing)]).unwrap();
    // One that says nothing is like the other lines.
    let ink = Ink {
        shape: line(at(0, 5)),
        width: 0,
    };
    project.schematic.sketches.clear();
    (project.schematic.sketches).insert(
        Id::from_u128(1),
        Sketch {
            sheet: FIRST_SHEET,
            ink,
        },
    );
    let drawing = draw(&project, &Place::default());
    assert_eq!(to_svg(&drawing).matches("stroke-width").count(), 1);
    assert_ne!(to_pdf([("", drawing)]).unwrap(), wide);
}

#[test]
fn a_filled_figure_leaves_what_is_on_it_to_be_picked() {
    let (mut project, frame_id) = with(frame(true), 0);
    let wire = Id::from_u128(2);
    let (from, to) = (at(-5, 0), at(5, 0));
    (project.schematic.wires).insert(
        wire,
        nova_core::Wire {
            sheet: FIRST_SHEET,
            from,
            to,
        },
    );
    let editor = Editor::new(project);
    assert_eq!(editor.hit(at(0, 0), 100), Some(wire));
    assert_eq!(editor.hit(at(0, 5), 100), Some(frame_id));
    assert_eq!(editor.hit_box(at(-11, -11), at(11, 11)).len(), 2);

    // Of an empty one only the line is hit.
    let (project, frame_id) = with(frame(false), 0);
    let mut editor = Editor::new(project);
    assert_eq!(editor.hit(at(0, 5), 100), None);
    assert_eq!(editor.hit(at(10, 5), 100), Some(frame_id));
    editor.select_all();
    assert_eq!(editor.selection().len(), 1);
}

#[test]
fn the_pen_draws_figures() {
    let mut editor = Editor::new(Project::default());
    editor.set_tool(editor.pen_tool(PenKind::Box));
    editor.click(at(0, 0), 100, false).unwrap();
    assert!(!editor.preview(at(3, 3), 100).is_empty());
    editor.click(at(4, 4), 100, false).unwrap();
    let contour = Contour::rectangle(at(0, 0), at(4, 4));
    let filled = false;
    assert_eq!(sketches(&editor), [InkShape::Polygon { contour, filled }]);
    assert_eq!(editor.history().undo_names().next(), Some("Draw polygon"));

    // What is begun is given up first, then the tool.
    editor.click(at(0, 0), 100, false).unwrap();
    editor.cancel();
    assert!(matches!(editor.tool(), Tool::Draw(pen) if pen.begun().is_empty()));
    editor.cancel();
    assert_eq!(*editor.tool(), Tool::Select);
}

#[test]
fn a_new_text_is_selected_to_be_written() {
    let mut editor = Editor::new(Project::default());
    editor.set_tool(Tool::Draw(Pen::new(PenKind::Text, GRID)));
    editor.click(at(2, 2), 100, false).unwrap();
    assert_eq!(editor.selection().len(), 1);
    assert!(matches!(&sketches(&editor)[0], InkShape::Text(text) if text.at == at(2, 2)));
    // The next one is as high as this one.
    let id = *editor.selection().first().unwrap();
    let mut shape = sketches(&editor)[0].clone();
    if let InkShape::Text(text) = &mut shape {
        text.size = 3_000_000;
    }
    let ink = Ink { shape, width: 0 };
    let change = Command::Replace(
        id,
        Object::Sketch(Sketch {
            sheet: FIRST_SHEET,
            ink,
        }),
    );
    editor.execute("Edit text", vec![change]).unwrap();
    let Tool::Draw(pen) = editor.pen_tool(PenKind::Text) else {
        panic!("it is no pen");
    };
    let next = pen.clone().click(at(0, 0));
    assert!(matches!(next, Some(InkShape::Text(text)) if text.size == 3_000_000));
}

#[test]
fn drawings_are_moved_turned_and_copied() {
    let (project, id) = with(text("IN"), 0);
    let mut editor = Editor::new(project);
    let start = sketches(&editor);
    editor.select([id]);
    editor.move_selection(at(1, 2)).unwrap();
    assert!(matches!(&sketches(&editor)[0], InkShape::Text(text) if text.at == at(1, 2)));
    assert_eq!(editor.history().undo_names().next(), Some("Move text"));
    editor.undo();
    for turns in 1..=4 {
        editor.rotate().unwrap();
        assert_eq!(sketches(&editor) == start, turns == 4, "{turns}");
    }
    editor.flip().unwrap();
    assert!(matches!(&sketches(&editor)[0], InkShape::Text(text) if text.align == Align::Right));

    assert!(editor.copy());
    editor.paste(at(20, 20)).unwrap();
    let drawn = sketches(&editor);
    assert_eq!(drawn.len(), 2);
    assert!(
        (drawn.iter()).any(|shape| matches!(shape, InkShape::Text(text) if text.at == at(20, 20)))
    );
    editor.delete_selection().unwrap();
    assert_eq!(sketches(&editor).len(), 1);
}
