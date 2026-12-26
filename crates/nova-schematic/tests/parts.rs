//! What is written about parts, and changing it for many at once.

use nova_core::{
    BomColumn, BomLayout, Fields, Id, MAKER, PART_NUMBER, PlacedSymbol, Point, Project, Schematic,
    Variant,
};
use nova_parser::parser::sym_parser::parse_sym_str;
use nova_schematic::{EditError, Editor, PartTexts};

const LIBRARY: &str = r#"(symbols "std"
  (format 1)
  (symbol "R" :prefix "R" :footprint "R_0603"
    (order :maker "Acme" :code "A1")
    (field "Tolerance" "5%")
    (box :from -1mm -1mm :to 1mm 1mm)))"#;

fn fields<const N: usize>(fields: [(&str, &str); N]) -> Fields {
    let fields = fields.into_iter();
    fields
        .map(|(name, text)| (name.to_string(), text.to_string()))
        .collect()
}

/// `R1` to `R3` of 1k, and the variant `Pro`.
fn editor() -> (Editor, [Id; 3]) {
    let mut project = Project::default();
    project.libraries.symbols = vec![parse_sym_str(LIBRARY).unwrap()];
    project.schematic.variants = vec![Variant {
        name: "Pro".into(),
        about: String::new(),
    }];
    let mut editor = Editor::new(project);
    let ids = [0, 20_320_000, 40_640_000].map(|x| {
        let at = Point { x, y: 0 };
        editor.place_symbol("std/R", at, 0, false).unwrap()
    });
    editor.set_values(ids, "1k").unwrap();
    (editor, ids)
}

fn schematic(editor: &Editor) -> &Schematic {
    &editor.project().schematic
}

fn symbol(editor: &Editor, id: Id) -> &PlacedSymbol {
    &schematic(editor).symbols[&id]
}

fn last_step(editor: &Editor) -> &str {
    editor.history().undo_names().next().unwrap()
}

/// Changes what is written about some parts.
fn change(editor: &mut Editor, ids: &[Id], change: impl Fn(&mut PartTexts)) {
    let texts = editor.part_texts();
    let wanted = ids.iter().map(|id| {
        let mut texts = texts[id].clone();
        change(&mut texts);
        (*id, texts)
    });
    let wanted: Vec<_> = wanted.collect();
    editor.set_part_texts(wanted).unwrap();
}

#[test]
fn everything_about_many_parts_is_changed_in_one_step() {
    let (mut editor, [first, second, third]) = editor();
    let before = schematic(&editor).clone();
    let texts = editor.part_texts();
    let usual = PartTexts {
        value: "1k".into(),
        footprint: "R_0603".into(),
        fields: fields([(MAKER, "Acme"), (PART_NUMBER, "A1"), ("Tolerance", "5%")]),
    };
    assert_eq!(texts[&first], usual);

    change(&mut editor, &[first, second], |texts| {
        texts.value = "2k".into();
        texts.footprint = " R_0402 ".into();
        texts.fields.insert(PART_NUMBER.into(), " A2 ".into());
        texts.fields.insert("Stock".into(), "7".into());
        texts.fields.remove("Tolerance");
    });
    assert_eq!(last_step(&editor), "Change properties of 2 parts");
    let own = symbol(&editor, second);
    assert_eq!(own.value, "2k");
    assert_eq!(own.footprint.as_deref(), Some("R_0402"));
    // What the library says is not repeated, and what it should not say is
    // taken back.
    let wanted = fields([(PART_NUMBER, "A2"), ("Stock", "7"), ("Tolerance", "")]);
    assert_eq!(own.fields, wanted);
    assert_eq!(symbol(&editor, third), &before.symbols[&third]);
    let shown = editor.part_texts();
    assert!(!shown[&first].fields.contains_key("Tolerance"));
    assert_eq!(shown[&first].fields[MAKER], "Acme");

    // As the library says again.
    change(&mut editor, &[first, second], |texts| {
        *texts = usual.clone();
    });
    let own = symbol(&editor, first);
    assert_eq!((&own.footprint, &own.fields), (&None, &Fields::new()));
    editor.undo();
    editor.undo();
    assert_eq!(schematic(&editor), &before);
}

#[test]
fn nothing_is_done_if_nothing_is_different() {
    let (mut editor, ids) = editor();
    let before = last_step(&editor).to_string();
    change(&mut editor, &ids, |_| {});
    let nobody = (Id::nil(), PartTexts::default());
    editor.set_part_texts([nobody]).unwrap();
    assert_eq!(last_step(&editor), before);
}

#[test]
fn a_variant_has_fields_of_its_own() {
    let (mut editor, [first, second, _]) = editor();
    let numbered = |number: &'static str| {
        move |texts: &mut PartTexts| {
            texts.fields.insert(PART_NUMBER.into(), number.into());
        }
    };
    change(&mut editor, &[first, second], numbered("B1"));
    editor.set_variant(Some("Pro"));
    change(&mut editor, &[first], numbered("B2"));
    assert_eq!(last_step(&editor), "Change properties of R1 in Pro");
    let own = symbol(&editor, first);
    assert_eq!(own.fields, fields([(PART_NUMBER, "B1")]));
    let in_pro = &own.build.variants["Pro"];
    assert_eq!(in_pro.fields, fields([(PART_NUMBER, "B2")]));
    // As in the design itself, there is nothing to say in the variant.
    change(&mut editor, &[first], numbered("B1"));
    assert!(symbol(&editor, first).build.variants.is_empty());

    // Another value is another part, which is not ordered as the first.
    editor.set_value(second, "2k").unwrap();
    assert_eq!(editor.part_texts()[&second].fields[PART_NUMBER], "A1");
    editor.set_variant(None);
    assert_eq!(editor.part_texts()[&second].fields[PART_NUMBER], "B1");
}

#[test]
fn a_property_needs_a_name_that_is_free() {
    let (mut editor, [first, ..]) = editor();
    for name in ["", " ", "Value", "Quantity"] {
        let error = editor.set_fields(first, fields([(name, "x")])).unwrap_err();
        assert!(matches!(error, EditError::FieldName(_)), "{name}: {error}");
    }
    let error = editor.set_fields(Id::nil(), Fields::new()).unwrap_err();
    assert!(matches!(error, EditError::Missing), "{error}");
    editor.set_fields(first, fields([("Note", "x")])).unwrap();
    assert_eq!(editor.part_texts()[&first].fields, fields([("Note", "x")]));
}

#[test]
fn a_part_has_a_reference_for_each_time_it_is_used() {
    let (editor, [first, ..]) = editor();
    assert_eq!(editor.part_references()[&first], ["R1"]);
}

#[test]
fn the_columns_of_the_bill_are_there_once() {
    let (mut editor, _) = editor();
    let layout = |names: &[&str]| BomLayout {
        columns: names.iter().map(|name| BomColumn::new(*name)).collect(),
        group_by: vec!["Value".into()],
    };
    let error = editor.set_bom(layout(&["Value", "Value"])).unwrap_err();
    assert!(matches!(error, EditError::ColumnName(_)), "{error}");
    let error = editor.set_bom(layout(&["Value", " "])).unwrap_err();
    assert!(matches!(error, EditError::EmptyName), "{error}");
    editor.set_bom(layout(&["Value", "Stock"])).unwrap();
    assert_eq!(schematic(&editor).bom, layout(&["Value", "Stock"]));
    assert_eq!(last_step(&editor), "Change the bill of materials");
    editor.undo();
    assert_eq!(schematic(&editor).bom, BomLayout::default());
}
