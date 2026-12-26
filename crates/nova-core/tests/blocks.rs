//! Blocks: a sheet that is a part of others, once or several times.

mod common;

use common::Design;
use nova_core::{
    Command, FIRST_SHEET, Fields, FindingKind, Id, LabelKind, Object, Part, Variation, annotate,
    annotation_commands, bom, diff_schematics, id_in, merge_schematics, number_copies, whole,
};

/// `R1` on the first sheet, and a sheet with `R2` between the ports `IN` and
/// `OUT`, which is shown by the blocks `Left` and `Right` one behind the other.
fn channels() -> (Design, [Id; 2], Id) {
    let mut design = Design::new();
    let channel = design.sheet("Channel");
    design.resistor("R1", (0, -2));
    let left = design.block("Left", "Channel", (0, 0), &[("IN", 0), ("OUT", 50)]);
    let right = design.block("Right", "Channel", (0, 200), &[("IN", 0), ("OUT", 50)]);
    design.wire((0, 50), (0, 200));
    design.on(channel);
    let inside = design.resistor("R2", (0, 0));
    design.label("IN", LabelKind::Port, (0, -2));
    design.label("OUT", LabelKind::Port, (0, 2));
    (design, [left, right], inside)
}

fn apply(design: &mut Design, commands: Vec<Command>) {
    for command in commands {
        command.apply(&mut design.project).unwrap();
    }
}

/// The references of the whole design with the title of their sheet.
fn references(design: &Design) -> Vec<String> {
    let whole = whole(&design.project.schematic);
    let symbols = whole.schematic.symbols.values();
    let mut found: Vec<String> = symbols
        .map(|symbol| {
            let sheet = whole.schematic.sheet(symbol.sheet).unwrap();
            format!("{} {}", sheet.title(), symbol.reference)
        })
        .collect();
    found.sort();
    found
}

#[test]
fn a_design_without_blocks_is_whole_as_it_is() {
    let mut design = Design::new();
    design.sheet("Power");
    let id = design.resistor("R1", (0, 0));
    let whole = whole(&design.project.schematic);
    assert!(matches!(whole.schematic, std::borrow::Cow::Borrowed(_)));
    assert_eq!(whole.origin(id), id);
    let places: Vec<_> = whole.places.iter().map(|place| place.id()).collect();
    let sheets: Vec<_> = (design.project.schematic.sheets.iter())
        .map(|sheet| sheet.id)
        .collect();
    assert_eq!(places, sheets);
}

#[test]
fn a_sheet_is_there_once_for_each_block() {
    let (design, [left, right], inside) = channels();
    let whole = whole(&design.project.schematic);
    let titles: Vec<_> = (whole.schematic.sheets.iter())
        .map(|sheet| sheet.title().to_string())
        .collect();
    assert_eq!(titles, ["Main", "Left", "Right"]);
    assert_eq!(whole.schematic.symbols.len(), 3);
    for block in [left, right] {
        let id = id_in(&[block], inside);
        assert_eq!(whole.origin(id), inside);
        let place = whole.place_of(whole.schematic.symbols[&id].sheet).unwrap();
        assert_eq!(place.path, [block]);
    }
    assert_ne!(id_in(&[left], inside), id_in(&[right], inside));
    assert_eq!(id_in(&[], inside), inside);
}

#[test]
fn the_pins_of_a_block_lead_to_the_ports_of_its_sheet() {
    let (mut design, ..) = channels();
    let commands = number_copies(&design.project, &design.project.schematic);
    apply(&mut design, commands);
    assert_eq!(
        design.joined(),
        ["Left/IN: R1.2 R2.1", "Left/OUT: R2.2 R3.1"],
        "a net is called as where it is met first"
    );
    for kind in [FindingKind::PinWithoutPort, FindingKind::PortWithoutPin] {
        assert_eq!(design.erc(kind), [""; 0]);
    }
}

#[test]
fn a_name_on_the_sheet_around_comes_before_that_of_a_port() {
    let (mut design, ..) = channels();
    let commands = number_copies(&design.project, &design.project.schematic);
    apply(&mut design, commands);
    design.on(FIRST_SHEET);
    design.label("BETWEEN", LabelKind::Signal, (0, 100));
    assert_eq!(design.joined()[1], "BETWEEN: R2.2 R3.1");
}

