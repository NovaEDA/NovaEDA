//! Editing sheets that are inside of others.

use nova_core::{
    Block, FIRST_SHEET, Id, LabelKind, Part, Point, Project, Schematic, Size, id_in, nets,
};
use nova_parser::parser::sym_parser::parse_sym_str;
use nova_schematic::{
    DEFAULT_SYMBOLS, EditError, Editor, Figure, GRID, Layer, PinStep, Tool, draw,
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

/// A design with a sheet `Filter`, on which `R1` is between the ports `IN` and
/// `OUT`. The first sheet is shown, with the blocks `Left` and `Right`.
fn editor() -> (Editor, Id, [Id; 2]) {
    let mut project = Project::default();
    project.libraries.symbols = vec![parse_sym_str(DEFAULT_SYMBOLS).unwrap()];
    let mut editor = Editor::new(project);
    let filter = editor.add_sheet("Filter", |_| false).unwrap();
    editor.place_symbol(R, g(0, 0), 90_000, false).unwrap();
    editor.add_label("IN", LabelKind::Port, g(-3, 0)).unwrap();
    editor.add_label("OUT", LabelKind::Port, g(3, 0)).unwrap();
    editor.show_sheet(FIRST_SHEET);
    let sheet = schematic(&editor).sheets[1].clone();
    let blocks = [("Left", 10), ("Right", 40)]
        .map(|(name, x)| (editor.add_block(name, sheet.clone(), g(x, 10), g(x + 12, 20))).unwrap());
    (editor, filter, blocks)
}

fn schematic(editor: &Editor) -> &Schematic {
    &editor.project().schematic
}

fn block(editor: &Editor, id: Id) -> &Block {
    &schematic(editor).blocks[&id]
}

fn pins(editor: &Editor, id: Id) -> Vec<(&str, Point)> {
    let pins = block(editor, id).pins.iter();
    pins.map(|pin| (pin.name.as_str(), pin.at)).collect()
}

fn last_step(editor: &Editor) -> &str {
    editor.history().undo_names().next().unwrap()
}

/// The texts of a drawing in a layer.
fn texts(editor: &Editor, layer: Layer) -> Vec<&str> {
    let items = editor.drawing().items.iter();
    let texts = items.filter_map(|item| match &item.figure {
        Figure::Text { text, .. } if item.layer == layer => Some(text.as_str()),
        _ => None,
    });
    texts.collect()
}

#[test]
fn a_block_has_pins_for_the_ports_of_its_sheet() {
    let (editor, _, [left, _]) = editor();
    let shown = block(&editor, left);
    assert_eq!((shown.name.as_str(), shown.at), ("Left", g(10, 10)));
    assert_eq!(shown.file, "sheets/Filter.nva_sch");
    assert_eq!(shown.end(), g(22, 20));
    // Each is on the side that the port is on.
    assert_eq!(pins(&editor, left), [("IN", g(10, 12)), ("OUT", g(22, 12))]);
    assert_eq!(last_step(&editor), "Add block Right");
    for text in ["Left", "Right"] {
        assert!(texts(&editor, Layer::Reference).contains(&text));
    }
    assert_eq!(texts(&editor, Layer::Value), ["Filter", "Filter"]);
    assert_eq!(texts(&editor, Layer::PinText), ["IN", "OUT", "IN", "OUT"]);
    let bounds = editor.drawing().bounds_of(left).unwrap();
    assert!(bounds.0.x <= 10 * GRID && bounds.1.x >= 22 * GRID);
    // A click anywhere in it takes it, and its pins can be connected to.
    assert_eq!(editor.hit(g(16, 18), NEAR), Some(left));
    assert!(editor.is_connection(g(22, 12)));
}

#[test]
fn a_block_is_drawn_together_with_a_new_sheet() {
    let (mut editor, ..) = editor();
    let before = editor.project().clone();
    let error = editor.new_sheet("filter", |_| false).unwrap_err();
    assert!(matches!(error, EditError::SheetName(_)), "{error}");
    let sheet = editor.new_sheet("Power", |_| false).unwrap();
    editor.set_tool(Tool::Block {
        name: "Supply".into(),
        sheet: sheet.clone(),
        from: None,
    });
    editor.click(g(30, 40), NEAR, false).unwrap();
    assert!(matches!(editor.tool(), Tool::Block { from: Some(_), .. }));
    assert!(!editor.preview(g(20, 30), NEAR).is_empty());
    // From any corner to the other.
    editor.click(g(20, 30), NEAR, false).unwrap();
    assert_eq!(*editor.tool(), Tool::Select);
    let added = *editor.selection().first().unwrap();
    assert_eq!(block(&editor, added).at, g(20, 30));
    assert_eq!(block(&editor, added).end(), g(30, 40));
    assert_eq!(schematic(&editor).sheets.len(), 3);
    assert!(editor.enter(added));
    assert_eq!(editor.sheet(), sheet.id);
    // Both are one step.
    editor.undo();
    assert_eq!(*editor.project(), before);
    assert_eq!(editor.sheet(), FIRST_SHEET);
}

#[test]
fn a_block_is_never_too_small() {
    let (mut editor, ..) = editor();
    let sheet = schematic(&editor).sheets[1].clone();
    let id = editor.add_block("", sheet, g(0, 40), g(1, 40)).unwrap();
    let shown = block(&editor, id);
    let end = shown.end();
    assert!(end.x >= 4 * GRID && end.y >= 43 * GRID, "{shown:?}");
    assert_eq!(last_step(&editor), "Add block Filter");
    editor
        .set_block(
            id,
            " Third ",
            Size {
                width: 1,
                height: 1,
            },
        )
        .unwrap();
    assert_eq!(block(&editor, id).name, "Third");
    assert_eq!(last_step(&editor), "Change block Third");
    for (_, at) in pins(&editor, id) {
        let shown = block(&editor, id);
        assert!(at.x == shown.at.x || at.x == shown.end().x);
        assert!((shown.at.y..=shown.end().y).contains(&at.y));
    }
}

#[test]
fn each_block_leads_to_a_place_of_its_own() {
    let (mut editor, filter, [left, right]) = editor();
    let titles: Vec<&str> = (editor.places().iter())
        .map(|(_, title)| title.as_str())
        .collect();
    assert_eq!(titles, ["Main", "Left", "Right"]);
    let symbol = *schematic(&editor).symbols.keys().next().unwrap();
    // The second time, the part is another one.
    let inside = &block(&editor, right).references;
    assert_eq!(inside[&vec![symbol]], "R2");

    assert!(editor.enter(left));
    assert_eq!(
        (editor.sheet(), &editor.place().path[..]),
        (filter, &[left][..])
    );
    assert_eq!(texts(&editor, Layer::Reference), ["R1"]);
    assert!(!editor.enter(symbol));
    assert!(editor.leave());
    assert_eq!(editor.sheet(), FIRST_SHEET);
    assert_eq!(*editor.selection(), [left].into());
    assert!(!editor.leave());

    editor.enter(right);
    assert_eq!(texts(&editor, Layer::Reference), ["R2"]);
    assert_eq!(editor.page().symbols[&symbol].reference, "R2");
    let drawn = draw(editor.project(), editor.place());
    assert_eq!(*editor.drawing(), drawn);

    // A place is known by one ID, and what is on it too.
    let place = editor.place().id();
    let known = editor.whole_id(symbol);
    assert_eq!(known, id_in(&[right], symbol));
    editor.show_sheet(FIRST_SHEET);
    editor.show_sheet(place);
    assert_eq!(editor.place().path, [right]);
    // For a sheet, its first place is shown.
    editor.show_sheet(FIRST_SHEET);
    editor.show_sheet(filter);
    assert_eq!(editor.place().path, [left]);
    editor.show([known]);
    assert_eq!(editor.place().path, [right]);
    assert_eq!(*editor.selection(), [symbol].into());
    editor.show([left]);
    assert_eq!((editor.sheet(), editor.selection().len()), (FIRST_SHEET, 1));
}

#[test]
fn a_reference_belongs_to_the_place_that_is_shown() {
    let (editor, _, [left, right]) = editor();
    let symbol = *schematic(&editor).symbols.keys().next().unwrap();
    let mut project = editor.project().clone();
    let parts = [(left, "R1"), (right, "R2")].map(|(block, reference)| {
        let part = Part {
            symbol: Some(id_in(&[block], symbol)),
            reference: reference.into(),
            ..Part::default()
        };
        (Id::new_v4(), part)
    });
    project.board.parts = parts.into();
    let mut editor = Editor::new(project);
    editor.enter(right);
    editor.select([symbol]);
    let footprint = Some("0603".to_string());
    editor
        .set_properties(symbol, "R7", "10k", footprint)
        .unwrap();
    let kept = &schematic(&editor).symbols[&symbol];
    // The value and the footprint are those of both.
    assert_eq!(
        (kept.reference.as_str(), kept.value.as_str()),
        ("R1", "10k")
    );
    assert_eq!(kept.footprint.as_deref(), Some("0603"));
    assert_eq!(block(&editor, right).references[&vec![symbol]], "R7");
    let mut names: Vec<&str> = (editor.project().board.parts.values())
        .map(|part| part.reference.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["R1", "R7"]);

    editor.set_reference(symbol, "R8").unwrap();
    assert_eq!(last_step(&editor), "Rename R7 to R8");
    editor.leave();
    editor.enter(left);
    editor.set_reference(symbol, "R5").unwrap();
    assert_eq!(schematic(&editor).symbols[&symbol].reference, "R5");
    assert_eq!(block(&editor, right).references[&vec![symbol]], "R8");
}

#[test]
fn what_is_added_is_numbered_in_each_block() {
    let (mut editor, _, [left, right]) = editor();
    editor.enter(right);
    let steps = editor.history().undo_names().count();
    let added = editor.place_symbol(R, g(0, 9), 0, false).unwrap();
    assert_eq!(schematic(&editor).symbols[&added].reference, "R3");
    assert_eq!(block(&editor, right).references[&vec![added]], "R4");
    editor.select([added]);
    editor.duplicate().unwrap();
    let copy = *editor.selection().first().unwrap();
    assert_eq!(schematic(&editor).symbols[&copy].reference, "R5");
    assert_eq!(block(&editor, right).references[&vec![copy]], "R6");
    assert_eq!(editor.history().undo_names().count(), steps + 2);

    // A copy of a block has a name and references of its own.
    editor.show_sheet(FIRST_SHEET);
    editor.select([left]);
    editor.copy();
    editor.paste(g(10, 40)).unwrap();
    let third = *editor.selection().first().unwrap();
    assert_eq!(block(&editor, third).name, "Left2");
    let names: Vec<&String> = block(&editor, third).references.values().collect();
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(
        names
            .iter()
            .all(|name| !["R1", "R2"].contains(&name.as_str()))
    );
    assert_eq!(pins(&editor, third)[0].1, g(10, 42));
}

#[test]
fn a_sheet_is_never_inside_itself() {
    let (mut editor, filter, [left, _]) = editor();
    let before = editor.project().clone();
    let sheets = schematic(&editor).sheets.clone();
    let fails = |editor: &mut Editor, result: Result<(), EditError>| {
        let error = result.unwrap_err();
        assert!(matches!(error, EditError::Endless), "{error}");
        assert_eq!(*editor.project(), before);
    };
    let first = editor.add_block("", sheets[0].clone(), g(0, 0), g(9, 9));
    fails(&mut editor, first.map(drop));
    editor.select([left]);
    editor.copy();
    editor.show_sheet(filter);
    let own = editor.add_block("", sheets[1].clone(), g(0, 0), g(9, 9));
    fails(&mut editor, own.map(drop));
    let pasted = editor.paste(g(0, 0));
    fails(&mut editor, pasted);
    editor.show_sheet(FIRST_SHEET);
    editor.select([left]);
    let moved = editor.move_to_sheet(filter);
    fails(&mut editor, moved);
}

#[test]
fn a_sheet_in_a_block_stays() {
    let (mut editor, filter, [left, right]) = editor();
    let error = editor.delete_sheet(filter).unwrap_err();
    assert!(matches!(error, EditError::InBlock(_)), "{error}");
    assert!(error.to_string().contains("Left"), "{error}");
    editor.select([left, right]);
    editor.delete_selection().unwrap();
    // It is a sheet like the others then.
    assert_eq!(editor.places().len(), 2);
    editor.delete_sheet(filter).unwrap();
    assert_eq!(schematic(&editor).sheets.len(), 1);
}

#[test]
fn wires_go_along_with_a_block() {
    let (mut editor, _, [left, _]) = editor();
    editor.add_wire(g(22, 12), g(30, 12)).unwrap();
    editor.add_label("A", LabelKind::Signal, g(10, 12)).unwrap();
    editor.select([left]);
    editor.move_selection(g(0, 3)).unwrap();
    assert_eq!(last_step(&editor), "Move block Left");
    assert_eq!(pins(&editor, left)[1].1, g(22, 15));
    assert!(editor.is_connection(g(10, 15)));
    let ends: Vec<Point> = (schematic(&editor).wires.values())
        .flat_map(|wire| [wire.from, wire.to])
        .collect();
    assert!(ends.contains(&g(22, 15)) && ends.contains(&g(30, 12)));
    assert_eq!(
        schematic(&editor).labels.values().last().map(|_| ()),
        Some(())
    );
    let label = schematic(&editor)
        .labels
        .values()
        .find(|label| label.name == "A");
    assert_eq!(label.unwrap().at, g(10, 15));

    // The left side becomes the bottom.
    editor.rotate_selection().unwrap();
    let turned = block(&editor, left);
    assert_eq!(
        (turned.size.width, turned.size.height),
        (10 * GRID, 12 * GRID)
    );
    let [(_, one), (_, two)] = pins(&editor, left)[..] else {
        panic!("{turned:?}");
    };
    assert_eq!((one.y, two.y), (turned.end().y, turned.at.y));
    for _ in 0..3 {
        editor.rotate_selection().unwrap();
    }
    assert_eq!(pins(&editor, left)[1].1, g(22, 15));
    editor.flip_selection().unwrap();
    assert_eq!(pins(&editor, left)[1].1, g(10, 15));
}

#[test]
fn pins_follow_the_ports() {
    let (mut editor, filter, [left, right]) = editor();
    editor.show_sheet(filter);
    let out = schematic(&editor).labels.iter();
    let out = out
        .filter(|(_, label)| label.name == "OUT")
        .map(|(id, _)| *id);
    editor.select(out.collect::<Vec<_>>());
    editor.delete_selection().unwrap();
    for (row, name) in ["A", "B", "C", "D", "E", "F", "D[0..7]"].iter().enumerate() {
        let at = g(-3, 3 + row as i64);
        editor.add_label(name, LabelKind::Port, at).unwrap();
        // A port that is there twice has one pin.
        editor
            .add_label(name, LabelKind::Port, g(-9, at.y / GRID))
            .unwrap();
    }
    editor.show_sheet(FIRST_SHEET);
    editor.update_pins(left).unwrap();
    assert_eq!(last_step(&editor), "Update pins of Left");
    let found = pins(&editor, left);
    assert_eq!(found[0], ("IN", g(10, 12)));
    let names: Vec<&str> = found.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["IN", "A", "B", "C", "D", "E", "F", "D[0..7]"]);
    let mut places: Vec<i64> = found.iter().map(|(_, at)| at.y / GRID).collect();
    places.dedup();
    assert_eq!(places, [12, 14, 16, 18, 20, 22, 24, 26]);
    // It grows with them.
    assert!(block(&editor, left).end().y > g(0, 26).y);
    assert_eq!(pins(&editor, right).len(), 2);
    let steps = editor.history().undo_names().count();
    editor.update_pins(left).unwrap();
    assert_eq!(editor.history().undo_names().count(), steps);
}

