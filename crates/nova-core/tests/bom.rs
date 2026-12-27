//! What is known about parts, and the list of those to buy.

mod common;

use common::Design;
use nova_core::{
    BomColumn, BomLayout, Command, Entry, Fields, Id, MAKER, Order, PART_NUMBER, PartBook,
    PlacedSymbol, Variation, bom, bom_as, diff_schematics, merge_schematics,
};

fn fields<const N: usize>(fields: [(&str, &str); N]) -> Fields {
    let fields = fields.into_iter();
    fields
        .map(|(name, text)| (name.to_string(), text.to_string()))
        .collect()
}

fn names<const N: usize>(names: [&str; N]) -> Vec<String> {
    names.map(str::to_string).to_vec()
}

fn symbol(design: &mut Design, id: Id) -> &mut PlacedSymbol {
    design.project.schematic.symbols.get_mut(&id).unwrap()
}

/// `R1` to `R3` of 1k, of which the library says that they are from `Acme`, and
/// the design that the last one is from `Other`.
fn design() -> (Design, [Id; 3]) {
    let mut design = Design::new();
    let ids = ["R1", "R2", "R3"].map(|name| design.resistor(name, (0, 0)));
    for id in ids {
        symbol(&mut design, id).value = "1k".into();
    }
    symbol(&mut design, ids[2]).fields = fields([(MAKER, "Other"), ("Tolerance", "1%")]);
    let Entry::Symbol(info) = &mut design.project.libraries.symbols[0].entries[0] else {
        panic!("there is a symbol");
    };
    info.footprint = Some("R_0603".into());
    info.order = Some(Order {
        maker: "Acme".into(),
        code: "A1".into(),
    });
    (design, ids)
}

/// The lines as `References: cells`.
fn lines(design: &Design, group_by: &[String], columns: &[&str]) -> Vec<String> {
    let lines = bom_as(&design.project, group_by).into_iter();
    let written = lines.map(|line| {
        let cells: Vec<_> = columns.iter().map(|name| line.cell(name)).collect();
        format!("{}: {}", line.references.join(" "), cells.join(" | "))
    });
    written.collect()
}

#[test]
fn the_design_knows_better_than_the_library() {
    let (mut design, [first, _, last]) = design();
    let libraries = design.project.libraries.clone();
    let mut parts = PartBook::new(&libraries);
    let of_library = fields([(MAKER, "Acme"), (PART_NUMBER, "A1")]);
    assert_eq!(parts.fields(symbol(&mut design, first)), of_library);
    assert_eq!(parts.library_fields(symbol(&mut design, last)), of_library);
    let known = fields([(MAKER, "Other"), (PART_NUMBER, "A1"), ("Tolerance", "1%")]);
    assert_eq!(parts.fields(symbol(&mut design, last)), known);

    // An empty text says that there is nothing.
    symbol(&mut design, first).fields = fields([(MAKER, "")]);
    let known = parts.fields(symbol(&mut design, first));
    assert_eq!(known, fields([(PART_NUMBER, "A1")]));
    symbol(&mut design, first).lib = None;
    assert!(parts.fields(symbol(&mut design, first)).is_empty());
}

#[test]
fn parts_of_another_maker_have_a_line_of_their_own() {
    let (design, _) = design();
    let columns = ["Quantity", "Value", "Footprint", MAKER, "Tolerance", "None"];
    assert_eq!(
        lines(&design, &BomLayout::default().group_by, &columns),
        [
            "R1 R2: 2 | 1k | R_0603 | Acme |  | ",
            "R3: 1 | 1k | R_0603 | Other | 1% | ",
        ]
    );
    let usual = bom(&design.project);
    let default = BomLayout::default();
    assert_eq!(usual, bom_as(&design.project, &default.group_by));
}

#[test]
fn lines_are_made_by_what_is_asked_for() {
    let (mut design, [first, ..]) = design();
    symbol(&mut design, first).value = "2k".into();
    let columns = ["Value", MAKER];
    // Where parts are not the same, all of it is told.
    assert_eq!(
        lines(&design, &names(["Footprint"]), &columns),
        ["R1 R2 R3: 2k, 1k | Acme, Other"]
    );
    assert_eq!(
        lines(&design, &names(["Tolerance"]), &columns),
        ["R1 R2: 2k, 1k | Acme", "R3: 1k | Other"]
    );
    let each = ["R1: 2k | Acme", "R2: 1k | Acme", "R3: 1k | Other"];
    assert_eq!(lines(&design, &[], &columns), each);
    assert_eq!(
        lines(&design, &names(["References", "Value"]), &columns),
        each
    );

    design.project.schematic.bom.group_by = names(["Value"]);
    let found = bom(&design.project);
    let references: Vec<_> = found.iter().map(|line| line.references.join(" ")).collect();
    assert_eq!(references, ["R1", "R2 R3"]);
}

