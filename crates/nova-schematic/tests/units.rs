//! Parts whose units are placed apart.

use nova_core::{
    Alike, FindingKind, Id, LabelKind, Object, Place, Point, Project, Sheet, erc, nets,
};
use nova_parser::parser::sym_parser::parse_sym_str;
use nova_schematic::{EditError, Editor, Figure, GRID, Layer, Tool, draw};

const DUAL: &str = "amps/DUAL";
const R: &str = "amps/R";

/// A part with three units and one in one piece. Pins end two steps left of
/// the origin, and that of the output two steps right.
const LIBRARY: &str = r#"(symbols "amps"
  (format 1)
  (symbol "DUAL" :prefix "U" :footprint "SO8"
    (unit "A"
      (box :from -1.27mm -1.27mm :to 1.27mm 1.27mm)
      (pin 2 :input :at -2.54mm 0mm :len 1.27mm :toward right)
      (pin 1 :output :at 2.54mm 0mm :len 1.27mm :toward left))
    (unit "B"
      (box :from -1.27mm -1.27mm :to 1.27mm 1.27mm)
      (pin 6 :input :at -2.54mm 0mm :len 1.27mm :toward right)
      (pin 7 :output :at 2.54mm 0mm :len 1.27mm :toward left))
    (unit "PWR"
      (pin 8 :power-in :at 0mm -2.54mm :len 1.27mm :toward down)
      (pin 4 :power-in :at 0mm 2.54mm :len 1.27mm :toward up)))
  (symbol "R" :prefix "R"
    (pin 1 :passive :at -2.54mm 0mm :len 1.27mm :toward right)
    (pin 2 :passive :at 2.54mm 0mm :len 1.27mm :toward left)))
"#;

/// A point so many grid steps right of and below the origin.
fn g(x: i64, y: i64) -> Point {
    Point {
        x: x * GRID,
        y: y * GRID,
    }
}

fn editor() -> Editor {
    let mut project = Project::default();
    let library = parse_sym_str(LIBRARY).unwrap();
    project.libraries.symbols.push(library);
    Editor::new(project)
}

/// A design with all units of `U1`: `A` at 0, `B` at 20 and `PWR` at 40.
fn placed() -> (Editor, [Id; 3]) {
    let mut editor = editor();
    let symbol = editor.place_symbol(DUAL, g(0, 0), 0, false).unwrap();
    let second = editor.place_unit(symbol, "B", g(20, 0), 0, false).unwrap();
    let power = editor
        .place_unit(symbol, "PWR", g(40, 0), 0, false)
        .unwrap();
    (editor, [symbol, second, power])
}

fn last_step(editor: &Editor) -> String {
    editor.history().undo_names().next().unwrap().to_string()
}

/// The references that are written on the shown sheet.
fn references(editor: &Editor) -> Vec<&str> {
    let items = editor.drawing().items.iter();
    let texts = items.filter_map(|item| match (&item.figure, item.layer) {
        (Figure::Text { text, .. }, Layer::Reference) => Some(&**text),
        _ => None,
    });
    texts.collect()
}

/// The pins of each net of two or more, such as `R1.2 U1.6`.
fn connected(editor: &Editor) -> Vec<String> {
    let project = editor.project();
    let nets = nets(project).into_iter().filter(|net| net.pins.len() > 1);
    nets.map(|net| {
        let pins = net.pins.iter().map(|pin| {
            let reference = &project.schematic.symbols[&pin.symbol].reference;
            format!("{reference}.{}", pin.number)
        });
        pins.collect::<Vec<_>>().join(" ")
    })
    .collect()
}

/// Where each unit of each part is, such as `U1A at 0`.
fn units(editor: &Editor) -> Vec<String> {
    let schematic = &editor.project().schematic;
    let symbols = schematic.symbols.values();
    let symbols = symbols.map(|symbol| {
        let unit = symbol.unit.as_deref().unwrap_or("-");
        format!("{} {unit} at {}", symbol.reference, symbol.at.x / GRID)
    });
    let further = schematic.units.values().map(|unit| {
        let reference = &schematic.symbols[&unit.symbol].reference;
        format!("{reference} {} at {}", unit.unit, unit.at.x / GRID)
    });
    let mut units: Vec<String> = symbols.chain(further).collect();
    units.sort();
    units
}

