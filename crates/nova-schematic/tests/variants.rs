//! Showing and changing the variants of a design.

use nova_core::{FIRST_SHEET, Id, PlacedSymbol, Point, Project, Schematic, Variant, id_in};
use nova_parser::parser::sym_parser::parse_sym_str;
use nova_schematic::{DEFAULT_SYMBOLS, EditError, Editor, Figure, GRID, Item, Layer, draw};

const R: &str = "std/Passive/R";
const C: &str = "std/Passive/C";

fn g(x: i64, y: i64) -> Point {
    Point {
        x: x * GRID,
        y: y * GRID,
    }
}

fn variant(name: &str) -> Variant {
    Variant {
        name: name.into(),
        about: String::new(),
    }
}

/// A design with the variants `Lite` and `Pro` and the resistors `R1` and
/// `R2` of 1k.
fn editor() -> (Editor, [Id; 2]) {
    let mut project = Project::default();
    project.libraries.symbols = vec![parse_sym_str(DEFAULT_SYMBOLS).unwrap()];
    project.schematic.variants = vec![variant("Lite"), variant("Pro")];
    let mut editor = Editor::new(project);
    let ids = [0, 20].map(|x| editor.place_symbol(R, g(x, 0), 0, false).unwrap());
    editor.set_values(ids, "1k").unwrap();
    (editor, ids)
}

fn schematic(editor: &Editor) -> &Schematic {
    &editor.project().schematic
}

fn symbol(editor: &Editor, id: Id) -> &PlacedSymbol {
    &schematic(editor).symbols[&id]
}

/// The values that are written on the sheet.
fn values(editor: &Editor) -> Vec<&str> {
    let items = editor.drawing().items.iter();
    let texts = items.filter_map(|item| match &item.figure {
        Figure::Text { text, .. } if item.layer == Layer::Value => Some(text.as_str()),
        _ => None,
    });
    texts.collect()
}

/// What is crossed out.
fn crossed(items: &[Item]) -> Vec<Id> {
    let crosses = items.iter().filter(|item| item.layer == Layer::LeftOut);
    let mut ids: Vec<Id> = crosses.filter_map(|item| item.id).collect();
    ids.dedup();
    ids
}

fn last_step(editor: &Editor) -> &str {
    editor.history().undo_names().next().unwrap()
}

#[test]
fn a_value_is_changed_in_the_shown_variant() {
    let (mut editor, [first, second]) = editor();
    editor.set_variant(Some("Pro"));
    assert_eq!(editor.variant(), Some("Pro"));
    editor.set_value(first, "10k").unwrap();
    assert_eq!(last_step(&editor), "Change value of R1 in Pro");
    assert_eq!(symbol(&editor, first).value, "1k");
    assert_eq!(values(&editor), ["10k", "1k"]);
    assert_eq!(editor.page().symbols[&first].value, "10k");

    // The rest of its properties are the same for all variants.
    let footprint = Some("R_0402".to_string());
    editor
        .set_properties(first, "R7", "10k", footprint.clone())
        .unwrap();
    assert_eq!(symbol(&editor, first).value, "1k");
    editor.set_variant(None);
    assert_eq!(values(&editor), ["1k", "1k"]);
    assert_eq!(symbol(&editor, first).reference, "R7");
    assert_eq!(symbol(&editor, first).footprint, footprint);

    // In the design itself, it is changed for the variants that do not say
    // anything else.
    editor.set_values([first, second], "2k").unwrap();
    editor.set_variant(Some("Pro"));
    assert_eq!(values(&editor), ["2k", "10k"]);
    editor.set_values([first, second], "2k").unwrap();
    assert!(symbol(&editor, first).build.variants.is_empty());
}

#[test]
fn parts_are_left_out() {
    let (mut editor, [first, second]) = editor();
    editor.set_fitted([first], false).unwrap();
    assert_eq!(last_step(&editor), "Leave out R1");
    assert_eq!(crossed(&editor.drawing().items), [first]);
    editor.set_variant(Some("Lite"));
    editor.set_fitted([first, second], true).unwrap();
    // The second one is fitted anyway.
    assert_eq!(last_step(&editor), "Fit R1 in Lite");
    assert!(crossed(&editor.drawing().items).is_empty());
    assert!(symbol(&editor, first).build.is_left_out);
    // What is as in the design itself is not said again.
    assert!(symbol(&editor, second).build.variants.is_empty());
    editor.set_fitted([first], false).unwrap();
    assert!(symbol(&editor, first).build.variants.is_empty());
    editor.set_variant(None);
    editor.set_fitted([first], true).unwrap();
    assert_eq!(symbol(&editor, first).build, Default::default());
    editor.set_fitted([first, second], false).unwrap();
    assert_eq!(last_step(&editor), "Leave out 2 parts");
    editor.set_fitted([first, second], true).unwrap();
    // Nothing is changed for what is so already.
    let steps = editor.history().undo_names().count();
    editor.set_fitted([first], true).unwrap();
    assert_eq!(editor.history().undo_names().count(), steps);
}

