//! Putting other designs into one, and taking parts of it out.

use std::collections::BTreeSet;

use nova_core::{
    Command, FIRST_SHEET, Id, LabelKind, Object, Part, Point, Project, Schematic, Variant,
    Variation, id_in, nets, whole,
};
use nova_parser::parser::sym_parser::parse_sym_str;
use nova_schematic::{DEFAULT_SYMBOLS, EditError, Editor, GRID, Joined, Joining};

const R: &str = "std/Passive/R";

/// A point so many grid steps right of and below the origin.
fn g(x: i64, y: i64) -> Point {
    Point {
        x: x * GRID,
        y: y * GRID,
    }
}

fn empty() -> Editor {
    let mut project = Project::default();
    project.libraries.symbols = vec![parse_sym_str(DEFAULT_SYMBOLS).unwrap()];
    Editor::new(project)
}

/// A design with `R1` between the port `IN` and ground, and `R2` that lies
/// alone and is another one in the variant `Lite`.
fn supply() -> Editor {
    let mut editor = empty();
    let first = editor.place_symbol(R, g(10, 10), 90_000, false).unwrap();
    editor.add_label("IN", LabelKind::Port, g(7, 10)).unwrap();
    editor
        .add_label("GND", LabelKind::Ground, g(13, 10))
        .unwrap();
    let second = editor.place_symbol(R, g(10, 20), 90_000, false).unwrap();
    let mut project = editor.project().clone();
    let variants = &mut project.schematic.variants;
    variants.extend(["Lite", "Full"].map(|name| Variant {
        name: name.into(),
        about: String::new(),
    }));
    let symbols = &mut project.schematic.symbols;
    assert_eq!(symbols[&first].reference, "R1");
    let value = Some("1k".to_string());
    let variation = Variation {
        value,
        ..Variation::default()
    };
    let second = symbols.get_mut(&second).unwrap();
    second.build.set("Lite", variation);
    Editor::new(project)
}

fn how(name: &str, as_block: bool) -> Joining {
    Joining {
        name: name.into(),
        at: g(40, 40),
        as_block,
    }
}

/// Puts a design into another one.
fn join(editor: &mut Editor, other: &Editor, how: &Joining) -> Joined {
    let other = &other.project().schematic;
    let joined = editor.joined(other, how, |_| false).unwrap();
    editor.execute("Add", joined.commands.clone()).unwrap();
    joined
}

fn schematic(editor: &Editor) -> &Schematic {
    &editor.project().schematic
}

/// The references in the whole design.
fn references(editor: &Editor) -> BTreeSet<String> {
    let whole = whole(schematic(editor));
    let symbols = whole.schematic.symbols.values();
    symbols.map(|symbol| symbol.reference.clone()).collect()
}

