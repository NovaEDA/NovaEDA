//! Versions of a design in which some parts are others or left out.

mod common;

use common::Design;
use nova_core::{
    Command, Entry, FindingKind, Id, Object, Part, PlacedSymbol, Role, Shape, Simulation, Variant,
    Variation, bom, check_design, diff_schematics, id_in, left_out_parts, merge_schematics,
    positions, variant_commands, whole,
};

fn variant(name: &str) -> Variant {
    Variant {
        name: name.into(),
        about: String::new(),
    }
}

fn value(value: &str) -> Variation {
    Variation {
        value: Some(value.into()),
        ..Variation::default()
    }
}

fn fitted(is_fitted: bool) -> Variation {
    Variation {
        is_fitted: Some(is_fitted),
        ..Variation::default()
    }
}

/// `R1` of 1k and `R2` of 2k. In `Lite` there is no `R2`, and in `Pro` the
/// first one has 10k.
fn design() -> (Design, [Id; 2]) {
    let mut design = Design::new();
    let ids = [
        design.resistor("R1", (0, 0)),
        design.resistor("R2", (10, 0)),
    ];
    let schematic = &mut design.project.schematic;
    schematic.variants = vec![variant("Lite"), variant("Pro")];
    for (id, value) in ids.iter().zip(["1k", "2k"]) {
        schematic.symbols.get_mut(id).unwrap().value = value.into();
    }
    set(&mut design, ids[1], "Lite", fitted(false));
    set(&mut design, ids[0], "Pro", value("10k"));
    (design, ids)
}

fn symbol(design: &mut Design, id: Id) -> &mut PlacedSymbol {
    design.project.schematic.symbols.get_mut(&id).unwrap()
}

fn set(design: &mut Design, id: Id, name: &str, variation: Variation) {
    symbol(design, id).build.set(name, variation);
}

/// What is bought, such as `R1 R2 1k`.
fn bought(design: &Design, variant: Option<&str>) -> Vec<String> {
    let lines = bom(&design.project.in_variant(variant));
    let lines = lines.into_iter();
    lines
        .map(|line| format!("{} {}", line.references.join(" "), line.cell("Value")))
        .collect()
}

#[test]
fn a_variant_has_other_values_and_leaves_parts_out() {
    let (mut design, [first, _]) = design();
    assert_eq!(bought(&design, None), ["R1 1k", "R2 2k"]);
    assert_eq!(bought(&design, Some("Lite")), ["R1 1k"]);
    assert_eq!(bought(&design, Some("Pro")), ["R1 10k", "R2 2k"]);

    // What is left out otherwise can be there in a variant.
    symbol(&mut design, first).build.is_left_out = true;
    set(&mut design, first, "Lite", fitted(true));
    assert_eq!(bought(&design, None), ["R2 2k"]);
    assert_eq!(bought(&design, Some("Lite")), ["R1 1k"]);
    assert_eq!(bought(&design, Some("Pro")), ["R2 2k"]);
}

#[test]
fn a_variant_can_use_another_part() {
    let (mut design, [first, _]) = design();
    let other = Variation {
        lib: Some("basic/Precise".into()),
        ..Variation::default()
    };
    set(&mut design, first, "Lite", other);
    let symbols = |variant| {
        let lines = bom(&design.project.in_variant(variant));
        lines
            .iter()
            .map(|line| line.cell("Symbol").into_owned())
            .collect()
    };
    let (usual, lite): (Vec<_>, Vec<_>) = (symbols(None), symbols(Some("Lite")));
    assert_eq!(usual, ["basic/R", "basic/R"]);
    assert_eq!(lite, ["basic/Precise"]);
}

#[test]
fn a_part_that_changes_nothing_is_not_remembered() {
    let (mut design, [first, _]) = design();
    set(&mut design, first, "Pro", Variation::default());
    assert!(symbol(&mut design, first).build.variants.is_empty());
}

#[test]
fn parts_that_are_left_out_are_not_placed() {
    let (mut design, ids) = design();
    let mut parts = Vec::new();
    for (number, id) in ids.iter().enumerate() {
        let part = Part {
            symbol: Some(*id),
            reference: format!("R{}", number + 1),
            ..Part::default()
        };
        parts.push(Id::from_u128(100 + number as u128));
        design.project.board.parts.insert(parts[number], part);
    }
    let placed = |variant| -> Vec<String> {
        let parts = positions(&design.project.in_variant(variant)).into_iter();
        parts
            .map(|part| format!("{} {}", part.reference, part.value))
            .collect()
    };
    assert_eq!(placed(None), ["R1 1k", "R2 2k"]);
    assert_eq!(placed(Some("Lite")), ["R1 1k"]);
    assert_eq!(placed(Some("Pro")), ["R1 10k", "R2 2k"]);
    let lite = design.project.in_variant(Some("Lite"));
    assert!(left_out_parts(&lite).into_iter().eq([parts[1]]));
    assert!(left_out_parts(&design.project).is_empty());
}

