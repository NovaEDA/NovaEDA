//! Editing a design with several sheets.

use nova_core::{FIRST_SHEET, Id, LabelKind, Point, Project, Schematic, nets};
use nova_parser::parser::sym_parser::parse_sym_str;
use nova_schematic::{
    DEFAULT_SYMBOLS, Drawing, EditError, Editor, Figure, GRID, Item, Layer, TooLarge, Tool, draw,
    to_pdf,
};

const R: &str = "std/Passive/R";
const NEAR: i64 = GRID / 4;

/// A point so many grid steps right of and below the origin.
fn g(x: i64, y: i64) -> Point {
    Point {
        x: x * GRID,
        y: y * GRID,
    }
}

/// A design with a second sheet `Power`, which is shown. `R1` is on the first
/// one and `R2` on the second one, both in one place.
fn editor() -> (Editor, Id, [Id; 2]) {
    let mut project = Project::default();
    project.libraries.symbols = vec![parse_sym_str(DEFAULT_SYMBOLS).unwrap()];
    let mut editor = Editor::new(project);
    let first = editor.place_symbol(R, g(0, 0), 0, false).unwrap();
    let power = editor.add_sheet("Power", |_| false).unwrap();
    let second = editor.place_symbol(R, g(0, 0), 0, false).unwrap();
    (editor, power, [first, second])
}

fn schematic(editor: &Editor) -> &Schematic {
    &editor.project().schematic
}

fn names(editor: &Editor) -> Vec<&str> {
    let sheets = schematic(editor).sheets.iter();
    sheets.map(|sheet| sheet.title()).collect()
}

fn last_step(editor: &Editor) -> &str {
    editor.history().undo_names().next().unwrap()
}

#[test]
fn a_new_sheet_is_shown_and_takes_what_is_drawn() {
    let (mut editor, power, [first, second]) = editor();
    assert_eq!(editor.sheet(), power);
    assert_eq!(names(&editor), ["Main", "Power"]);
    assert_eq!(schematic(&editor).sheets[1].file, "sheets/Power.nva_sch");
    assert_eq!(schematic(&editor).symbols[&first].sheet, FIRST_SHEET);
    assert_eq!(schematic(&editor).symbols[&second].sheet, power);
    // Numbers go over all sheets.
    assert_eq!(schematic(&editor).symbols[&second].reference, "R2");

    editor.add_wire(g(0, 3), g(5, 6)).unwrap();
    editor.add_label("OUT", LabelKind::Signal, g(5, 6)).unwrap();
    editor.add_no_connect(g(0, -3)).unwrap();
    let page = schematic(&editor).page(power);
    assert_eq!((page.wires.len(), page.labels.len()), (2, 1));
    assert_eq!(page.no_connects.len(), 1);
    // The mark in the same place on the other sheet is another one.
    editor.show_sheet(FIRST_SHEET);
    editor.add_no_connect(g(0, -3)).unwrap();
    assert_eq!(schematic(&editor).no_connects.len(), 2);
}

#[test]
fn only_the_shown_sheet_is_drawn_and_picked() {
    let (mut editor, power, [first, second]) = editor();
    let shown = |editor: &Editor| -> Vec<Id> {
        let mut ids: Vec<Id> = editor.drawing().items.iter().filter_map(|i| i.id).collect();
        ids.dedup();
        ids
    };
    assert_eq!(shown(&editor), [second]);
    assert_eq!(editor.hit(g(0, 0), NEAR), Some(second));
    editor.select_all();
    assert_eq!(*editor.selection(), [second].into());
    assert_eq!(*editor.drawing(), draw(editor.project(), editor.place()));

    editor.set_tool(Tool::Wire {
        from: Some(g(9, 9)),
    });
    editor.show_sheet(FIRST_SHEET);
    assert!(editor.selection().is_empty());
    // The wire that was begun belongs to the other sheet.
    assert_eq!(*editor.tool(), Tool::Wire { from: None });
    assert_eq!(shown(&editor), [first]);
    assert_eq!(editor.hit(g(0, 0), NEAR), Some(first));
    assert_eq!(editor.hit_box(g(-9, -9), g(9, 9)), [first]);

    // Wires connect only to what is on their sheet.
    editor.add_wire(g(20, 0), g(25, 0)).unwrap();
    assert!(editor.is_connection(g(20, 0)));
    editor.show_sheet(power);
    assert!(!editor.is_connection(g(20, 0)));
    let near = Point {
        x: 20 * GRID + NEAR / 2,
        y: 0,
    };
    assert_eq!(editor.connect_point(near, NEAR), g(20, 0));
    // A sheet that is not there is not shown.
    editor.show_sheet(Id::from_u128(9));
    assert_eq!(editor.sheet(), power);
}

