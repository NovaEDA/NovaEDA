//! Parts that are drawn in pieces.

mod common;

use nova_core::{
    Command, FindingKind, Id, Label, LabelKind, Object, Point, Schematic, check_design,
    diff_schematics, erc, id_in, merge_schematics, netlist_errors, places, review_erc, whole,
};

use common::Design;

#[test]
fn a_unit_shows_its_own_pins_and_the_first_one_those_of_no_unit() {
    let project = Design::new().project;
    let dual = project.libraries.symbol("basic/DUAL").unwrap();
    let pins = |unit| -> Vec<&str> { dual.pins_of(unit).map(|pin| &*pin.number).collect() };
    assert_eq!(pins(None), ["5", "1", "2"]);
    assert_eq!(pins(Some("A")), ["5", "1", "2"]);
    assert_eq!(pins(Some("B")), ["3", "4"]);
    assert!(pins(Some("C")).is_empty());
    assert_eq!(dual.pins().count(), 5);
    // The line is a part of every unit, but of none that is not there.
    let shapes = [None, Some("A"), Some("B"), Some("C")].map(|unit| dual.shapes_of(unit).count());
    assert_eq!(shapes, [4, 4, 3, 0]);

    let resistor = project.libraries.symbol("basic/R").unwrap();
    assert_eq!(resistor.pins_of(None).count(), 2);
    assert_eq!(resistor.shapes_of(Some("A")).count(), 0);
    assert!(resistor.has_unit(None) && !resistor.has_unit(Some("A")));
}

#[test]
fn units_are_taken_over_from_a_group_with_its_shapes() {
    let project = Design::new().project;
    let dual = project.libraries.symbol("basic/DUAL").unwrap();
    let resistor = project.libraries.symbol("basic/R").unwrap();
    let empty = nova_core::SymbolInfo::default();
    assert_eq!(empty.taking_over(&dual).units, dual.units);
    // A symbol with a drawing has all of it, and no unit of the group.
    let own = resistor.taking_over(&dual);
    assert_eq!((own.shapes.len(), own.units.len()), (2, 0));
}

#[test]
fn a_unit_joins_what_is_where_it_is() {
    let mut design = Design::new();
    let dual = design.dual("U1", (0, 0));
    design.resistor("R1", (0, 4));
    let power = design.sheet("Power");
    design.on(power);
    design.unit(dual, "B", (0, 0));
    design.resistor("R2", (0, 4));
    assert_eq!(design.joined(), ["N_R1_1: R1.1 U1.2", "N_R2_1: R2.1 U1.4"]);
    // Every pin of the part is there once.
    let pins: usize = (nova_core::nets(&design.project).iter())
        .map(|net| net.pins.len())
        .sum();
    assert_eq!(pins, 9);
}

#[test]
fn a_symbol_can_be_any_of_its_units() {
    let mut design = Design::new();
    let dual = design.dual("U1", (0, 0));
    let schematic = &mut design.project.schematic;
    schematic.symbols.get_mut(&dual).unwrap().unit = Some("B".into());
    design.unit(dual, "A", (100, 0));
    design.resistor("R1", (0, 4));
    design.resistor("R2", (100, 4));
    assert_eq!(design.joined(), ["N_R1_1: R1.1 U1.4", "N_R2_1: R2.1 U1.2"]);
    assert!(design.erc(FindingKind::UnitNotPlaced).is_empty());
}

#[test]
fn units_that_are_missing_twice_there_or_unknown_are_told() {
    let mut design = Design::new();
    let dual = design.dual("U1", (0, 0));
    assert_eq!(
        design.erc(FindingKind::UnitNotPlaced),
        ["U1: unit B is on no sheet"]
    );
    // Its pins are not told one by one.
    let open = design.erc(FindingKind::PinNotConnected);
    assert_eq!(open.len(), 3, "{open:?}");

    let first = design.unit(dual, "B", (50, 0));
    assert!(design.erc(FindingKind::UnitNotPlaced).is_empty());
    let findings = erc(&design.project);
    let pin = |finding: &&nova_core::Finding| finding.message == "U1: pin 3 is not connected";
    assert_eq!(findings.iter().find(pin).unwrap().ids, [first]);

    let second = design.unit(dual, "B", (90, 0));
    design.unit(dual, "C", (130, 0));
    design.unit(Id::from_u128(77), "A", (170, 0));
    let lines = |findings: Vec<nova_core::Finding>| -> Vec<String> {
        let findings = findings.into_iter();
        findings.map(|finding| finding.message).collect()
    };
    let wrong = [
        "unit A: its symbol is not on the schematic",
        "U1: unit B is placed twice",
        "U1: \"basic/DUAL\" has no unit C",
    ];
    assert_eq!(lines(check_design(&design.project)), wrong);
    assert_eq!(lines(netlist_errors(&design.project)), wrong);
    let twice = &check_design(&design.project)[1];
    assert_eq!(twice.ids, [first, second]);
}