#[test]
fn the_tool_places_one_unit_after_the_other_and_then_a_new_part() {
    let mut editor = editor();
    editor.set_tool(Tool::Place {
        lib: DUAL.into(),
        turn: 0,
        flip: false,
    });
    let mut shown = Vec::new();
    for at in 0..4 {
        let preview = editor.preview(g(at * 20, 0), 0);
        shown.extend(preview.into_iter().filter_map(|item| match item.figure {
            Figure::Text { text, .. } if item.layer == Layer::Reference => Some(text),
            _ => None,
        }));
        editor.click(g(at * 20, 0), 0, false).unwrap();
    }
    assert_eq!(shown, ["U?A", "U1B", "U1.PWR", "U?A"]);
    assert_eq!(references(&editor), ["U1A", "U1B", "U1.PWR", "U2A"]);
    let steps: Vec<&str> = editor.history().undo_names().collect();
    let expected = ["Place U2A", "Place U1.PWR", "Place U1B", "Place U1A"];
    assert_eq!(steps, expected);

    // What is taken back is placed again.
    editor.undo();
    editor.undo();
    assert!(
        matches!(editor.tool(), Tool::Place { .. }),
        "{:?}",
        editor.tool()
    );
}

#[test]
fn the_tool_follows_what_is_taken_back() {
    let mut editor = editor();
    let place = Tool::Place {
        lib: DUAL.into(),
        turn: 0,
        flip: false,
    };
    editor.set_tool(place.clone());
    editor.click(g(0, 0), 0, false).unwrap();
    editor.rotate().unwrap();
    editor.click(g(20, 0), 0, false).unwrap();
    let next = |editor: &Editor| match editor.tool() {
        Tool::Unit { unit, turn, .. } => Some((unit.clone(), *turn)),
        _ => None,
    };
    assert_eq!(next(&editor), Some(("PWR".into(), 90_000)));
    editor.undo();
    assert_eq!(next(&editor), Some(("B".into(), 90_000)));
    editor.undo();
    let turned = matches!(editor.tool(), Tool::Place { turn: 90_000, .. });
    assert!(turned, "{:?}", editor.tool());
}

#[test]
fn a_unit_that_is_missing_can_be_placed_later() {
    let mut editor = editor();
    let symbol = editor.place_symbol(DUAL, g(0, 0), 0, false).unwrap();
    let open = |editor: &Editor| -> Vec<String> {
        let units = editor.units_of(symbol).into_iter();
        let open = units.filter(|unit| unit.shown_by.is_none());
        open.map(|unit| unit.name).collect()
    };
    assert_eq!(open(&editor), ["B", "PWR"]);
    let tool = editor.unit_tool(symbol, "PWR").unwrap();
    editor.set_tool(tool);
    editor.click(g(20, 0), 0, false).unwrap();
    assert_eq!(open(&editor), ["B"]);
    assert!(editor.unit_tool(symbol, "PWR").is_none());
    editor.click(g(40, 0), 0, false).unwrap();
    // The part has all of its units, so there is nothing more to place.
    assert_eq!(*editor.tool(), Tool::Select);
    assert!(
        erc(editor.project())
            .iter()
            .all(|finding| finding.kind != FindingKind::UnitNotPlaced)
    );

    let twice = editor.place_unit(symbol, "B", g(60, 0), 0, false);
    assert!(matches!(twice, Err(EditError::UnitPlaced(unit)) if unit == "B"));
    let none = editor.place_unit(symbol, "C", g(60, 0), 0, false);
    assert!(matches!(none, Err(EditError::UnknownUnit(unit)) if unit == "C"));
    let resistor = editor.place_symbol(R, g(0, 20), 0, false).unwrap();
    assert!(editor.units_of(resistor).is_empty());
}