#[test]
fn a_pin_is_moved_along_and_across() {
    let (mut editor, _, [left, _]) = editor();
    let mut goes = |step: PinStep, to: Point| {
        editor.move_pin(left, 0, step).unwrap();
        assert_eq!(pins(&editor, left)[0].1, to, "{step:?}");
    };
    goes(PinStep::On, g(10, 13));
    goes(PinStep::Back, g(10, 12));
    goes(PinStep::Back, g(10, 11));
    goes(PinStep::Back, g(10, 11));
    goes(PinStep::Across, g(22, 11));
    // The next place is taken by the other one.
    goes(PinStep::On, g(22, 13));
    goes(PinStep::Back, g(22, 11));
    assert_eq!(last_step(&editor), "Move pin IN of Left");
}

#[test]
fn a_net_is_shown_through_blocks() {
    let (mut editor, _, [left, right]) = editor();
    let symbol = *schematic(&editor).symbols.keys().next().unwrap();
    editor.add_wire(g(22, 12), g(40, 12)).unwrap();
    editor
        .add_label("MID", LabelKind::Signal, g(30, 12))
        .unwrap();
    let mid = nets(editor.project())
        .into_iter()
        .find(|net| net.name == "MID");
    assert_eq!(mid.unwrap().pins.len(), 2);

    assert!(editor.highlight_at(g(31, 12), NEAR));
    let lit = |editor: &Editor| -> Vec<(Option<Id>, Layer)> {
        let shown = editor.highlight().unwrap();
        let items = editor.drawing().items.iter().enumerate();
        let mut lit: Vec<_> = items
            .filter(|(number, _)| shown.contains(*number))
            .map(|(_, item)| (item.id, item.layer))
            .collect();
        lit.dedup();
        lit
    };
    let found = lit(&editor);
    assert!(found.contains(&(Some(left), Layer::Pin)), "{found:?}");
    assert!(found.contains(&(Some(right), Layer::Pin)), "{found:?}");
    assert!(!found.contains(&(Some(left), Layer::Block)), "{found:?}");
    editor.enter(left);
    let found = lit(&editor);
    assert!(found.contains(&(Some(symbol), Layer::Pin)), "{found:?}");
    // The pin on the other side is on a net of its own.
    assert_eq!(
        found
            .iter()
            .filter(|(_, layer)| *layer == Layer::Pin)
            .count(),
        1
    );

    // What is clicked inside is what it is here.
    assert!(editor.highlight_at(g(-3, 0), NEAR));
    assert_eq!(editor.highlight().unwrap().net().name, "Left/IN");
    assert!(editor.show_net("Right/OUT"));
    assert_eq!(editor.place().path, [right]);
    let pin = editor.pin_at(g(3, 0), NEAR).unwrap();
    assert_eq!(pin.symbol, id_in(&[right], symbol));
    assert!(editor.pin_end(&pin).is_some());
    // From outside, a pin of the block does it.
    editor.show_sheet(FIRST_SHEET);
    assert!(editor.highlight_at(g(22, 12), NEAR));
    assert_eq!(editor.highlight().unwrap().net().name, "MID");
}