#[test]
fn a_whole_block_can_be_left_out() {
    let mut design = Design::new();
    let sheet = design.sheet("Channel");
    let left = design.block("Left", "Channel", (0, 0), &[]);
    let right = design.block("Right", "Channel", (200, 0), &[]);
    design.on(sheet);
    let resistor = design.resistor("R1", (0, 0));
    let schematic = &mut design.project.schematic;
    schematic.variants = vec![variant("Mono")];
    let block = schematic.blocks.get_mut(&right).unwrap();
    block.build.set("Mono", fitted(false));

    let count = |variant| {
        let project = design.project.in_variant(variant);
        let whole = whole(&project.schematic);
        let is_there = |block| {
            let symbol = &whole.schematic.symbols[&id_in(&[block], resistor)];
            !symbol.build.is_left_out
        };
        (is_there(left), is_there(right))
    };
    assert_eq!(count(None), (true, true));
    assert_eq!(count(Some("Mono")), (true, false));
}

#[test]
fn variants_are_renamed_copied_and_taken_away() {
    let (mut design, [first, second]) = design();
    let was = |name: &str| Some(name.to_string());
    let wanted = [
        (variant("Professional"), was("Pro")),
        (variant("Best"), was("Pro")),
        (variant("Empty"), None),
    ];
    for command in variant_commands(&design.project.schematic, &wanted) {
        command.apply(&mut design.project).unwrap();
    }
    let names = design.project.schematic.variants.iter();
    let names: Vec<&str> = names.map(|variant| variant.name.as_str()).collect();
    assert_eq!(names, ["Professional", "Best", "Empty"]);
    assert_eq!(bought(&design, Some("Professional")), ["R1 10k", "R2 2k"]);
    assert_eq!(bought(&design, Some("Best")), ["R1 10k", "R2 2k"]);
    assert_eq!(bought(&design, Some("Empty")), ["R1 1k", "R2 2k"]);
    assert_eq!(symbol(&mut design, first).build.variants.len(), 2);
    assert!(symbol(&mut design, second).build.variants.is_empty());
    // Nothing is to do for what is there already.
    let same: Vec<_> = (design.project.schematic.variants.iter())
        .map(|variant| (variant.clone(), Some(variant.name.clone())))
        .collect();
    assert!(variant_commands(&design.project.schematic, &same).is_empty());
}

#[test]
fn the_list_of_variants_can_be_undone() {
    let (mut design, _) = design();
    let old = design.project.clone();
    let command = Command::SetVariants(vec![variant("Only")]);
    assert_eq!(command.name(&design.project), "Change the variants");
    let back = command.apply(&mut design.project).unwrap();
    assert_eq!(design.project.schematic.variants, [variant("Only")]);
    assert_eq!(Command::between(&design.project, &old), [back]);
}

#[test]
fn mistakes_in_variants_are_found() {
    let (mut design, [first, second]) = design();
    let library = &mut design.project.libraries.symbols[0];
    let Entry::Symbol(resistor) = library.entries[0].clone() else {
        panic!("not a symbol");
    };
    let mut twin = resistor.clone();
    twin.name = "Twin".into();
    let mut wide = resistor;
    wide.name = "Wide".into();
    wide.footprint = Some("Large".into());
    if let Shape::Pin(pin) = &mut wide.shapes[0] {
        pin.at.y -= 5;
    }
    library
        .entries
        .extend([Entry::Symbol(twin), Entry::Symbol(wide)]);
    symbol(&mut design, first).footprint = Some("Small".into());
    let part = |lib: &str| Variation {
        lib: Some(lib.into()),
        ..Variation::default()
    };
    set(&mut design, first, "Lite", part("basic/Twin"));
    set(&mut design, first, "Pro", part("basic/Wide"));
    set(&mut design, second, "Lite", part("basic/None"));
    set(&mut design, second, "Lost", fitted(false));
    let kinds = [
        FindingKind::UnknownVariant,
        FindingKind::VariantPins,
        FindingKind::VariantFootprint,
        FindingKind::MissingLibrarySymbol,
    ];
    let findings = check_design(&design.project).into_iter();
    let found: Vec<_> = findings
        .filter(|finding| kinds.contains(&finding.kind))
        .map(|finding| (finding.kind, finding.message))
        .collect();
    let wanted = [
        (
            FindingKind::VariantPins,
            "R1: the pins of \"basic/Wide\" in the variant Pro are not where those of \"basic/R\" are",
        ),
        (
            FindingKind::VariantFootprint,
            "R1: \"basic/Wide\" in the variant Pro has the footprint \"Large\", not \"Small\"",
        ),
        (
            FindingKind::MissingLibrarySymbol,
            "R2: no symbol \"basic/None\" in the libraries, which the variant Lite uses",
        ),
        (FindingKind::UnknownVariant, "R2: there is no variant Lost"),
    ];
    assert_eq!(found, wanted.map(|(kind, text)| (kind, text.to_string())));
}