#[test]
fn objects_are_shown_on_their_sheet() {
    let (mut editor, power, [first, second]) = editor();
    editor.show([first]);
    assert_eq!(editor.sheet(), FIRST_SHEET);
    assert_eq!(*editor.selection(), [first].into());
    // If some are on the sheet that is shown, it stays.
    editor.show([second, first]);
    assert_eq!(editor.sheet(), FIRST_SHEET);
    assert_eq!(*editor.selection(), [first].into());
    editor.show([second]);
    assert_eq!(editor.sheet(), power);
    editor.show([Id::from_u128(9)]);
    assert_eq!(editor.sheet(), power);
    assert!(editor.selection().is_empty());
}

#[test]
fn what_is_moved_stays_on_its_sheet() {
    let (mut editor, power, [first, second]) = editor();
    editor.add_wire(g(0, 3), g(5, 3)).unwrap();
    editor.select([second]);
    editor.move_selection(g(0, 2)).unwrap();
    let page = schematic(&editor).page(power);
    assert_eq!(page.wires.len(), 2);
    assert_eq!(schematic(&editor).wires.len(), 2);
    assert_eq!(schematic(&editor).symbols[&first].at, g(0, 0));
}

#[test]
fn copies_are_put_on_the_shown_sheet() {
    let (mut editor, _, [_, second]) = editor();
    editor.select([second]);
    editor.copy();
    editor.show_sheet(FIRST_SHEET);
    editor.paste(g(20, 0)).unwrap();
    assert_eq!(schematic(&editor).page(FIRST_SHEET).symbols.len(), 2);
    assert_eq!(editor.selection().len(), 1);
}

#[test]
fn what_is_selected_can_go_to_another_sheet() {
    let (mut editor, power, [_, second]) = editor();
    editor.select([second]);
    editor.move_to_sheet(FIRST_SHEET).unwrap();
    assert_eq!(schematic(&editor).symbols[&second].sheet, FIRST_SHEET);
    assert_eq!(editor.sheet(), FIRST_SHEET);
    assert_eq!(*editor.selection(), [second].into());
    assert_eq!(last_step(&editor), "Move R2 to Main");
    editor.undo();
    assert_eq!(schematic(&editor).symbols[&second].sheet, power);
}

#[test]
fn sheets_are_renamed_and_moved() {
    let (mut editor, power, _) = editor();
    let audio = editor.add_sheet(" Audio ", |_| false).unwrap();
    editor.rename_sheet(power, "Supply").unwrap();
    assert_eq!(names(&editor), ["Main", "Supply", "Audio"]);
    assert_eq!(last_step(&editor), "Rename sheet Power to Supply");
    // Its file stays, and so does what is on it.
    assert_eq!(schematic(&editor).sheets[1].file, "sheets/Power.nva_sch");

    editor.move_sheet(audio, 1).unwrap();
    assert_eq!(names(&editor), ["Main", "Audio", "Supply"]);
    // The first one stays the first.
    editor.move_sheet(audio, 0).unwrap();
    editor.move_sheet(FIRST_SHEET, 2).unwrap();
    assert_eq!(names(&editor), ["Main", "Audio", "Supply"]);
    editor.move_sheet(audio, 99).unwrap();
    assert_eq!(names(&editor), ["Main", "Supply", "Audio"]);

    let steps = editor.history().undo_names().count();
    for name in ["AUDIO", "main"] {
        let error = editor.rename_sheet(power, name).unwrap_err();
        assert!(matches!(error, EditError::SheetName(_)), "{error}");
    }
    let error = editor.add_sheet("supply", |_| false).unwrap_err();
    assert!(matches!(error, EditError::SheetName(_)), "{error}");
    let error = editor.add_sheet(" ", |_| false).unwrap_err();
    assert!(matches!(error, EditError::EmptyName), "{error}");
    // Only the case of its own name is changed.
    editor.rename_sheet(audio, "AUDIO").unwrap();
    // The same name is no step.
    editor.rename_sheet(audio, "AUDIO").unwrap();
    assert_eq!(editor.history().undo_names().count(), steps + 1);
}