#[test]
fn wires_go_along_with_a_unit_that_is_moved() {
    let (mut editor, [_, second, _]) = placed();
    editor.place_symbol(R, g(10, 0), 0, false).unwrap();
    editor.add_wire(g(12, 0), g(18, 0)).unwrap();
    assert_eq!(connected(&editor), ["R1.2 U1.6"]);
    assert_eq!(editor.hit(g(20, 0), 0), Some(second));
    editor.select([second]);
    editor.move_selection(g(0, 5)).unwrap();
    assert_eq!(last_step(&editor), "Move U1B");
    assert_eq!(connected(&editor), ["R1.2 U1.6"]);

    let turn = |editor: &Editor| {
        let unit = &editor.project().schematic.units[&second];
        (unit.at, unit.turn, unit.flip)
    };
    editor.rotate().unwrap();
    assert_eq!(turn(&editor), (g(20, 5), 90_000, false));
    editor.flip().unwrap();
    assert_eq!(turn(&editor), (g(20, 5), 270_000, true));
    assert_eq!(last_step(&editor), "Flip U1B");
}

#[test]
fn what_is_said_about_a_unit_is_said_about_its_part() {
    let (mut editor, [symbol, second, power]) = placed();
    editor.set_value(second, "LM358").unwrap();
    assert_eq!(last_step(&editor), "Change value of U1");
    editor.set_reference(power, "U7").unwrap();
    assert_eq!(references(&editor), ["U7A", "U7B", "U7.PWR"]);
    let part = editor.part(second).unwrap();
    assert_eq!((&*part.value, part.at), ("LM358", g(20, 0)));
    assert_eq!(editor.symbol_of(second), Some(symbol));
    assert_eq!(editor.texts_of(second), editor.texts_of(symbol));

    // Of a part that is selected as a whole it is said once.
    editor.select([symbol, second, power]);
    editor.set_footprints("SO8-W").unwrap();
    assert_eq!(last_step(&editor), "Change footprint of U7");
    editor.set_fitted([second, symbol], false).unwrap();
    assert_eq!(last_step(&editor), "Leave out U7");
    let crosses = (editor.drawing().items.iter())
        .filter(|item| item.layer == Layer::LeftOut && item.id == Some(second));
    assert_eq!(crosses.count(), 2);

    editor.select([second]);
    editor.select_alike(Alike::Value);
    assert_eq!(editor.selection().len(), 3);
}

#[test]
fn a_part_stays_while_one_of_its_units_does() {
    let (mut editor, [symbol, second, power]) = placed();
    editor.select([symbol]);
    editor.delete_selection().unwrap();
    assert_eq!(last_step(&editor), "Delete U1A");
    // The symbol keeps its ID, by which the board knows the part.
    assert_eq!(units(&editor), ["U1 B at 20", "U1 PWR at 40"]);
    assert!(editor.project().schematic.symbols.contains_key(&symbol));
    assert!(!editor.project().schematic.units.contains_key(&second));

    editor.undo();
    assert_eq!(units(&editor), ["U1 A at 0", "U1 B at 20", "U1 PWR at 40"]);
    editor.select([symbol, second]);
    editor.delete_selection().unwrap();
    assert_eq!(units(&editor), ["U1 PWR at 40"]);
    editor.select_all();
    editor.delete_selection().unwrap();
    assert!(units(&editor).is_empty());
    editor.undo();
    editor.undo();
    editor.select([power]);
    editor.delete_selection().unwrap();
    assert_eq!(units(&editor), ["U1 A at 0", "U1 B at 20"]);
}

#[test]
fn units_of_a_deleted_sheet_leave_the_part_on_the_other() {
    let mut editor = editor();
    let main = editor.sheet();
    let supply = editor.add_sheet("Supply", |_| false).unwrap();
    let symbol = editor.place_symbol(DUAL, g(0, 0), 0, false).unwrap();
    editor.show_sheet(main);
    editor.place_unit(symbol, "B", g(20, 0), 0, false).unwrap();
    // The part is drawn here too, though its symbol is on the other sheet.
    assert_eq!(references(&editor), ["U1B"]);
    assert_eq!(editor.part(symbol), None);
    let (unit, _) = editor.parts().next().unwrap();
    editor.set_value(unit, "LM358").unwrap();
    assert_eq!(editor.part(unit).unwrap().value, "LM358");
    editor.delete_sheet(supply).unwrap();
    assert_eq!(units(&editor), ["U1 B at 20"]);
    assert_eq!(references(&editor), ["U1B"]);
}