#[test]
fn differences_in_variants_are_told_and_merged() {
    let (base, [first, second]) = design();
    let base = base.project.schematic;
    let mut ours = base.clone();
    let mut theirs = base.clone();
    let build = |schematic: &mut nova_core::Schematic, id, name: &str, variation| {
        let symbol = schematic.symbols.get_mut(&id).unwrap();
        symbol.build.set(name, variation);
    };
    build(&mut ours, first, "Lite", value("22k"));
    build(&mut theirs, first, "Pro", value("33k"));
    theirs.symbols.get_mut(&second).unwrap().build.is_left_out = true;
    let changes = diff_schematics(&base, &theirs);
    let changes: Vec<String> = changes.iter().map(ToString::to_string).collect();
    assert_eq!(
        changes,
        [
            "~ symbol R1: variants Pro: value 10k -> Pro: value 33k",
            "~ symbol R2: fitted none -> no",
        ]
    );

    let merged = merge_schematics(&base, &ours, &theirs);
    assert!(merged.conflicts.is_empty());
    let built = &merged.design.symbols[&first].build.variants;
    assert_eq!(
        (&built["Lite"], &built["Pro"]),
        (&value("22k"), &value("33k"))
    );
    assert!(merged.design.symbols[&second].build.is_left_out);

    build(&mut ours, first, "Pro", fitted(false));
    let merged = merge_schematics(&base, &ours, &theirs);
    let message = "symbol R1: variant Pro is not fitted in ours and value 33k in theirs, \
                   was value 10k";
    assert_eq!(merged.conflicts[0].message, message);
}

#[test]
fn a_symbol_keeps_its_variants_when_it_is_replaced() {
    let (mut design, [first, _]) = design();
    let old = symbol(&mut design, first).clone();
    let moved = PlacedSymbol {
        turn: 90_000,
        ..old
    };
    let command = Command::Replace(first, Object::Symbol(moved));
    assert_eq!(command.name(&design.project), "Rotate symbol R1");
    command.apply(&mut design.project).unwrap();
    assert_eq!(bought(&design, Some("Pro")), ["R1 10k", "R2 2k"]);
}

#[test]
fn the_list_of_simulations_can_be_undone_and_merged() {
    let (mut design, _) = design();
    let old = design.project.clone();
    let simulation = |name: &str| Simulation {
        name: name.into(),
        ..Simulation::default()
    };
    let command = Command::SetSimulations(vec![simulation("Rest")]);
    assert_eq!(command.name(&design.project), "Change the simulations");
    let back = command.apply(&mut design.project).unwrap();
    assert_eq!(design.project.schematic.simulations, [simulation("Rest")]);
    assert_eq!(Command::between(&design.project, &old), [back]);

    let (base, ours) = (&old.schematic, &design.project.schematic);
    let merged = merge_schematics(base, ours, base);
    assert!(merged.conflicts.is_empty());
    assert_eq!(merged.design.simulations, ours.simulations);
    let mut theirs = base.clone();
    theirs.simulations = vec![simulation("Step")];
    assert_eq!(merge_schematics(base, ours, &theirs).conflicts.len(), 1);
}

#[test]
fn what_a_symbol_is_in_a_simulation_is_told_and_merged() {
    let (base, [first, _]) = design();
    let base = base.project.schematic;
    let with = |role| {
        let mut schematic = base.clone();
        schematic.symbols.get_mut(&first).unwrap().spice.role = role;
        schematic
    };
    let ours = with(Role::Nothing);
    let changes = diff_schematics(&base, &ours);
    assert_eq!(
        changes[0].to_string(),
        "~ symbol R1: simulation none -> nothing"
    );
    let merged = merge_schematics(&base, &base, &ours);
    assert_eq!(merged.design, ours);
    let theirs = with(Role::Model("LDR".into()));
    let merged = merge_schematics(&base, &ours, &theirs);
    assert_eq!(
        merged.conflicts[0].message,
        "symbol R1: simulation is nothing in ours and model LDR in theirs, was none"
    );
}
