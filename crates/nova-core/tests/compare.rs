use nova_core::{
    Analysis, Board, Bundle, Caption, Change, ChangeKind, Contour, CustomRule, Dimension, Hatch,
    Id, Ink, InkShape, Keepout, Kind, Label, LabelKind, Layer, Measure, Merged, NoConnect, Part,
    PlacedSymbol, Plane, Point, Quantity, Rules, Schematic, Side, Simulation, Sketch, Source, Span,
    Track, Variant, Via, Which, Wire, Zone, diff_boards, diff_schematics, merge_boards,
    merge_schematics,
};

fn id(number: u128) -> Id {
    Id::from_u128(number)
}

fn mm(x: i64, y: i64) -> Point {
    Point {
        x: x * 1_000_000,
        y: y * 1_000_000,
    }
}

fn symbol(reference: &str, value: &str, at: Point) -> PlacedSymbol {
    PlacedSymbol {
        sheet: Id::nil(),
        lib: Some("std/Passive/R".into()),
        unit: None,
        reference: reference.into(),
        value: value.into(),
        footprint: None,
        fields: Default::default(),
        at,
        turn: 0,
        flip: false,
        build: Default::default(),
        spice: Default::default(),
        swaps: Default::default(),
    }
}

fn part(reference: &str, at: Point) -> Part {
    Part {
        footprint: Some("R_0603".into()),
        reference: reference.into(),
        at,
        ..Part::default()
    }
}

/// `R1` with 330 ohms and a wire.
fn schematic() -> Schematic {
    let mut schematic = Schematic::default();
    schematic
        .symbols
        .insert(id(1), symbol("R1", "330", mm(10, 10)));
    let (from, to) = (mm(0, 0), mm(5, 0));
    schematic.wires.insert(
        id(2),
        Wire {
            sheet: Id::nil(),
            from,
            to,
        },
    );
    schematic
}

fn lines(changes: &[Change]) -> Vec<String> {
    changes.iter().map(Change::to_string).collect()
}

fn messages<T>(merged: &Merged<T>) -> Vec<&str> {
    let conflicts = merged.conflicts.iter();
    conflicts.map(|found| found.message.as_str()).collect()
}

#[test]
fn equal_designs_have_no_changes() {
    assert!(diff_schematics(&schematic(), &schematic()).is_empty());
    assert!(diff_boards(&Board::default(), &Board::default()).is_empty());
}

#[test]
fn schematic_changes_are_told_by_what_the_objects_are_called() {
    let old = schematic();
    let mut new = schematic();
    let changed = new.symbols.get_mut(&id(1)).unwrap();
    changed.value = "470".into();
    changed.at = mm(20, 10);
    changed.footprint = Some("R_0603".into());
    new.symbols.insert(id(12), symbol("R10", "1k", mm(1, 1)));
    new.symbols.insert(id(11), symbol("R2", "1k", mm(2, 2)));
    new.wires.clear();
    let label = Label {
        sheet: Id::nil(),
        name: "VCC".into(),
        kind: LabelKind::Power,
        at: mm(0, 0),
    };
    new.labels.insert(id(3), label);
    new.no_connects.insert(
        id(4),
        NoConnect {
            sheet: Id::nil(),
            at: mm(7, 8),
        },
    );

    let changes = diff_schematics(&old, &new);
    assert_eq!(
        lines(&changes),
        [
            "~ symbol R1: value 330 -> 470, footprint none -> R_0603, at 10mm 10mm -> 20mm 10mm",
            "+ symbol R2: library std/Passive/R, value 1k, at 2mm 2mm, turn 0deg",
            "+ symbol R10: library std/Passive/R, value 1k, at 1mm 1mm, turn 0deg",
            "- wire: from 0mm 0mm, to 5mm 0mm",
            "+ label VCC: kind power, at 0mm 0mm",
            "+ no-connect: at 7mm 8mm",
        ]
    );
    assert_eq!(changes[0].kind, ChangeKind::Changed);
    assert_eq!(changes[0].id, Some(id(1)));
}