#[test]
fn a_unit_that_is_turned_oddly_joins_nothing() {
    let mut design = Design::new();
    let dual = design.dual("U1", (0, 0));
    let unit = design.unit(dual, "B", (50, 0));
    design.resistor("R1", (50, 4));
    assert_eq!(design.joined().len(), 1);
    let units = &mut design.project.schematic.units;
    units.get_mut(&unit).unwrap().turn = 45_000;
    assert!(design.joined().is_empty());
    let odd = design.erc(FindingKind::UnsupportedTurn);
    assert_eq!(
        odd,
        ["U1: turned by 45deg, but pins are placed at quarter turns only"]
    );
}

#[test]
fn a_unit_on_a_sheet_that_is_there_twice_is_of_the_symbol_beside_it() {
    let mut design = Design::new();
    let channel = design.sheet("Channel");
    let further = design.sheet("Further");
    design.block("Left", "Channel", (0, 0), &[]);
    design.block("Right", "Channel", (200, 0), &[]);
    design.on(channel);
    let dual = design.dual("U1", (0, 0));
    design.unit(dual, "B", (50, 0));
    design.block("Deep", "Further", (0, 200), &[]);
    // A sheet inside of the one with the symbol.
    design.on(further);
    design.unit(dual, "B", (0, 0));

    let whole = whole(&design.project.schematic);
    let (symbols, units) = (&whole.schematic.symbols, &whole.schematic.units);
    assert_eq!((symbols.len(), units.len()), (2, 4));
    for (id, symbol) in symbols {
        let own: Vec<_> = (units.values()).filter(|unit| unit.symbol == *id).collect();
        assert_eq!(own.len(), 2);
        assert!(own.iter().any(|unit| unit.sheet == symbol.sheet));
        let path = &whole.place_of(symbol.sheet).unwrap().path;
        for unit in own {
            let inside = &whole.place_of(unit.sheet).unwrap().path;
            assert!(inside.starts_with(path));
        }
    }
}

#[test]
fn a_unit_moves_and_goes_with_a_command() {
    let mut design = Design::new();
    let dual = design.dual("U1", (0, 0));
    let id = design.unit(dual, "B", (50, 0));
    let project = &mut design.project;
    let mut unit = project.schematic.units[&id].clone();
    let names = [
        |unit: &mut nova_core::PlacedUnit| unit.at.x += 1,
        |unit: &mut nova_core::PlacedUnit| unit.turn = 90_000,
        |unit: &mut nova_core::PlacedUnit| unit.flip = true,
        |unit: &mut nova_core::PlacedUnit| unit.unit = "A".into(),
    ]
    .map(|change| {
        change(&mut unit);
        let command = Command::Replace(id, Object::Unit(unit.clone()));
        let name = command.name(project);
        command.apply(project).unwrap();
        name
    });
    assert_eq!(
        names,
        ["Move unit B", "Rotate unit B", "Flip unit B", "Edit unit B"]
    );
    let back = Command::Remove(id).apply(project).unwrap();
    assert!(project.schematic.units.is_empty());
    back.apply(project).unwrap();
    assert_eq!(project.schematic.units[&id], unit);
}

#[test]
fn units_are_on_the_page_of_their_sheet() {
    let mut design = Design::new();
    let dual = design.dual("U1", (0, 0));
    let power = design.sheet("Power");
    design.on(power);
    let unit = design.unit(dual, "B", (0, 0));
    let schematic = &design.project.schematic;
    let page = schematic.page(power);
    assert_eq!(page.ids().collect::<Vec<_>>(), [unit]);
    let mut changed = schematic.clone();
    changed.units.get_mut(&unit).unwrap().at.x = 9;
    assert_eq!(
        schematic
            .sheets_changed(&changed)
            .into_iter()
            .collect::<Vec<_>>(),
        [power]
    );
}

#[test]
fn units_are_compared_and_merged() {
    let mut design = Design::new();
    let dual = design.dual("U1", (0, 0));
    let base = design.project.schematic.clone();
    let id = design.unit(dual, "B", (1_000_000, 0));
    let ours = design.project.schematic.clone();
    let lines = |old: &Schematic, new: &Schematic| -> Vec<String> {
        let changes = diff_schematics(old, new);
        changes.iter().map(ToString::to_string).collect()
    };
    assert_eq!(
        lines(&base, &ours),
        ["+ unit B of U1: unit B, at 1mm 0mm, turn 0deg"]
    );
    let mut moved = ours.clone();
    moved.units.get_mut(&id).unwrap().at.x = 2_000_000;
    assert_eq!(
        lines(&ours, &moved),
        ["~ unit B of U1: at 1mm 0mm -> 2mm 0mm"]
    );

    let conflicts = |ours: &Schematic, theirs: &Schematic, base: &Schematic| -> Vec<String> {
        let merged = merge_schematics(base, ours, theirs);
        let conflicts = merged.conflicts.into_iter();
        conflicts.map(|conflict| conflict.message).collect()
    };
    // One side moves the unit and the other says more about the part.
    let mut named = ours.clone();
    named.symbols.get_mut(&dual).unwrap().value = "LM358".into();
    let merged = merge_schematics(&ours, &moved, &named);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    assert_eq!(merged.design.units, moved.units);

    // Both place the same unit, each with an ID of its own.
    let mut theirs = base.clone();
    let mut unit = ours.units[&id].clone();
    unit.at = Point { x: 0, y: 70 };
    theirs.units.insert(Id::from_u128(500), unit);
    assert_eq!(
        conflicts(&ours, &theirs, &base),
        ["unit B of U1: ours and theirs both placed it"]
    );
    // One side has deleted the part.
    let mut without = base.clone();
    without.symbols.clear();
    assert_eq!(
        conflicts(&ours, &without, &base),
        ["unit B: its symbol was deleted on the other side"]
    );
    // Both turned it another way.
    let mut turned = ours.clone();
    turned.units.get_mut(&id).unwrap().turn = 90_000;
    assert_eq!(
        conflicts(&moved, &turned, &ours),
        ["unit B: it is placed differently in ours and theirs"]
    );
}