#[test]
fn signals_of_a_sheet_are_called_after_its_block() {
    let (mut design, _, _) = channels();
    let channel = design.project.schematic.sheets[1].id;
    design.on(channel);
    design.resistor("R7", (50, 0));
    design.resistor("R8", (50, 4));
    design.label("MID", LabelKind::Signal, (50, 2));
    let commands = number_copies(&design.project, &design.project.schematic);
    apply(&mut design, commands);
    let names: Vec<_> = design.joined();
    assert!(
        names.contains(&"Left/MID: R7.2 R8.1".to_string()),
        "{names:?}"
    );
    assert!(
        names.contains(&"Right/MID: R4.2 R5.1".to_string()),
        "{names:?}"
    );
}

#[test]
fn blocks_can_be_in_blocks() {
    let mut design = Design::new();
    let outer = design.sheet("Outer");
    let inner = design.sheet("Inner");
    design.block("A", "Outer", (0, 0), &[("X", 0)]);
    design.block("B", "Outer", (500, 0), &[("X", 0)]);
    design.on(outer);
    design.block("C", "Inner", (0, 0), &[("Y", 0)]);
    design.label("X", LabelKind::Port, (0, 0));
    design.on(inner);
    design.resistor("R1", (0, 0));
    design.label("Y", LabelKind::Port, (0, 2));
    let commands = number_copies(&design.project, &design.project.schematic);
    assert_eq!(commands.len(), 1, "one block remembers it");
    apply(&mut design, commands);
    assert_eq!(references(&design), ["A/C R1", "B/C R2"]);
    design.on(FIRST_SHEET);
    design.wire((0, 0), (500, 0));
    assert_eq!(design.joined(), ["A/X: R1.2 R2.2"]);
}

#[test]
fn copies_get_references_of_their_own() {
    let (mut design, [left, right], inside) = channels();
    assert_eq!(references(&design), ["Left R2", "Main R1", "Right R2"]);
    assert_eq!(design.erc(FindingKind::DuplicateReference).len(), 1);
    let commands = number_copies(&design.project, &design.project.schematic);
    apply(&mut design, commands);
    assert_eq!(references(&design), ["Left R2", "Main R1", "Right R3"]);
    assert!(design.erc(FindingKind::DuplicateReference).is_empty());
    assert!(number_copies(&design.project, &design.project.schematic).is_empty());
    let blocks = &design.project.schematic.blocks;
    assert!(blocks[&left].references.is_empty());
    assert_eq!(blocks[&right].references[&vec![inside]], "R3");

    // The symbol belongs to the one that is left.
    apply(&mut design, vec![Command::Remove(left)]);
    assert_eq!(references(&design), ["Main R1", "Right R3"]);
    assert!(number_copies(&design.project, &design.project.schematic).is_empty());
}

#[test]
fn numbering_goes_through_all_copies_and_renames_their_parts() {
    let (mut design, [left, right], inside) = channels();
    let commands = number_copies(&design.project, &design.project.schematic);
    apply(&mut design, commands);
    let part = Part {
        symbol: Some(id_in(&[right], inside)),
        reference: "R3".into(),
        ..Part::default()
    };
    apply(
        &mut design,
        vec![Command::Add(Id::from_u128(99), Object::Part(part))],
    );
    // Everything is numbered as it lies.
    let symbol = design.project.schematic.symbols.get_mut(&inside).unwrap();
    symbol.reference = "R50".into();
    let changes = annotate(&design.project, true);
    assert_eq!(changes, [(id_in(&[left], inside), "R2".to_string())]);
    let blocks = &mut design.project.schematic.blocks;
    blocks
        .get_mut(&right)
        .unwrap()
        .references
        .insert(vec![inside], "R60".into());
    let commands = annotation_commands(&design.project, true);
    apply(&mut design, commands);
    assert_eq!(references(&design), ["Left R2", "Main R1", "Right R3"]);
    assert_eq!(
        design.project.board.parts[&Id::from_u128(99)].reference,
        "R3"
    );
    assert_eq!(bom(&design.project)[0].references, ["R1", "R2", "R3"]);
}

#[test]
fn what_does_not_go_together_is_told() {
    let (mut design, ..) = channels();
    let channel = design.project.schematic.sheets[1].id;
    design.on(FIRST_SHEET);
    design.block("Third", "Channel", (0, 400), &[("IN", 0), ("MORE", 10)]);
    design.block("Fourth", "Nowhere", (0, 600), &[]);
    design.label("ALONE", LabelKind::Port, (900, 0));
    assert_eq!(
        design.erc(FindingKind::MissingSheet),
        ["block Fourth: there is no sheet \"Nowhere.nva_sch\""]
    );
    assert_eq!(
        design.erc(FindingKind::PinWithoutPort),
        ["block Third: its sheet has no port MORE"]
    );
    assert_eq!(
        design.erc(FindingKind::PortWithoutPin),
        [
            "block Third: it has no pin for the port OUT",
            "port ALONE is on a sheet that no block shows",
        ]
    );
    design.on(channel);
    design.block("Again", "Channel", (0, 0), &[]);
    assert_eq!(
        design.erc(FindingKind::EndlessSheet),
        ["block Again: its sheet is in itself"]
    );
}