#[test]
fn variants_and_simulations_are_compared_by_their_names() {
    let mut old = schematic();
    let variant = |name: &str, about: &str| Variant {
        name: name.into(),
        about: about.into(),
    };
    old.variants = vec![variant("Lite", "cheap"), variant("Full", "")];
    let sweep = Analysis::Sweep {
        source: "VIN".into(),
        from: "0".into(),
        to: "5".into(),
        step: "0.1".into(),
    };
    let source = |name: &str, drive: &str, is_current: bool| Source {
        name: name.into(),
        is_current,
        plus: "IN".into(),
        minus: String::new(),
        drive: drive.into(),
    };
    let simulation = |name: &str, analysis: Analysis| Simulation {
        name: name.into(),
        analysis,
        sources: vec![source("VIN", "5", false)],
        ..Simulation::default()
    };
    old.simulations = vec![simulation("Step", sweep), Simulation::default()];

    let mut new = old.clone();
    // Where they stand in the list is no change.
    new.variants = vec![variant("Pro", "all of it"), variant("Lite", "cheaper")];
    new.simulations.reverse();
    assert!(diff_schematics(&old, &old.clone()).is_empty());
    let changed = &mut new.simulations[1];
    changed.analysis = Analysis::Time {
        stop: "5ms".into(),
        step: String::new(),
    };
    changed.sources.push(source("LOAD", "1m", true));
    changed.probes = vec!["V(OUT)".into(), "I(R1)".into()];

    assert_eq!(
        lines(&diff_schematics(&old, &new)),
        [
            "- variant Full",
            "~ variant Lite: description cheap -> cheaper",
            "+ variant Pro: description all of it",
            "~ simulation Step: analysis sweep source VIN from 0 to 5 step 0.1 -> time stop 5ms, \
             sources VIN voltage 5 from ground to IN -> VIN voltage 5 from ground to IN, \
             LOAD current 1m from ground to IN, probes none -> V(OUT) I(R1)",
        ]
    );
}

#[test]
fn a_renamed_symbol_is_called_by_its_old_name() {
    let mut new = schematic();
    new.symbols.get_mut(&id(1)).unwrap().reference = "R7".into();
    let changes = diff_schematics(&schematic(), &new);
    assert_eq!(lines(&changes), ["~ symbol R1: reference R1 -> R7"]);
}

#[test]
fn board_changes_include_the_outline() {
    let mut old = Board::default();
    old.parts.insert(id(1), part("R1", mm(1, 1)));
    let mut new = old.clone();
    new.outline = Some(Contour::rectangle(mm(0, 0), mm(50, 30)));
    new.layers = 4;
    let moved = new.parts.get_mut(&id(1)).unwrap();
    moved.side = Side::Bottom;
    moved.turn = 90_000;
    moved.nets.insert("1".into(), "GND".into());
    moved.caption = Some(Caption {
        at: mm(0, 1),
        size: 1_000_000,
        turn: 0,
    });
    let mut track = Track {
        to: mm(1, 0),
        width: 250_000,
        ..Track::default()
    };
    new.tracks.insert(id(2), track.clone());
    track.net = Some("GND".into());
    new.tracks.insert(id(3), track);
    let zone = Zone {
        net: Some("GND".into()),
        layers: [Layer::Top, Layer::Inner(1)].into(),
        contour: Contour::rectangle(mm(0, 0), mm(5, 5)),
        clearance: 200_000,
        width: 250_000,
        hatch: Some(Hatch {
            width: 300_000,
            gap: 600_000,
            turn: 45_000,
        }),
        ..Zone::default()
    };
    new.zones.insert(id(4), zone);
    new.cuts
        .insert(id(5), Contour::polygon([mm(0, 0), mm(1, 0), mm(1, 1)]));
    assert_eq!(
        lines(&diff_boards(&old, &new)),
        [
            "~ board: layers 2 -> 4",
            "+ outline: from 0mm 0mm, to 50mm 30mm",
            "+ cut: points 0mm 0mm 1mm 0mm 1mm 1mm",
            "~ part R1: turn 0deg -> 90deg, side top -> bottom, caption none -> 0mm 1mm 1mm 0deg, \
             nets none -> 1 GND",
            "+ track: from 0mm 0mm, to 1mm 0mm, width 0.25mm, layer top",
            "+ track of GND: from 0mm 0mm, to 1mm 0mm, width 0.25mm, layer top",
            "+ zone of GND: layers top inner1, from 0mm 0mm, to 5mm 5mm, clearance 0.2mm, \
             width 0.25mm, joint solid, hatch 0.3mm 0.6mm 45deg, rank 0",
        ]
    );
}