#[test]
fn a_part_is_copied_with_its_units() {
    let (mut editor, [symbol, second, power]) = placed();
    editor.select([symbol, second, power]);
    editor.duplicate().unwrap();
    let all = [
        "U1 A at 0",
        "U1 B at 20",
        "U1 PWR at 40",
        "U2 A at 2",
        "U2 B at 22",
        "U2 PWR at 42",
    ];
    assert_eq!(units(&editor), all);
    assert_eq!(editor.selection().len(), 3);
    editor.undo();

    // Units alone are a part of their own.
    editor.select([second, power]);
    editor.copy();
    editor.paste(g(100, 0)).unwrap();
    assert_eq!(units(&editor)[3..], ["U2 B at 100", "U2 PWR at 120"]);
}

#[test]
fn units_that_are_cut_go_back_to_their_part() {
    let (mut editor, [symbol, second, _]) = placed();
    editor.select([second]);
    editor.cut().unwrap();
    editor.paste(g(60, 0)).unwrap();
    assert_eq!(units(&editor), ["U1 A at 0", "U1 B at 60", "U1 PWR at 40"]);
    // A second time there is no place for it.
    editor.paste(g(80, 0)).unwrap();
    assert_eq!(units(&editor)[3..], ["U2 B at 80"]);
    editor.undo();

    // The unit that the symbol shows, which goes on in another one.
    editor.select([symbol]);
    editor.cut().unwrap();
    assert_eq!(units(&editor), ["U1 B at 60", "U1 PWR at 40"]);
    editor.paste(g(80, 0)).unwrap();
    assert_eq!(units(&editor), ["U1 A at 80", "U1 B at 60", "U1 PWR at 40"]);
}

#[test]
fn units_change_places() {
    let (mut editor, [symbol, second, _]) = placed();
    editor.place_symbol(R, g(10, 0), 0, false).unwrap();
    editor.add_wire(g(12, 0), g(18, 0)).unwrap();
    editor.set_unit(second, "A").unwrap();
    assert_eq!(last_step(&editor), "Swap units B and A of U1");
    assert_eq!(connected(&editor), ["R1.2 U1.2"]);
    assert_eq!(
        units(&editor)[1..],
        ["U1 A at 20", "U1 B at 0", "U1 PWR at 40"]
    );
    let revision = editor.revision();
    editor.set_unit(second, "A").unwrap();
    assert_eq!(editor.revision(), revision);
    assert!(editor.set_unit(symbol, "C").is_err());

    let mut editor = self::editor();
    let symbol = editor.place_symbol(DUAL, g(0, 0), 0, false).unwrap();
    editor.set_unit(symbol, "B").unwrap();
    assert_eq!(last_step(&editor), "Change unit of U1 to B");
    assert_eq!(references(&editor), ["U1B"]);
}

#[test]
fn a_net_is_shown_through_units() {
    let (mut editor, [symbol, second, _]) = placed();
    editor.add_wire(g(2, 0), g(18, 0)).unwrap();
    editor
        .add_label("LINK", LabelKind::Signal, g(5, 0))
        .unwrap();
    assert_eq!(connected(&editor), ["U1.1 U1.6"]);
    let pin = editor.pin_at(g(18, 0), 0).unwrap();
    assert_eq!((pin.symbol, &*pin.number), (symbol, "6"));
    assert_eq!(editor.pin_end(&pin), Some(g(18, 0)));
    editor.show_pin(&pin);
    assert_eq!(editor.selection().iter().collect::<Vec<_>>(), [&second]);

    assert!(editor.highlight_at(g(18, 0), 0));
    let net = editor.highlight().unwrap();
    let items = editor.drawing().items.iter().enumerate();
    let shown = items.filter(|(number, item)| net.contains(*number) && item.layer == Layer::Pin);
    let shown: Vec<_> = shown.map(|(_, item)| (item.id, item.pin)).collect();
    assert_eq!(shown, [(Some(symbol), Some(1)), (Some(second), Some(0))]);
}

