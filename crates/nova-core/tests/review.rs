//! Leaving out what is fine as it is, and saying how bad the rest is.

use nova_core::{
    Command, Exception, FIRST_SHEET, FindingKind, History, Id, Label, LabelKind, Level, Object,
    Part, PlacedSymbol, Point, Project, diff_boards, diff_schematics, erc, erc_exception,
    merge_schematics, names_on, review_design, review_erc,
};

fn id(number: u128) -> Id {
    Id::from_u128(number)
}

fn symbol(reference: &str) -> PlacedSymbol {
    PlacedSymbol {
        sheet: FIRST_SHEET,
        lib: Some("none/X".into()),
        unit: None,
        reference: reference.into(),
        value: String::new(),
        footprint: None,
        fields: Default::default(),
        at: Point::default(),
        turn: 0,
        flip: false,
        build: Default::default(),
        spice: Default::default(),
        swaps: Default::default(),
    }
}

/// `R1` and `R10`, which no library has, and a label that joins nothing.
fn project() -> Project {
    let mut project = Project::default();
    let schematic = &mut project.schematic;
    schematic.symbols.insert(id(1), symbol("R1"));
    schematic.symbols.insert(id(2), symbol("R10"));
    let label = Label {
        sheet: FIRST_SHEET,
        name: "SDA".into(),
        kind: LabelKind::Signal,
        at: Point::default(),
    };
    schematic.labels.insert(id(3), label);
    project
}

/// Says that what is found about an object is fine.
fn accept(project: &mut Project, about: u128, as_id: u128) {
    let findings = erc(project);
    let finding = findings.iter().find(|it| it.ids == [id(about)]);
    let exception = erc_exception(project, finding.expect("a finding"), "Bought later");
    project.schematic.exceptions.insert(id(as_id), exception);
}

fn open(project: &Project) -> Vec<(Level, String)> {
    let open = review_erc(project).open.into_iter();
    open.map(|(level, finding)| (level, finding.message))
        .collect()
}

#[test]
fn errors_come_before_warnings() {
    let project = project();
    let levels: Vec<Level> = open(&project).into_iter().map(|(level, _)| level).collect();
    assert_eq!(levels, [Level::Error, Level::Error, Level::Warning]);
    assert_eq!(review_erc(&project).errors().count(), 2);
}

#[test]
fn what_is_fine_is_not_open() {
    let mut project = project();
    accept(&mut project, 1, 100);
    let review = review_erc(&project);
    assert_eq!(review.accepted.len(), 1);
    assert_eq!(review.accepted[0].0, id(100));
    assert!(review.accepted[0].1.message.starts_with("R1:"));
    assert!(review.unused.is_empty());
    let left = open(&project);
    assert_eq!(left.len(), 2);
    assert!(left[0].1.starts_with("R10:"), "{left:?}");
    // The check itself still finds everything.
    assert_eq!(erc(&project).len(), 3);
}

#[test]
fn an_exception_stays_when_parts_get_other_numbers() {
    let mut project = project();
    accept(&mut project, 1, 100);
    assert_eq!(
        project.schematic.exceptions[&id(100)].says,
        "{1}: no symbol \"none/X\" in the libraries"
    );
    let symbols = &mut project.schematic.symbols;
    symbols.get_mut(&id(1)).unwrap().reference = "R7".into();
    assert_eq!(review_erc(&project).accepted.len(), 1);

    // If it is about something else, it has to be looked at again.
    let symbols = &mut project.schematic.symbols;
    symbols.get_mut(&id(1)).unwrap().lib = Some("none/Y".into());
    let review = review_erc(&project);
    assert_eq!((review.open.len(), review.accepted.len()), (3, 0));
    let says = "R7: no symbol \"none/X\" in the libraries";
    assert_eq!(review.unused, [(id(100), says.to_string())]);
    // What was deleted has no name any more.
    project.schematic.symbols.remove(&id(1));
    assert!(review_erc(&project).unused[0].1.starts_with("?: "));
}

#[test]
fn an_exception_is_for_one_finding() {
    let mut project = project();
    accept(&mut project, 1, 100);
    accept(&mut project, 1, 101);
    let review = review_erc(&project);
    assert_eq!(review.accepted[0].0, id(100));
    let unused: Vec<Id> = review.unused.iter().map(|(id, _)| *id).collect();
    assert_eq!(unused, [id(101)]);
}