#[test]
fn changes_of_both_sides_are_put_together() {
    let base = schematic();
    let mut ours = base.clone();
    ours.symbols.get_mut(&id(1)).unwrap().value = "470".into();
    ours.symbols.insert(id(5), symbol("R2", "1k", mm(1, 1)));
    let mut theirs = base.clone();
    theirs.symbols.get_mut(&id(1)).unwrap().at = mm(30, 30);
    theirs.symbols.insert(id(6), symbol("R3", "2k", mm(2, 2)));
    theirs.wires.clear();

    let merged = merge_schematics(&base, &ours, &theirs);
    assert_eq!(messages(&merged), [""; 0]);
    let symbols = &merged.design.symbols;
    assert_eq!(symbols.len(), 3);
    // Both changes of one symbol.
    assert_eq!(symbols[&id(1)], symbol("R1", "470", mm(30, 30)));
    assert!(merged.design.wires.is_empty());
}

#[test]
fn the_same_change_on_both_sides_is_no_conflict() {
    let base = schematic();
    let mut both = base.clone();
    both.symbols.get_mut(&id(1)).unwrap().value = "470".into();
    both.wires.clear();
    let merged = merge_schematics(&base, &both, &both);
    assert!(merged.conflicts.is_empty());
    assert_eq!(merged.design, both);
}

#[test]
fn different_changes_of_one_property_are_a_conflict_that_keeps_ours() {
    let base = schematic();
    let with_value = |value: &str| {
        let mut changed = base.clone();
        changed.symbols.get_mut(&id(1)).unwrap().value = value.into();
        changed
    };
    let merged = merge_schematics(&base, &with_value("470"), &with_value("560"));
    assert_eq!(
        messages(&merged),
        ["symbol R1: value is 470 in ours and 560 in theirs, was 330"]
    );
    assert_eq!(merged.conflicts[0].id, Some(id(1)));
    assert_eq!(merged.design.symbols[&id(1)].value, "470");
}

#[test]
fn swapped_pins_are_compared_and_merged() {
    let base = schematic();
    let with_swap = |one: &str, other: &str| {
        let mut changed = base.clone();
        let symbol = changed.symbols.get_mut(&id(1)).unwrap();
        symbol.swaps.swap(one, other);
        changed
    };
    let ours = with_swap("1", "2");
    assert_eq!(
        lines(&diff_schematics(&base, &ours)),
        ["~ symbol R1: swapped pins none -> 1 2"]
    );
    let merged = merge_schematics(&base, &ours, &base);
    assert_eq!(merged.design, ours);
    let merged = merge_schematics(&base, &ours, &with_swap("1", "3"));
    assert_eq!(
        messages(&merged),
        ["symbol R1: swapped pins is 1 2 in ours and 1 3 in theirs, was none"]
    );
    assert_eq!(merged.design, ours);
}

#[test]
fn a_move_and_a_turn_do_not_mix() {
    // Together they would put the pins where neither side had them.
    let base = schematic();
    let mut ours = base.clone();
    ours.symbols.get_mut(&id(1)).unwrap().at = mm(20, 20);
    let mut theirs = base.clone();
    theirs.symbols.get_mut(&id(1)).unwrap().turn = 90_000;
    let merged = merge_schematics(&base, &ours, &theirs);
    assert_eq!(
        messages(&merged),
        ["symbol R1: it is placed differently in ours and theirs"]
    );
    assert_eq!(merged.design, ours);
}