#[test]
fn a_net_leads_to_the_sheet_of_the_unit() {
    let mut editor = editor();
    let main = editor.sheet();
    let symbol = editor.place_symbol(DUAL, g(0, 0), 0, false).unwrap();
    let further = editor.add_sheet("Further", |_| false).unwrap();
    let unit = editor.place_unit(symbol, "B", g(0, 0), 0, false).unwrap();
    editor.show_sheet(main);
    // A pin alone has a net too.
    assert!(editor.show_net("N_U1_6"));
    assert_eq!(editor.sheet(), further);
    editor.show_sheet(main);
    let pin = nova_core::NetPin {
        symbol,
        number: "7".into(),
    };
    editor.show_pin(&pin);
    assert_eq!(editor.sheet(), further);
    assert_eq!(editor.selection().iter().collect::<Vec<_>>(), [&unit]);
}

#[test]
fn a_unit_on_a_repeated_sheet_has_the_reference_of_its_place() {
    let mut editor = editor();
    let sheet = Sheet::new("Channel", "channel.nva_sch");
    let id = sheet.id;
    editor
        .add_block("Left", sheet.clone(), g(0, 0), g(10, 10))
        .unwrap();
    editor
        .add_block("Right", sheet, g(20, 0), g(30, 10))
        .unwrap();
    editor.show_sheet(id);
    let symbol = editor.place_symbol(DUAL, g(0, 0), 0, false).unwrap();
    editor.place_unit(symbol, "B", g(20, 0), 0, false).unwrap();
    let places: Vec<Place> = (editor.places().iter())
        .map(|(place, _)| place.clone())
        .filter(|place| place.sheet == id)
        .collect();
    let shown: Vec<Vec<String>> = (places.iter())
        .map(|place| {
            editor.show_sheet(place.id());
            let shown = references(&editor);
            shown.into_iter().map(str::to_string).collect()
        })
        .collect();
    assert_eq!(shown, [["U1A", "U1B"], ["U2A", "U2B"]]);
    // The drawing for files is the same.
    let drawing = draw(editor.project(), &places[1]);
    assert_eq!(drawing, *editor.drawing());
    // Both units belong to the same part of the whole design.
    let whole: Vec<Id> = (editor.parts())
        .map(|(id, _)| editor.whole_symbol(id))
        .collect();
    assert_eq!(whole[0], whole[1]);
}

#[test]
fn a_unit_that_nothing_is_known_about_is_still_there() {
    let (mut editor, [symbol, second, _]) = placed();
    let mut project = editor.project().clone();
    let schematic = &mut project.schematic;
    schematic.units.get_mut(&second).unwrap().unit = "Z".into();
    let mut lost = schematic.units[&second].clone();
    lost.symbol = Id::from_u128(9);
    lost.at = g(0, 40);
    schematic.units.insert(Id::from_u128(5), lost);
    editor = Editor::new(project);
    // Each is a box that can be clicked and deleted.
    assert_eq!(editor.hit(g(20, 0), 0), Some(second));
    assert_eq!(editor.hit(g(0, 40), 0), Some(Id::from_u128(5)));
    editor.select([second, Id::from_u128(5)]);
    editor.delete_selection().unwrap();
    assert_eq!(units(&editor), ["U1 A at 0", "U1 PWR at 40"]);
    assert_eq!(editor.symbol_of(symbol), Some(symbol));
}

#[test]
fn another_symbol_without_units_is_shown_whole() {
    let mut editor = editor();
    let symbol = editor.place_symbol(DUAL, g(0, 0), 0, false).unwrap();
    editor.set_symbol([symbol], R).unwrap();
    let Some(Object::Symbol(placed)) = editor.object(symbol) else {
        panic!("the symbol is there");
    };
    assert_eq!(placed.unit, None);
    assert_eq!(references(&editor), ["U1"]);
}