#[test]
fn names_are_whole_words_in_a_message() {
    let mut project = Project::default();
    let part = |reference: &str| Part {
        reference: reference.into(),
        ..Part::default()
    };
    let parts = &mut project.board.parts;
    parts.insert(id(1), part("U1"));
    parts.insert(id(2), part("U1_A"));
    let finding = nova_core::Finding {
        kind: FindingKind::DuplicateReference,
        ids: vec![id(2), id(1)],
        message: "U1.2 (VU1, U12) and U1_A.3 (/U1/X)".into(),
    };
    let names = names_on(&project.board);
    let exception = Exception::new(&finding, "", &names);
    assert_eq!(exception.says, "{1}.2 (VU1, U12) and {2}.3 (/{1}/X)");
    assert_eq!(exception.text(&names), finding.message);
}

#[test]
fn a_name_with_a_number_in_braces_stays_as_it_is() {
    let names = |id: Id| (id.as_u128() == 1).then_some("{2}{x}{");
    let exception = Exception {
        about: [id(1), id(2)].into(),
        says: "{1} and {2}, {3}, {0}, {1, {{1}} {".into(),
        ..Exception::default()
    };
    let text = "{2}{x}{ and ?, {3}, {0}, {1, {{2}{x}{} {";
    assert_eq!(exception.text(names), text);
}

#[test]
fn it_can_be_said_how_bad_something_is() {
    let mut project = project();
    accept(&mut project, 3, 100);
    let kind = |kind: FindingKind| kind.name().to_string();
    let levels = &mut project.schematic.levels;
    levels.insert(kind(FindingKind::LabelConnectsNothing), None);
    levels.insert(
        kind(FindingKind::MissingLibrarySymbol),
        Some(Level::Warning),
    );
    let review = review_erc(&project);
    let levels: Vec<Level> = review.open.iter().map(|(level, _)| *level).collect();
    assert_eq!(levels, [Level::Warning, Level::Warning]);
    // The exception is needed again when the rule is.
    assert!(review.accepted.is_empty() && review.unused.is_empty());
}

#[test]
fn the_design_is_looked_at_with_what_both_sides_say() {
    let mut project = project();
    accept(&mut project, 1, 100);
    let part = Part {
        reference: "R1".into(),
        footprint: Some("none".into()),
        ..Part::default()
    };
    project.board.parts.insert(id(10), part);
    let missing = FindingKind::MissingFootprint.name().to_string();
    project.board.rules.levels.insert(missing, None);
    let review = review_design(&project);
    let open: Vec<&str> = (review.open.iter())
        .map(|(_, finding)| &*finding.message)
        .collect();
    assert_eq!(open, ["R10: no symbol \"none/X\" in the libraries"]);
    assert_eq!(review.accepted.len(), 1);
}

#[test]
fn exceptions_and_severities_are_steps() {
    let before = project();
    let mut after = before.clone();
    accept(&mut after, 1, 100);
    let exception = after.schematic.exceptions[&id(100)].clone();
    after.board.exceptions.insert(id(101), exception);
    after.schematic.levels.insert("bus-mismatch".into(), None);
    let commands = Command::between(&before, &after);
    assert_eq!(commands.len(), 3);
    assert!(matches!(
        commands[0],
        Command::Add(_, Object::ErcException(_))
    ));
    assert_eq!(
        commands[0].name(&before),
        "Add exception to missing-library-symbol"
    );

    let (mut project, mut history) = (before.clone(), History::default());
    (history.execute_group(&mut project, "Accept", commands)).unwrap();
    assert_eq!(project, after);
    history.undo(&mut project).unwrap();
    assert_eq!(project, before);

    // They are kept in the file of the first sheet.
    let changed = before.schematic.sheets_changed(&after.schematic);
    assert_eq!(changed, [FIRST_SHEET].into());
}

#[test]
fn exceptions_are_compared_and_merged() {
    let base = project();
    let (mut ours, mut theirs) = (base.clone(), base.clone());
    accept(&mut ours, 1, 100);
    accept(&mut theirs, 2, 101);
    theirs.schematic.levels.insert("bus-mismatch".into(), None);
    let changes = diff_schematics(&base.schematic, &theirs.schematic);
    let lines: Vec<String> = changes.iter().map(ToString::to_string).collect();
    assert_eq!(
        lines[0],
        "~ electrical rules: severities none -> bus-mismatch off"
    );
    assert!(lines[1].starts_with("+ exception to missing-library-symbol: about 0000"));
    assert!(lines[1].ends_with("note Bought later"), "{}", lines[1]);

    let merged = merge_schematics(&base.schematic, &ours.schematic, &theirs.schematic);
    assert_eq!(merged.conflicts, []);
    assert_eq!(merged.design.exceptions.len(), 2);
    assert_eq!(merged.design.levels, theirs.schematic.levels);

    let mut board = base.board.clone();
    board
        .rules
        .levels
        .insert("print".into(), Some(Level::Error));
    let changes = diff_boards(&base.board, &board);
    assert_eq!(
        changes[0].to_string(),
        "~ board: severities none -> print error"
    );
}