#[test]
fn a_new_sheet_gets_a_file_that_is_free() {
    let (mut editor, ..) = editor();
    let on_disk = |file: &str| file == "sheets/A_B.nva_sch";
    let id = editor.add_sheet("A/B", on_disk).unwrap();
    let file = |editor: &Editor, id| schematic(editor).sheet(id).unwrap().file.clone();
    assert_eq!(file(&editor, id), "sheets/A_B_2.nva_sch");
    // A name that was used before does not lead to a file that is in use.
    let power = schematic(&editor).sheets[1].id;
    editor.rename_sheet(power, "Supply").unwrap();
    let id = editor.add_sheet("power", |_| false).unwrap();
    assert_eq!(file(&editor, id), "sheets/power_2.nva_sch");
}

#[test]
fn a_sheet_is_deleted_with_what_is_on_it() {
    let (mut editor, power, [first, second]) = editor();
    editor.add_wire(g(0, 3), g(5, 3)).unwrap();
    let before = editor.project().clone();
    editor.delete_sheet(power).unwrap();
    assert_eq!(names(&editor), ["Main"]);
    assert_eq!(editor.sheet(), FIRST_SHEET);
    let left: Vec<Id> = schematic(&editor).ids().collect();
    assert_eq!(left, [first]);
    assert_eq!(last_step(&editor), "Delete sheet Power");

    editor.undo();
    assert_eq!(*editor.project(), before);
    assert_eq!(editor.sheet(), power, "what came back is shown");
    assert!(editor.object(second).is_some());

    let error = editor.delete_sheet(FIRST_SHEET).unwrap_err();
    assert!(matches!(error, EditError::FirstSheet), "{error}");
    let error = editor.delete_sheet(Id::from_u128(9)).unwrap_err();
    assert!(matches!(error, EditError::Missing), "{error}");
}

#[test]
fn undoing_goes_to_the_sheet_that_changes() {
    let (mut editor, power, [first, _]) = editor();
    editor.show_sheet(FIRST_SHEET);
    editor.set_value(first, "10k").unwrap();
    editor.show_sheet(power);
    editor.undo();
    assert_eq!(editor.sheet(), FIRST_SHEET);
    editor.undo();
    assert_eq!(editor.sheet(), power, "R2 was placed there");
    editor.redo();
    assert_eq!(editor.sheet(), power);
    editor.redo();
    assert_eq!(editor.sheet(), FIRST_SHEET);
    editor.go_to(0).unwrap();
    assert_eq!(names(&editor), ["Main"]);
}