#[test]
fn a_cross_is_as_large_as_the_body() {
    let (mut editor, [first, _]) = editor();
    let bounds = editor.drawing().bounds_of(first);
    editor.set_fitted([first], false).unwrap();
    assert_eq!(editor.drawing().bounds_of(first), bounds);
    let drawing = draw(editor.project(), editor.place());
    assert_eq!(drawing.items, editor.drawing().items);
}

#[test]
fn a_block_is_left_out_with_all_that_is_in_it() {
    let (mut editor, _) = editor();
    let filter = editor.add_sheet("Filter", |_| false).unwrap();
    let inside = editor.place_symbol(R, g(0, 0), 0, false).unwrap();
    editor.show_sheet(FIRST_SHEET);
    let sheet = schematic(&editor).sheets[1].clone();
    let ends = (g(10, 20), g(20, 30));
    let block = editor.add_block("Left", sheet, ends.0, ends.1).unwrap();
    editor.set_variant(Some("Lite"));
    editor.set_fitted([block], false).unwrap();
    assert_eq!(last_step(&editor), "Leave out block Left in Lite");
    assert_eq!(crossed(&editor.drawing().items), [block]);
    editor.show_sheet(filter);
    assert_eq!(editor.whole_id(inside), id_in(&[block], inside));
    assert_eq!(crossed(&editor.drawing().items), [inside]);
    editor.set_variant(None);
    assert!(crossed(&editor.drawing().items).is_empty());
}

#[test]
fn a_symbol_becomes_another_one() {
    let (mut editor, [first, second]) = editor();
    editor.set_variant(Some("Pro"));
    editor.set_symbol([first], C).unwrap();
    assert_eq!(last_step(&editor), "Change symbol of R1 in Pro");
    assert_eq!(symbol(&editor, first).lib.as_deref(), Some(R));
    assert_eq!(editor.page().symbols[&first].lib.as_deref(), Some(C));
    editor.set_symbol([first], R).unwrap();
    assert!(symbol(&editor, first).build.variants.is_empty());
    editor.set_variant(None);
    editor.set_symbol([first, second], C).unwrap();
    assert_eq!(symbol(&editor, second).lib.as_deref(), Some(C));
    let unknown = editor.set_symbol([first], "std/none");
    assert!(matches!(unknown, Err(EditError::UnknownSymbol(_))));
}

#[test]
fn alike_is_what_has_the_same_value_in_the_variant() {
    let (mut editor, [first, second]) = editor();
    editor.set_variant(Some("Pro"));
    editor.set_value(first, "10k").unwrap();
    editor.select([first]);
    editor.select_alike(nova_core::Alike::Value);
    assert_eq!(*editor.selection(), [first].into());
    editor.set_variant(None);
    editor.select_alike(nova_core::Alike::Value);
    assert_eq!(*editor.selection(), [first, second].into());
}

#[test]
fn the_shown_variant_is_one_that_is_there() {
    let (mut editor, [first, _]) = editor();
    editor.set_variant(Some("Other"));
    assert_eq!(editor.variant(), None);
    editor.set_variant(Some("Pro"));
    editor.set_value(first, "10k").unwrap();

    // It is followed when it is renamed.
    let wanted = [
        (variant("Full"), Some("Pro".to_string())),
        (variant("Lite"), Some("Lite".to_string())),
    ];
    editor.set_variants(&wanted).unwrap();
    assert_eq!(last_step(&editor), "Change the variants");
    assert_eq!(editor.variant(), Some("Full"));
    assert_eq!(values(&editor), ["10k", "1k"]);
    let steps = editor.history().undo_names().count();
    let same = wanted.map(|(variant, _)| (variant.clone(), Some(variant.name)));
    editor.set_variants(&same).unwrap();
    assert_eq!(editor.history().undo_names().count(), steps);

    editor.set_variants(&same[1..]).unwrap();
    assert_eq!(editor.variant(), None);
    assert!(symbol(&editor, first).build.variants.is_empty());
    editor.undo();
    assert_eq!(symbol(&editor, first).build.variants.len(), 1);
}

#[test]
fn names_of_variants_are_not_empty_and_not_alike() {
    let (mut editor, _) = editor();
    for names in [[" ", "Pro"], ["Pro", "Pro"]] {
        let wanted = names.map(|name| (variant(name), None));
        let error = editor.set_variants(&wanted).unwrap_err();
        assert!(matches!(
            error,
            EditError::EmptyName | EditError::VariantName(_)
        ));
    }
    assert_eq!(schematic(&editor).variants.len(), 2);
}
