//! Editing a design with several sheets.

use nova_core::{
    Area, FIRST_SHEET, Frame, Heading, Id, LabelKind, Point, Project, Schematic, Size, nets,
};
use nova_parser::parser::sym_parser::parse_sym_str;
use nova_schematic::{
    DEFAULT_SYMBOLS, Drawing, EditError, Editor, Figure, GRID, Item, Layer, TooLarge, Tool, draw,
    draw_sheets, to_pdf, to_svg,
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
    let drawing = Drawing {
        items: vec![item],
        paper: None,
    };
    let mut asked = 0;
    let pages = std::iter::repeat_with(|| {
        asked += 1;
        ("Again", drawing.clone())
    });
    assert_eq!(to_pdf(pages), Err(TooLarge));
    assert!(asked < 100, "{asked}");
}

fn paper(width: i64, height: i64) -> Size {
    Size {
        width: width * 1_000_000,
        height: height * 1_000_000,
    }
}

/// The texts of the frame and the title block with their sizes.
fn framed(drawing: &Drawing) -> Vec<(&str, i64)> {
    let items = drawing.items.iter();
    let texts = items.filter_map(|item| match &item.figure {
        Figure::Text { text, size, .. } if item.layer == Layer::Frame => Some((&**text, *size)),
        _ => None,
    });
    texts.collect()
}

#[test]
fn paper_is_chosen_for_sheets_and_put_around_what_is_drawn() {
    let (mut editor, power, _) = editor();
    let heading = || Heading {
        title: "Motor driver".into(),
        ..Heading::default()
    };
    let frames = |editor: &Editor| -> Vec<Option<Frame>> {
        let sheets = schematic(editor).sheets.iter();
        sheets.map(|sheet| sheet.frame).collect()
    };
    let steps = editor.history().undo_names().count();
    let a4 = paper(297, 210);
    editor.set_paper(&[power], Some(a4), heading()).unwrap();
    assert_eq!(last_step(&editor), "Change the paper and the title block");
    let [None, Some(frame)] = frames(&editor)[..] else {
        panic!("{:?}", frames(&editor));
    };
    // R2 is at the origin, about which the paper is then.
    assert_eq!(frame.size, a4);
    let middle = Point {
        x: frame.at.x + a4.width / 2,
        y: frame.at.y + a4.height / 2,
    };
    assert!(middle.x.abs() < 3 * GRID && middle.y.abs() < 3 * GRID);
    assert_eq!((frame.at.x % GRID, frame.at.y % GRID), (0, 0));

    // It stays there if it is changed or nothing is.
    editor.set_paper(&[power], Some(a4), heading()).unwrap();
    assert_eq!(editor.history().undo_names().count(), steps + 1);
    let a3 = paper(420, 297);
    (editor.set_paper(&[FIRST_SHEET, power], Some(a3), heading())).unwrap();
    assert_eq!(last_step(&editor), "Change the paper");
    assert_eq!(frames(&editor)[1].unwrap().at, frame.at);
    editor.set_paper(&[], None, Heading::default()).unwrap();
    assert_eq!(last_step(&editor), "Change the title block");

    // A new sheet is on such paper too, and what is on it can go anywhere.
    let third = editor.add_sheet("Audio", |_| false).unwrap();
    let new = frames(&editor)[2].unwrap();
    assert_eq!((new.at, new.size), (Point::default(), a3));
    editor.place_symbol(R, g(100, 100), 0, false).unwrap();
    editor.set_paper(&[third], Some(a4), heading()).unwrap();
    assert_eq!(frames(&editor)[2].unwrap().at, Point::default());

    let wrong = editor.set_paper(&[power], Some(paper(10, 10)), heading());
    assert!(matches!(wrong, Err(EditError::PaperSize)));
    for _ in 0..6 {
        assert!(editor.undo());
    }
    assert_eq!(frames(&editor), [None, None]);
    assert_eq!(schematic(&editor).heading, Heading::default());
}