#[test]
fn undoing_goes_to_a_place_that_is_there() {
    let (mut editor, _, [left, right]) = editor();
    editor.enter(right);
    let symbol = *schematic(&editor).symbols.keys().next().unwrap();
    editor.set_value(symbol, "10k").unwrap();
    editor.undo();
    assert_eq!(editor.place().path, [right]);
    // The block that led there was added last.
    editor.undo();
    assert!(editor.place().path.is_empty());
    assert_eq!(editor.sheet(), FIRST_SHEET);
    editor.redo();
    assert_eq!(editor.sheet(), FIRST_SHEET);
    editor.enter(left);
    assert_eq!(texts(&editor, Layer::Reference), ["R1"]);
}

#[test]
fn the_tool_for_a_block_says_what_cannot_be_drawn() {
    let (mut editor, _, [left, _]) = editor();
    let sheets = schematic(&editor).sheets.clone();
    let taken = editor.block_tool("left", sheets[1].clone()).unwrap_err();
    assert!(matches!(taken, EditError::BlockName(_)), "{taken}");
    let first = editor.block_tool("Main", sheets[0].clone()).unwrap_err();
    assert!(matches!(first, EditError::Endless), "{first}");
    let tool = editor.block_tool(" Third ", sheets[1].clone()).unwrap();
    let wanted = Tool::Block {
        name: "Third".into(),
        sheet: sheets[1].clone(),
        from: None,
    };
    assert_eq!(tool, wanted);
    editor.enter(left);
    let own = editor.block_tool("Again", sheets[1].clone()).unwrap_err();
    assert!(matches!(own, EditError::Endless), "{own}");
}