#[test]
fn a_ring_of_sheets_is_still_in_the_design() {
    let mut design = Design::new();
    let (one, two) = (design.sheet("One"), design.sheet("Two"));
    design.on(one);
    design.block("A", "Two", (0, 0), &[]);
    design.resistor("R1", (900, 0));
    design.on(two);
    design.block("B", "One", (0, 0), &[]);
    design.resistor("R2", (900, 0));
    assert_eq!(references(&design), ["One R1", "One/A R2"]);
}

#[test]
fn blocks_in_blocks_do_not_grow_without_end() {
    let mut design = Design::new();
    for level in 0..40 {
        design.block("A", &format!("L{level}"), (0, 0), &[]);
        design.block("B", &format!("L{level}"), (500, 0), &[]);
        let sheet = design.sheet(&format!("L{level}"));
        design.on(sheet);
    }
    let whole = whole(&design.project.schematic);
    assert!(whole.places.len() <= 1000);
    assert!(whole.is_cut);
    assert_eq!(design.erc(FindingKind::EndlessSheet).len(), 1);
}

#[test]
fn a_bus_goes_through_a_block() {
    let mut design = Design::new();
    let inside = design.sheet("Memory");
    design.block("RAM", "Memory", (0, 10), &[("DATA[0..1]", 0)]);
    design.bus((-100, 10), (0, 10));
    design.label("D[0..1]", LabelKind::Signal, (-50, 10));
    design.resistor("R1", (-100, 0));
    design.wire((-100, 2), (-100, 10));
    design.label("D1", LabelKind::Signal, (-100, 5));
    design.on(inside);
    design.bus((0, 10), (100, 10));
    design.label("DATA[0..1]", LabelKind::Port, (100, 10));
    design.resistor("R2", (0, 0));
    design.wire((0, 2), (0, 10));
    design.label("DATA1", LabelKind::Signal, (0, 5));
    assert_eq!(design.joined(), ["D1: R1.2 R2.2"]);
    for kind in [
        FindingKind::PinWithoutPort,
        FindingKind::PortWithoutPin,
        FindingKind::BusWithoutName,
        FindingKind::MisplacedName,
        FindingKind::OffTheBus,
    ] {
        assert_eq!(design.erc(kind), [""; 0]);
    }
}

#[test]
fn blocks_and_buses_are_compared_and_merged() {
    let (mut design, [left, right], inside) = channels();
    let base = design.project.schematic.clone();
    design.on(FIRST_SHEET);
    design.bus((900, 0), (900, 50));
    let ours = &mut design.project.schematic;
    ours.blocks.get_mut(&left).unwrap().name = "First".into();
    let mut theirs = base.clone();
    let block = theirs.blocks.get_mut(&left).unwrap();
    block.references.insert(vec![inside], "R9".into());
    let changes: Vec<_> = (diff_schematics(&base, ours).iter())
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        changes,
        [
            "+ bus: from 0.0009mm 0mm, to 0.0009mm 0.00005mm",
            "~ block Left: name Left -> First",
        ]
    );
    let merged = merge_schematics(&base, ours, &theirs);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    assert_eq!(merged.design.blocks[&left].name, "First");
    assert_eq!(merged.design.blocks[&left].references.len(), 1);
    assert_eq!(merged.design.blocks[&right], base.blocks[&right]);
}

#[test]
fn signals_name_a_net_before_ports_do() {
    let (mut design, _, _) = channels();
    let channel = design.project.schematic.sheets[1].id;
    design.on(channel);
    design.wire((0, 2), (9, 2));
    design.label("Z", LabelKind::Signal, (9, 2));
    design.label("Y", LabelKind::Signal, (5, 2));
    assert_eq!(design.joined()[1], "Left/Y: R2.2 R2.1");
}

#[test]
fn long_names_are_not_copied_without_end() {
    let mut design = Design::new();
    let sheet = design.sheet("Long");
    for y in 0..900 {
        design.block("", "Long", (0, y), &[]);
    }
    design.on(sheet);
    design.label(&"a".repeat(1_000_000), LabelKind::Signal, (0, 0));
    let whole = whole(&design.project.schematic);
    assert!(whole.is_cut);
    assert!(whole.places.len() > 10);
    assert_eq!(whole.places.len(), whole.schematic.sheets.len());
}