fn of(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn a_design_becomes_a_block_with_a_sheet_of_its_own() {
    let (mut editor, supply) = (empty(), supply());
    editor.place_symbol(R, g(0, 0), 0, false).unwrap();
    editor.add_label("GND", LabelKind::Ground, g(0, 3)).unwrap();
    let joined = join(&mut editor, &supply, &how("Supply", true));

    let all = schematic(&editor);
    let sheets: Vec<_> = all.sheets.iter().map(|sheet| sheet.title()).collect();
    assert_eq!(sheets, ["Main", "Supply"]);
    assert_eq!(all.sheets[1].file, "sheets/Supply.nva_sch");
    let [block] = joined.added[..] else {
        panic!("one block is on the shown sheet");
    };
    let shown = &all.blocks[&block];
    assert_eq!((shown.name.as_str(), shown.at), ("Supply", g(40, 40)));
    let pins: Vec<_> = shown.pins.iter().map(|pin| pin.name.as_str()).collect();
    assert_eq!(pins, ["IN"]);
    // `R2` was free, and `R1` was not.
    assert_eq!(references(&editor), of(&["R1", "R2", "R3"]));

    // Each symbol is known by where it is now.
    let (before, after) = (schematic(&supply), whole(all));
    assert_eq!(joined.symbols.len(), 2);
    for (old, new) in &joined.symbols {
        let (old, new) = (&before.symbols[old], &after.schematic.symbols[new]);
        assert_eq!(old.at, new.at);
        let is_free = old.reference == "R2";
        assert_eq!(new.reference, if is_free { "R2" } else { "R3" });
    }
    // Ground is one net, and what is alone stays so.
    let nets = nets(editor.project());
    let ground = nets.iter().find(|net| net.name == "GND").unwrap();
    assert_eq!(ground.pins.len(), 2);

    // Only the variant that something is different in comes along.
    let variants = all.variants.iter().map(|variant| variant.name.as_str());
    assert_eq!(variants.collect::<Vec<_>>(), ["Lite"]);
    assert!(editor.undo());
    assert_eq!(references(&editor), of(&["R1"]));
    assert_eq!(schematic(&editor).sheets.len(), 1);
}

#[test]
fn a_design_goes_on_the_shown_sheet_as_a_group() {
    let (mut editor, supply) = (empty(), supply());
    let joined = join(&mut editor, &supply, &how("Supply", false));
    let all = schematic(&editor);
    assert_eq!((all.sheets.len(), all.blocks.len()), (1, 0));
    assert_eq!(joined.added.len(), 4);
    let group = all.groups.values().next().unwrap();
    assert_eq!(group.name, "Supply");
    assert_eq!(group.members, joined.added.iter().copied().collect());
    // The top left of what is there is where it was put.
    assert!(all.labels.values().any(|label| label.at == g(40, 40)));
    assert!(all.symbols.values().any(|symbol| symbol.at == g(43, 50)));
    for (old, new) in &joined.symbols {
        let (old, new) = (&schematic(&supply).symbols[old], &all.symbols[new]);
        assert_eq!(old.reference, new.reference);
    }

    // The second time everything has another name.
    join(&mut editor, &supply, &how("Supply", false));
    assert_eq!(references(&editor), of(&["R1", "R2", "R3", "R4"]));
    let groups = schematic(&editor).groups.values();
    let groups: BTreeSet<String> = groups.map(|group| group.name.clone()).collect();
    assert_eq!(groups, of(&["Supply", "Supply 2"]));
}

/// The supply twice in a design of blocks, and a sheet beside the first one.
fn nested() -> (Editor, [Id; 2]) {
    let (mut editor, supply) = (empty(), supply());
    let [left] = join(&mut editor, &supply, &how("Left", true)).added[..] else {
        panic!("one block is on the shown sheet");
    };
    let sheet = schematic(&editor).sheets[1].clone();
    let right = editor
        .add_block("Right", sheet, g(80, 40), g(90, 50))
        .unwrap();
    editor.add_sheet("Notes", |_| false).unwrap();
    editor.place_symbol(R, g(0, 0), 0, false).unwrap();
    editor.show_sheet(FIRST_SHEET);
    (editor, [left, right])
}

#[test]
fn sheets_inside_of_another_design_come_along() {
    let (nested, _) = nested();
    assert_eq!(references(&nested), of(&["R1", "R2", "R3", "R4", "R5"]));
    let mut editor = empty();
    editor.place_symbol(R, g(0, 0), 0, false).unwrap();
    editor.add_sheet("Left", |_| false).unwrap();
    editor.show_sheet(FIRST_SHEET);
    let joined = join(&mut editor, &nested, &how("Whole", true));
    let titles: Vec<_> = editor.places().iter().map(|(_, title)| &**title).collect();
    assert_eq!(
        titles,
        [
            "Main",
            "Whole",
            "Whole/Left",
            "Whole/Right",
            "Left",
            "Notes"
        ]
    );
    let expected = ["R1", "R2", "R3", "R4", "R5", "R6"];
    assert_eq!(references(&editor), of(&expected));

    let (before, after) = (whole(schematic(&nested)), whole(schematic(&editor)));
    assert_eq!(joined.symbols.len(), 5);
    let mut same = 0;
    for (old, new) in &joined.symbols {
        let old = &before.schematic.symbols[old].reference;
        let new = &after.schematic.symbols[new].reference;
        same += usize::from(old == new);
    }
    // All but `R1`, which is in use.
    assert_eq!(same, 4);

    // On a sheet that is itself shown by a block, twice at that.
    let mut twice = nested;
    let left = twice.places()[1].0.id();
    twice.show_sheet(left);
    let supply = supply();
    let joined = join(&mut twice, &supply, &how("Inner", true));
    let all = whole(schematic(&twice));
    let symbols = &all.schematic.symbols;
    assert!(joined.symbols.values().all(|new| symbols.contains_key(new)));
    // Those of the other time have numbers of their own as well.
    assert_eq!((symbols.len(), references(&twice).len()), (9, 9));
}

#[test]
fn a_reference_that_only_the_board_has_is_in_use() {
    let mut project = empty().project().clone();
    let reference = "R1".to_string();
    let part = Part {
        reference,
        ..Part::default()
    };
    project.board.parts.insert(Id::from_u128(1), part);
    let mut editor = Editor::new(project);
    join(&mut editor, &supply(), &how("", false));
    assert_eq!(references(&editor), of(&["R2", "R3"]));
}

#[test]
fn what_cannot_be_joined_is_said() {
    let (editor, supply) = (empty(), supply());
    let other = &supply.project().schematic;
    let unnamed = editor.joined(other, &how(" ", true), |_| false);
    assert!(matches!(unnamed, Err(EditError::EmptyName)));
    let nothing = editor.joined(&Schematic::default(), &how("", true), |_| false);
    assert_eq!(nothing.unwrap(), Joined::default());

    // A sheet that shows itself, and a block whose sheet is not there.
    let (nested, [left, right]) = nested();
    let mut other = nested.project().schematic.clone();
    let mut block = other.blocks[&left].clone();
    block.sheet = other.sheets[1].id;
    other.blocks.insert(Id::from_u128(9), block);
    let endless = editor.joined(&other, &how("Endless", true), |_| false);
    assert!(matches!(endless, Err(EditError::Endless)));
    other.blocks.remove(&Id::from_u128(9));
    other.blocks.get_mut(&right).unwrap().file = "sheets/Gone.nva_sch".into();
    let mut editor = editor;
    editor.add_sheet("Gone", |_| false).unwrap();
    editor.show_sheet(FIRST_SHEET);
    let joined = editor.joined(&other, &how("Whole", true), |file| {
        file == "sheets/Whole.nva_sch"
    });
    editor.execute("Add", joined.unwrap().commands).unwrap();
    let all = schematic(&editor);
    let files = all.blocks.values().map(|block| block.file.as_str());
    let files: BTreeSet<&str> = files.collect();
    let expected = [
        "sheets/Gone_2.nva_sch",
        "sheets/Left.nva_sch",
        "sheets/Whole_2.nva_sch",
    ];
    assert_eq!(files, expected.into());
}

#[test]
fn what_is_selected_is_a_design_of_its_own() {
    let mut editor = supply();
    let symbols: Vec<Id> = schematic(&editor).symbols.keys().copied().collect();
    let labels: Vec<Id> = schematic(&editor).labels.keys().copied().collect();
    assert!(editor.excerpt().is_none());
    let first = symbols
        .iter()
        .find(|id| schematic(&editor).symbols[id].reference == "R1");
    let first = *first.unwrap();
    editor.select(labels.iter().copied().chain([first]));
    assert!(editor.make_group().unwrap());
    let excerpt = editor.excerpt().unwrap();
    let part = &excerpt.schematic;
    assert_eq!((part.symbols.len(), part.labels.len()), (1, 2));
    assert_eq!((part.groups.len(), part.variants.len()), (1, 0));
    assert_eq!(excerpt.symbols, [(first, first)].into());

    // It can be put into another design.
    let other = Editor::new(Project {
        schematic: excerpt.schematic,
        ..Project::default()
    });
    let mut whole = empty();
    let joined = join(&mut whole, &other, &how("Part", true));
    assert_eq!(references(&whole), of(&["R1"]));
    assert_eq!(schematic(&whole).groups.len(), 1);
    assert_eq!(schematic(&whole).blocks[&joined.added[0]].pins.len(), 1);
}

#[test]
fn a_selected_block_brings_its_sheet_as_it_is_there() {
    let (mut editor, [_, right]) = nested();
    editor.select([right]);
    let excerpt = editor.excerpt().unwrap();
    let titles = excerpt.schematic.sheets.iter().map(|sheet| sheet.title());
    assert_eq!(titles.collect::<Vec<_>>(), ["Main", "Left"]);
    let (before, after) = (whole(schematic(&editor)), whole(&excerpt.schematic));
    assert_eq!(excerpt.symbols.len(), 2);
    for (old, new) in &excerpt.symbols {
        let old = &before.schematic.symbols[old];
        assert_eq!(old.reference, after.schematic.symbols[new].reference);
        assert!(["R3", "R4"].contains(&old.reference.as_str()));
    }

    // From inside of the block it is the same part.
    let place = editor.places().iter().find(|(_, title)| title == "Right");
    let place = place.unwrap().0.id();
    editor.show_sheet(place);
    let inside: Vec<Id> = editor.page().symbols.keys().copied().collect();
    editor.select(inside.iter().copied());
    let excerpt = editor.excerpt().unwrap();
    let whole_ids = inside.iter().map(|id| (id_in(&[right], *id), *id));
    assert_eq!(excerpt.symbols, whole_ids.collect());
    let names = excerpt.schematic.symbols.values();
    let names: BTreeSet<String> = names.map(|symbol| symbol.reference.clone()).collect();
    assert_eq!(names, of(&["R3", "R4"]));
}

#[test]
fn a_unit_alone_is_a_part_of_its_own() {
    const PAIR: &str = r#"(symbols "pair"
  (format 1)
  (symbol "PAIR" :prefix "U"
    (unit "A" (pin 1 :input :at 0mm 0mm :len 2.54mm :toward right))
    (unit "B" (pin 2 :input :at 0mm 0mm :len 2.54mm :toward right))))
"#;
    let mut project = Project::default();
    project.libraries.symbols = vec![parse_sym_str(PAIR).unwrap()];
    let mut editor = Editor::new(project);
    let symbol = editor
        .place_symbol("pair/PAIR", g(10, 10), 0, false)
        .unwrap();
    let further = editor.add_sheet("More", |_| false).unwrap();
    editor.show_sheet(further);
    let unit = editor.place_unit(symbol, "B", g(10, 30), 0, false).unwrap();
    editor.select([unit]);
    let excerpt = editor.excerpt().unwrap();
    assert_eq!(excerpt.symbols, [(symbol, symbol)].into());
    let part = &excerpt.schematic.symbols[&symbol];
    assert_eq!((&*part.reference, part.unit.as_deref()), ("U1", Some("B")));
    assert!(excerpt.schematic.units.is_empty());

    // Units of one part stay so when all of it is put into a design.
    let mut twice = Editor::new(editor.project().clone());
    let joined = join(&mut twice, &editor, &how("Copy", true));
    let copy = |command: &Command| match command {
        Command::Add(_, Object::Unit(unit)) => Some(unit.symbol),
        _ => None,
    };
    let of_unit = joined.commands.iter().find_map(copy).unwrap();
    assert_eq!(schematic(&twice).symbols[&of_unit].reference, "U2");
    assert_eq!(references(&twice), of(&["U1", "U2"]));
}