#[test]
fn a_net_is_highlighted_on_every_sheet() {
    let (mut editor, power, _) = editor();
    editor.add_label("OUT", LabelKind::Global, g(0, 3)).unwrap();
    editor.show_sheet(FIRST_SHEET);
    editor.add_label("OUT", LabelKind::Global, g(0, 3)).unwrap();
    editor.add_wire(g(0, 3), g(0, 6)).unwrap();
    editor.add_wire(g(0, 6), g(5, 6)).unwrap();
    editor.add_wire(g(0, 6), g(0, 9)).unwrap();
    // Three wires meet here on both sheets, but on the other one in no net.
    editor.show_sheet(power);
    editor.add_wire(g(-5, 6), g(5, 6)).unwrap();
    editor.add_wire(g(0, 6), g(0, 9)).unwrap();
    assert_eq!(
        nets(editor.project())
            .iter()
            .filter(|net| net.pins.len() == 2)
            .count(),
        1
    );

    assert!(editor.highlight_net("OUT"));
    let layers = |editor: &Editor| -> Vec<Layer> {
        let shown = editor.highlight().unwrap();
        let items = editor.drawing().items.iter().enumerate();
        let mut layers = Vec::new();
        for (number, item) in items.filter(|(number, _)| shown.contains(*number)) {
            if !layers.contains(&item.layer) {
                layers.push(item.layer);
            }
            let _ = number;
        }
        layers
    };
    let found = layers(&editor);
    assert!(found.contains(&Layer::Label) && found.contains(&Layer::Pin));
    assert!(!found.contains(&Layer::Junction) && !found.contains(&Layer::Wire));
    editor.show_sheet(FIRST_SHEET);
    let found = layers(&editor);
    assert!(found.contains(&Layer::Junction) && found.contains(&Layer::Wire));
}

#[test]
fn a_global_label_is_drawn_as_a_flag() {
    let (mut editor, ..) = editor();
    let id = editor.add_label("OUT", LabelKind::Global, g(9, 9)).unwrap();
    let items: Vec<_> = (editor.drawing().items.iter())
        .filter(|item| item.id == Some(id))
        .collect();
    assert!(items.iter().all(|item| item.layer == Layer::Label));
    let Figure::Path { points, closed, .. } = &items[0].figure else {
        panic!("{items:?}");
    };
    assert!(*closed && points.contains(&g(9, 9)));
    // The name is inside.
    let (low, high) = items[0].figure.bounds();
    let (from, to) = items[1].figure.bounds();
    assert!(low.x < from.x && to.x < high.x, "{items:?}");
    assert!(low.y <= from.y && to.y <= high.y, "{items:?}");
}

#[test]
fn a_document_has_a_page_for_each_sheet() {
    let (mut editor, power, _) = editor();
    editor.rename_sheet(power, "Power (5V)").unwrap();
    let drawings = editor.places().iter();
    let drawings = drawings.map(|(place, title)| (title, draw(editor.project(), place)));
    let pdf = to_pdf(drawings).unwrap();
    assert!(pdf.contains("/Count 2 >>"), "{pdf}");
    assert_eq!(pdf.matches("/Type /Page ").count(), 2);
    assert!(pdf.contains("(R1) Tj") && pdf.contains("(R2) Tj"));
    // Each has its name on it, and the list of contents of the reader too.
    assert!(pdf.contains("(Power \\(5V\\)) Tj"), "{pdf}");
    let title: String = "Power (5V)"
        .encode_utf16()
        .map(|unit| format!("{unit:04X}"))
        .collect();
    assert!(pdf.contains(&format!("/Title <FEFF{title}>")), "{pdf}");
    let start: usize = pdf.lines().rev().nth(1).unwrap().parse().unwrap();
    let offsets = pdf[start..]
        .lines()
        .skip(3)
        .map_while(|line| line.get(..10)?.parse::<usize>().ok());
    let mut count = 0;
    for (number, offset) in offsets.enumerate() {
        assert!(pdf[offset..].starts_with(&format!("{} 0 obj", number + 1)));
        count += 1;
    }
    assert_eq!(pdf.matches(" 0 obj\n").count(), count);
}

#[test]
fn a_document_is_not_made_of_endless_pages() {
    let points = (0..300_000).map(|number| g(number % 1000, number));
    let figure = Figure::Path {
        points: points.collect(),
        closed: false,
        filled: false,
    };
    let item = Item {
        id: None,
        pin: None,
        layer: Layer::Sketch,
        width: 0,
        figure,
    };
    let drawing = Drawing { items: vec![item] };
    let mut asked = 0;
    let pages = std::iter::repeat_with(|| {
        asked += 1;
        ("Again", drawing.clone())
    });
    assert_eq!(to_pdf(pages), Err(TooLarge));
    assert!(asked < 100, "{asked}");
}