#[test]
fn what_one_side_deleted_and_the_other_changed_is_kept() {
    let base = schematic();
    let mut deleted = base.clone();
    deleted.symbols.clear();
    let mut changed = base.clone();
    changed.symbols.get_mut(&id(1)).unwrap().value = "470".into();

    let merged = merge_schematics(&base, &deleted, &changed);
    assert_eq!(
        messages(&merged),
        ["symbol R1: deleted in ours, changed in theirs; it is kept"]
    );
    assert_eq!(merged.design.symbols[&id(1)].value, "470");
    let merged = merge_schematics(&base, &changed, &deleted);
    assert_eq!(
        messages(&merged),
        ["symbol R1: changed in ours, deleted in theirs; it is kept"]
    );
    assert_eq!(merged.design.symbols[&id(1)].value, "470");
}

#[test]
fn one_reference_given_on_both_sides_is_a_conflict() {
    let base = schematic();
    let mut ours = base.clone();
    ours.symbols.insert(id(5), symbol("R2", "1k", mm(1, 1)));
    ours.symbols.insert(id(7), symbol("R?", "1k", mm(1, 1)));
    let mut theirs = base.clone();
    theirs.symbols.insert(id(6), symbol("R2", "2k", mm(2, 2)));
    theirs.symbols.insert(id(8), symbol("R?", "2k", mm(2, 2)));
    let merged = merge_schematics(&base, &ours, &theirs);
    assert_eq!(
        messages(&merged),
        ["symbol R2: ours and theirs gave this reference to different symbols"]
    );
    // Both are there, to be numbered again.
    assert_eq!(merged.design.symbols.len(), 5);
}

#[test]
fn rules_and_the_areas_they_are_about_are_compared() {
    let mut old = Board::default();
    let area = Keepout {
        contour: Contour::rectangle(mm(0, 0), mm(5, 5)),
        layers: [Layer::Top].into(),
        ..Keepout::default()
    };
    old.keepouts.insert(id(1), area);
    let mut new = old.clone();
    new.keepouts.get_mut(&id(1)).unwrap().name = "BGA".into();
    let mut rule = CustomRule {
        name: "HV".into(),
        one: Which {
            kinds: [Kind::Track, Kind::Pad].into(),
            classes: vec!["HV".into()],
            ..Which::default()
        },
        other: Which {
            nets: vec!["!HV*".into(), "GND".into()],
            parts: vec!["U1".into()],
            areas: vec!["BGA".into()],
            ..Which::default()
        },
        layers: [Layer::Top].into(),
        ..CustomRule::default()
    };
    rule.set(Quantity::Clearance, Span::from(1_500_000));
    let width = Span {
        least: None,
        usual: Some(400_000),
        most: Some(500_000),
    };
    rule.set(Quantity::Width, width);
    new.rules.custom = vec![rule, CustomRule::default()];
    assert_eq!(
        lines(&diff_boards(&old, &new)),
        [
            "~ board: rules none -> HV: kinds track pad, classes HV, to nets !HV* GND, to parts U1, \
             to areas BGA, layers top, clearance min 1.5mm, width usual 0.4mm max 0.5mm; : ",
            "~ keepout: called none -> BGA",
        ]
    );
}

#[test]
fn boards_are_merged_like_schematics() {
    let area = |x| Some(Contour::rectangle(mm(0, 0), mm(x, 10)));
    let mut base = Board {
        outline: area(10),
        ..Board::default()
    };
    base.parts.insert(id(1), part("R1", mm(1, 1)));
    let mut ours = base.clone();
    ours.outline = area(20);
    ours.parts.get_mut(&id(1)).unwrap().footprint = Some("R_0402".into());
    let mut theirs = base.clone();
    let theirs_part = theirs.parts.get_mut(&id(1)).unwrap();
    theirs_part.at = mm(3, 3);
    theirs_part.locked = true;
    theirs_part.nets.insert("1".into(), "GND".into());
    theirs.layers = 4;
    theirs.rules.limits.width = 1;
    ours.vias.insert(id(2), Via::default());
    theirs.vias.insert(id(3), Via::default());

    let merged = merge_boards(&base, &ours, &theirs);
    assert!(merged.conflicts.is_empty());
    assert_eq!(merged.design.outline, area(20));
    let merged_part = &merged.design.parts[&id(1)];
    assert_eq!(merged_part.footprint.as_deref(), Some("R_0402"));
    assert_eq!((merged_part.at, merged_part.nets.len()), (mm(3, 3), 1));
    assert!(merged_part.locked);
    assert_eq!((merged.design.layers, merged.design.vias.len()), (4, 2));
    assert_eq!(merged.design.rules, theirs.rules);

    theirs.outline = area(30);
    ours.layers = 6;
    ours.rules = Rules::default();
    ours.rules.limits.width = 2;
    let merged = merge_boards(&base, &ours, &theirs);
    assert_eq!(
        messages(&merged),
        [
            "layers: they are different in ours and theirs",
            "rules: they are different in ours and theirs",
            "outline: it is different in ours and theirs",
        ]
    );
    assert_eq!(merged.design.outline, area(20));
}