#[test]
fn a_part_that_is_another_one_in_a_variant_is_not_ordered_as_this_one() {
    let (mut design, [.., last]) = design();
    let own = symbol(&mut design, last).fields.clone();
    let of = |design: &Design, variant| {
        let project = design.project.in_variant(variant).into_owned();
        project.schematic.symbols[&last].fields.clone()
    };
    let other = |value: &str, more| Variation {
        value: Some(value.into()),
        fields: more,
        ..Variation::default()
    };
    let build = &mut symbol(&mut design, last).build;
    build.set("Same", other("1k", Fields::new()));
    build.set("Other", other("2k", Fields::new()));
    build.set("Known", other("2k", fields([(PART_NUMBER, "O2")])));
    build.set(
        "Better",
        Variation {
            fields: fields([("Tolerance", "0.1%")]),
            ..Variation::default()
        },
    );
    build.set(
        "Library",
        Variation {
            lib: Some("basic/S".into()),
            ..Variation::default()
        },
    );
    assert_eq!(of(&design, None), own);
    assert_eq!(of(&design, Some("Same")), own);
    assert_eq!(of(&design, Some("Other")), Fields::new());
    assert_eq!(of(&design, Some("Known")), fields([(PART_NUMBER, "O2")]));
    assert_eq!(of(&design, Some("Library")), Fields::new());
    let better = fields([(MAKER, "Other"), ("Tolerance", "0.1%")]);
    assert_eq!(of(&design, Some("Better")), better);
}

#[test]
fn each_field_is_compared_and_merged() {
    let (mut design, [first, _, last]) = design();
    let base = design.project.schematic.clone();
    symbol(&mut design, last).fields = fields([(MAKER, "Other"), ("Tolerance", "5%")]);
    let ours = design.project.schematic.clone();
    let changes = diff_schematics(&base, &ours);
    assert_eq!(changes.len(), 1);
    let property = &changes[0].properties[0];
    assert_eq!(property.name, "fields");
    let new = property.new.as_deref();
    assert_eq!(new, Some("Manufacturer: Other, Tolerance: 5%"));

    let mut theirs = base.clone();
    let their = theirs.symbols.get_mut(&last).unwrap();
    their.fields = fields([("Tolerance", "1%"), ("Stock", "7")]);
    let other = theirs.symbols.get_mut(&first).unwrap();
    other.fields = fields([(MAKER, "New")]);
    let merged = merge_schematics(&base, &ours, &theirs);
    assert_eq!(merged.conflicts, []);
    let symbols = &merged.design.symbols;
    assert_eq!(symbols[&first].fields, fields([(MAKER, "New")]));
    assert_eq!(
        symbols[&last].fields,
        fields([("Stock", "7"), ("Tolerance", "5%")])
    );

    let their = theirs.symbols.get_mut(&last).unwrap();
    their.fields.insert("Tolerance".into(), "2%".into());
    let merged = merge_schematics(&base, &ours, &theirs);
    assert_eq!(merged.conflicts.len(), 1);
    let message = &merged.conflicts[0].message;
    assert!(message.contains("field Tolerance"), "{message}");
}

#[test]
fn the_layout_can_be_undone_compared_and_merged() {
    let (mut design, _) = design();
    let base = design.project.schematic.clone();
    let layout = BomLayout {
        columns: vec![
            BomColumn::new("References"),
            BomColumn {
                name: PART_NUMBER.into(),
                title: "MPN".into(),
            },
        ],
        group_by: Vec::new(),
    };
    let command = Command::SetBom(layout.clone());
    assert_eq!(
        command.name(&design.project),
        "Change the bill of materials"
    );
    let undo = command.apply(&mut design.project).unwrap();
    let ours = design.project.schematic.clone();
    assert_eq!(ours.bom, layout);

    let changes = diff_schematics(&base, &ours);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].name, "bill of materials");
    let new: Vec<_> = (changes[0].properties.iter())
        .map(|property| property.new.as_deref())
        .collect();
    assert_eq!(new, [Some("References, Part number as MPN"), None]);

    assert_eq!(merge_schematics(&base, &ours, &base).design.bom, layout);
    let mut theirs = base.clone();
    theirs.bom.columns.pop();
    let merged = merge_schematics(&base, &ours, &theirs);
    assert_eq!(merged.design.bom, layout);
    assert_eq!(merged.conflicts.len(), 1);

    undo.apply(&mut design.project).unwrap();
    assert_eq!(design.project.schematic, base);
}