#[test]
fn what_is_fine_about_a_unit_stays_fine_when_the_part_is_renamed() {
    let mut design = Design::new();
    let dual = design.dual("U1", (0, 0));
    design.unit(dual, "B", (50, 0));
    let project = &mut design.project;
    let review = review_erc(project);
    let found = (review.open.iter()).find(|(_, found)| found.message.contains("pin 3"));
    let finding = found.unwrap().1.clone();
    let exception = nova_core::erc_exception(project, &finding, "spare");
    let id = Id::from_u128(900);
    project.schematic.exceptions.insert(id, exception);
    let count = review.open.len();
    let symbol = project.schematic.symbols.get_mut(&dual).unwrap();
    symbol.reference = "U7".into();
    assert_eq!(review_erc(project).open.len(), count - 1);
}

#[test]
fn a_mark_is_at_the_pin_of_a_unit_where_that_is() {
    let mut design = Design::new();
    let dual = design.dual("U1", (0, 0));
    design.unit(dual, "B", (50, 0));
    let mark = nova_core::NoConnect {
        sheet: Id::nil(),
        at: Point { x: 50, y: 2 },
    };
    let schematic = &mut design.project.schematic;
    schematic.no_connects.insert(Id::from_u128(800), mark);
    let label = Label {
        sheet: Id::nil(),
        name: "OUT".into(),
        kind: LabelKind::Signal,
        at: Point { x: 50, y: -2 },
    };
    schematic.labels.insert(Id::from_u128(801), label);
    assert!(design.erc(FindingKind::StrayNoConnect).is_empty());
    let open = design.erc(FindingKind::PinNotConnected).join("; ");
    assert!(!open.contains("pin 3") && !open.contains("pin 4"), "{open}");
    assert_eq!(
        design.erc(FindingKind::LabelConnectsNothing),
        ["label OUT connects only U1.3"]
    );
}

#[test]
fn a_unit_is_shown_as_the_part_that_it_has_in_the_whole_design() {
    let mut design = Design::new();
    let channel = design.sheet("Channel");
    let further = design.sheet("Further");
    design.block("Left", "Channel", (0, 0), &[]);
    let right = design.block("Right", "Channel", (200, 0), &[]);
    design.on(channel);
    let dual = design.dual("U1", (0, 0));
    let beside = design.unit(dual, "B", (50, 0));
    design.block("Deep", "Further", (0, 200), &[]);
    design.on(further);
    let inside = design.unit(dual, "B", (7, 0));
    let schematic = &mut design.project.schematic;
    let block = schematic.blocks.get_mut(&right).unwrap();
    block.references.insert(vec![dual], "U5".into());
    block.build.is_left_out = true;

    let whole = whole(schematic);
    let mut shown = Vec::new();
    for (place, _) in places(schematic) {
        for (id, unit) in schematic.units_at(&place) {
            let symbol = &whole.schematic.symbols[&unit.symbol];
            let known = &whole.schematic.units[&id_in(&place.path, id)];
            assert_eq!(known.symbol, unit.symbol);
            assert_eq!(symbol.reference, unit.part.reference);
            assert_eq!(symbol.build.is_left_out, unit.part.build.is_left_out);
            assert_eq!(unit.part.unit.as_deref(), Some("B"));
            let is_left_out = unit.part.build.is_left_out;
            shown.push((unit.part.reference, unit.part.at.x, id, is_left_out));
        }
    }
    shown.sort();
    let at = |id: Id| design.project.schematic.units[&id].at.x;
    let expected = [
        ("U1", inside, false),
        ("U1", beside, false),
        ("U5", inside, true),
        ("U5", beside, true),
    ];
    let expected = expected.map(|(name, id, is_out)| (name.to_string(), at(id), id, is_out));
    assert_eq!(shown, expected);
}

#[test]
fn a_unit_without_a_symbol_is_shown_without_a_name() {
    let mut design = Design::new();
    let lost = design.unit(Id::from_u128(77), "A", (5, 0));
    let shown = &design.project.schematic.units_at(&Default::default())[&lost];
    assert_eq!(shown.symbol, Id::from_u128(77));
    assert_eq!((&*shown.part.reference, &shown.part.lib), ("", &None));
    assert_eq!(shown.part.at, design.project.schematic.units[&lost].at);
}