#[test]
fn drawings_of_a_schematic_are_compared_and_merged() {
    let line = |to| Sketch {
        sheet: Id::nil(),
        ink: Ink {
            shape: InkShape::Line { from: mm(0, 0), to },
            width: 0,
        },
    };
    let mut base = Schematic::default();
    base.sketches.insert(id(1), line(mm(5, 0)));
    let mut ours = base.clone();
    ours.sketches.insert(id(1), line(mm(6, 0)));
    let mut theirs = base.clone();
    theirs.sketches.insert(id(2), line(mm(0, 7)));
    let changes = diff_schematics(&base, &ours);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].to_string(), "~ drawing: to 5mm 0mm -> 6mm 0mm");

    let merged = merge_schematics(&base, &ours, &theirs);
    assert!(merged.conflicts.is_empty());
    assert_eq!(merged.design.sketches[&id(1)], line(mm(6, 0)));
    assert_eq!(merged.design.sketches.len(), 2);
}

#[test]
fn dimensions_of_a_board_are_compared_and_merged() {
    let level = Dimension {
        plane: Plane::Note,
        measure: Measure::Level,
        from: mm(0, 0),
        to: mm(5, 0),
        away: 2_000_000,
        size: 1_000_000,
        width: 100_000,
    };
    let mut base = Board::default();
    base.dimensions.insert(id(1), level.clone());
    let mut ours = base.clone();
    ours.dimensions.get_mut(&id(1)).unwrap().to = mm(8, 0);
    let mut theirs = base.clone();
    theirs.dimensions.insert(id(2), level);
    let changes = diff_boards(&base, &ours);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].to_string(), "~ dimension: to 5mm 0mm -> 8mm 0mm");
    let merged = merge_boards(&base, &ours, &theirs);
    assert!(merged.conflicts.is_empty());
    assert_eq!(merged.design.dimensions.len(), 2);
}

#[test]
fn who_is_in_a_group_is_put_together() {
    let group = |name: &str, members: &[u128]| Bundle {
        name: name.into(),
        members: members.iter().map(|member| id(*member)).collect(),
        ..Bundle::default()
    };
    let with = |group: Bundle| {
        let mut board = Board::default();
        board.groups.insert(id(9), group);
        board
    };
    let base = with(group("Power", &[1, 2, 3]));
    // One side adds something and gives it a name, the other takes one out.
    let ours = with(group("Supply", &[1, 2, 3, 4]));
    let theirs = with(group("Power", &[1, 3, 5]));
    let changes = lines(&diff_boards(&base, &ours));
    assert_eq!(changes.len(), 1);
    assert!(changes[0].starts_with("~ group Power: name Power -> Supply, members "));
    let merged = merge_boards(&base, &ours, &theirs);
    assert!(merged.conflicts.is_empty());
    assert_eq!(merged.design, with(group("Supply", &[1, 3, 4, 5])));

    let theirs = with(group("Rail", &[1, 2, 3]));
    let merged = merge_boards(&base, &ours, &theirs);
    assert_eq!(merged.conflicts.len(), 1);
    assert_eq!(merged.design.groups[&id(9)].name, "Supply");
}