#[test]
fn what_is_different_in_variants_is_not_copied_without_end() {
    for is_of_block in [false, true] {
        let mut design = Design::new();
        let sheet = design.sheet("Long");
        for y in 0..900 {
            design.block("", "Long", (0, y), &[]);
        }
        design.on(sheet);
        let part = design.resistor("R1", (0, 0));
        let block = design.block("", "Missing", (0, 0), &[]);
        let schematic = &mut design.project.schematic;
        let build = match is_of_block {
            true => &mut schematic.blocks.get_mut(&block).unwrap().build,
            false => &mut schematic.symbols.get_mut(&part).unwrap().build,
        };
        let long = "a".repeat(500_000);
        let variation = Variation {
            value: Some(long.clone()),
            lib: Some(long),
            ..Variation::default()
        };
        build.set("Lite", variation);
        let whole = whole(&design.project.schematic);
        assert!(whole.is_cut);
        assert!(whole.places.len() > 10);
    }
}

#[test]
fn what_is_said_about_parts_is_not_copied_without_end() {
    for (is_of_variant, is_name) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut design = Design::new();
        let sheet = design.sheet("Long");
        for y in 0..900 {
            design.block("", "Long", (0, y), &[]);
        }
        design.on(sheet);
        let part = design.resistor("R1", (0, 0));
        let symbol = design.project.schematic.symbols.get_mut(&part).unwrap();
        let long = "a".repeat(1_000_000);
        let fields = match is_name {
            true => Fields::from([(long, String::new())]),
            false => Fields::from([("MPN".to_string(), long)]),
        };
        match is_of_variant {
            true => symbol.build.set(
                "Lite",
                Variation {
                    fields,
                    ..Variation::default()
                },
            ),
            false => symbol.fields = fields,
        }
        let whole = whole(&design.project.schematic);
        assert!(whole.is_cut, "variant: {is_of_variant}, name: {is_name}");
        assert!(whole.places.len() > 10);
    }
}

#[test]
fn long_titles_are_cut_short_in_names() {
    let mut design = Design::new();
    let sheet = design.sheet("Long");
    design.block(&"a".repeat(1_000_000), "Long", (0, 0), &[]);
    design.on(sheet);
    design.resistor(&"R".repeat(1_000_000), (0, 0));
    for x in 1..200 {
        design.label("X", LabelKind::Signal, (x, 0));
        design.label(&format!("N{x}"), LabelKind::Signal, (x, 9));
    }
    let names = nova_core::nets(&design.project).into_iter();
    let longest = names.map(|net| net.name.len()).max();
    assert!(longest.unwrap() < 1000, "{longest:?}");
}

#[test]
fn a_new_copy_does_not_rename_the_old_one() {
    let mut design = Design::new();
    let sheet = design.sheet("Left");
    design.on(FIRST_SHEET);
    design.block("Left", "Left", (0, 10), &[]);
    design.on(sheet);
    let part = design.resistor("R1", (0, 0));
    let before = design.project.schematic.clone();
    // It comes first, as it is above the other one.
    design.on(FIRST_SHEET);
    let above = design.block("Above", "Left", (0, 0), &[]);
    let commands = number_copies(&design.project, &before);
    let [Command::Replace(id, Object::Block(block))] = &commands[..] else {
        panic!("{commands:?}");
    };
    assert_eq!((*id, block.references[&vec![part]].as_str()), (above, "R2"));
}

#[test]
fn copies_that_are_called_as_their_first_are_numbered() {
    let (mut design, [left, right], inside) = channels();
    let changes = annotate(&design.project, false);
    let copy = id_in(&[right], inside);
    assert_eq!(changes, [(copy, "R3".to_string())]);
    let commands = annotation_commands(&design.project, false);
    apply(&mut design, commands);
    let whole = whole(&design.project.schematic);
    let symbols = &whole.schematic.symbols;
    assert_eq!(symbols[&id_in(&[left], inside)].reference, "R2");
    assert_eq!(symbols[&copy].reference, "R3");
    assert_eq!(annotate(&design.project, false), []);
}

#[test]
fn a_name_with_its_sheet_is_no_other_name() {
    let mut design = Design::new();
    let filter = design.sheet("Filter");
    design.on(filter);
    design.resistor("R1", (0, 0));
    design.resistor("R2", (10, 0));
    design.wire((0, -2), (10, -2));
    design.label("Filter/IN", LabelKind::Power, (5, -2));
    design.label("IN", LabelKind::Signal, (0, -2));
    assert_eq!(design.erc(FindingKind::NetNameConflict), [""; 0]);
    design.label("OUT", LabelKind::Signal, (6, -2));
    let said = ["net Filter/IN is also named OUT"];
    assert_eq!(design.erc(FindingKind::NetNameConflict), said);
}