#[test]
fn a_sheet_on_paper_has_a_frame_with_a_title_block() {
    let (mut editor, power, _) = editor();
    let long = "a very long name of a company ".repeat(20);
    let heading = Heading {
        title: "Motor\ndriver".into(),
        company: long.clone(),
        revision: "B".into(),
        date: "2026-12-27".into(),
        notes: (1..200).map(|number| format!("note {number}")).collect(),
    };
    let before = editor.drawing().clone();
    assert_eq!(before.paper, None);
    let a5 = paper(148, 210);
    editor
        .set_paper(&[power], Some(a5), heading.clone())
        .unwrap();
    let drawing = editor.drawing();
    let area = drawing.paper.unwrap();
    assert_eq!(drawing.bounds(), Some((area.from, area.to)));
    // What is drawn is over it as before.
    assert!(drawing.items.ends_with(&before.items));
    let count = drawing.items.len() - before.items.len();
    let is_inside = |item: &Item| {
        let (from, to) = item.figure.bounds();
        Area::around([from, to, area.from, area.to]) == Some(area)
    };
    let mut own = drawing.items[..count].iter();
    assert!(own.all(|item| item.layer == Layer::Frame && item.id.is_none() && is_inside(item)));

    let texts = framed(drawing);
    let size = |wanted: &str| {
        let mut found = texts.iter().filter(|(text, _)| *text == wanted);
        found.next().map(|(_, size)| *size)
    };
    for (text, high) in [
        ("Motor driver", 4),
        ("B", 1),
        ("2026-12-27", 2),
        ("A5", 2),
        ("2 of 2", 2),
        ("Power", 2),
        ("sheets/Power.nva_sch", 2),
        ("note 1", 2),
    ] {
        assert!(size(text) >= Some(high * 1_000_000), "{text}: {texts:?}");
    }
    assert!(size(long.trim()).unwrap() < 1_000_000);
    assert_eq!(size("note 199"), None);

    // The first sheet is on none, and the project gives the title if none is
    // said.
    assert_eq!(framed(&draw(editor.project(), &Default::default())), []);
    let mut project = editor.project().clone();
    project.name = "blink".into();
    project.schematic.heading = Heading::default();
    let drawings: Vec<_> = draw_sheets(&project).collect();
    assert_eq!(drawings[1].0, "Power");
    let texts = framed(&drawings[1].1);
    assert!(texts.contains(&("blink", 4_000_000)), "{texts:?}");
    assert!(!texts.iter().any(|(text, _)| *text == "Company"));
}

#[test]
fn a_sheet_is_printed_on_its_paper() {
    let (mut editor, power, _) = editor();
    let size = Some(paper(420, 297));
    editor
        .set_paper(&[power], size, Heading::default())
        .unwrap();
    let pdf = to_pdf(draw_sheets(editor.project())).unwrap();
    let boxes: Vec<_> = pdf.match_indices("/MediaBox [").collect();
    let boxes = boxes
        .iter()
        .map(|(at, _)| pdf[*at..].split(']').next().unwrap());
    assert_eq!(
        boxes.collect::<Vec<_>>(),
        [
            "/MediaBox [0 0 841.89 595.28",
            "/MediaBox [0 0 1190.55 841.89"
        ]
    );
    // Lines keep their width, as nothing is shrunk.
    assert_eq!(pdf.matches("0.425 w 1 J").count(), 2);
    // Only the first one needs its title at the edge.
    assert_eq!(pdf.matches("(Main) Tj").count(), 1);
    assert_eq!(pdf.matches("(Power) Tj").count(), 1);

    let svg = to_svg(editor.drawing());
    assert!(svg.contains("width=\"420mm\" height=\"297mm\""), "{svg}");

    // What goes over the edge is not lost.
    editor.place_symbol(R, g(400, 0), 0, false).unwrap();
    let pdf = to_pdf([("Power", editor.drawing().clone())]).unwrap();
    assert!(pdf.contains("/MediaBox [0 0 1190.55 841.89"));
    assert!(!pdf.contains("0.425 w 1 J"));
    let svg = to_svg(editor.drawing());
    assert!(!svg.contains("width=\"420mm\""), "{svg}");
}
