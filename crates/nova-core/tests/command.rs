use nova_core::{
    Command, CommandError, Contour, Drawing, History, Hole, Id, Ink, InkShape, Keepout, Object,
    Part, PlacedSymbol, Plane, Point, Project, Rules, Side, Size, Track, Via, Wire, Zone,
};

fn id(number: u128) -> Id {
    Id::from_u128(number)
}

fn at(x: i64, y: i64) -> Point {
    Point { x, y }
}

fn resistor(reference: &str) -> PlacedSymbol {
    PlacedSymbol {
        sheet: Id::nil(),
        flip: false,
        footprint: None,
        fields: Default::default(),
        lib: None,
        unit: None,
        reference: reference.into(),
        value: "1k".into(),
        at: at(0, 0),
        turn: 0,
        build: Default::default(),
        spice: Default::default(),
        swaps: Default::default(),
    }
}

fn add_symbol(number: u128, reference: &str) -> Command {
    Command::Add(id(number), Object::Symbol(resistor(reference)))
}

fn change_symbol(
    project: &Project,
    number: u128,
    change: impl FnOnce(&mut PlacedSymbol),
) -> Command {
    let mut symbol = project.schematic.symbols[&id(number)].clone();
    change(&mut symbol);
    Command::Replace(id(number), Object::Symbol(symbol))
}

fn wire() -> Object {
    Object::Wire(Wire {
        sheet: Id::nil(),
        from: at(0, 0),
        to: at(1, 0),
    })
}

fn hole(size: i64) -> Hole {
    Hole {
        drill: Size {
            width: size,
            height: size,
        },
        ..Hole::default()
    }
}

fn line() -> Drawing {
    let (from, to) = (at(0, 0), at(1, 0));
    Drawing {
        plane: Plane::Ink(Side::Top),
        net: None,
        ink: Ink {
            shape: InkShape::Line { from, to },
            width: 1,
        },
    }
}

fn names<'a>(names: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    names.collect()
}

/// Three steps: add R1, add R2, move R1.
fn three_steps() -> (Project, History) {
    let mut project = Project::default();
    let mut history = History::default();
    history.execute(&mut project, add_symbol(1, "R1")).unwrap();
    history.execute(&mut project, add_symbol(2, "R2")).unwrap();
    let step = change_symbol(&project, 1, |symbol| symbol.at = at(5, 0));
    history.execute(&mut project, step).unwrap();
    (project, history)
}

#[test]
fn a_command_returns_the_command_that_takes_it_back() {
    let part = Part {
        reference: "R1".into(),
        ..Part::default()
    };
    let track = Track {
        to: at(1, 0),
        width: 1,
        ..Track::default()
    };
    let outline = Contour::rectangle(at(0, 0), at(9, 9));
    let commands = [
        add_symbol(1, "R1"),
        Command::Add(id(2), wire()),
        Command::Add(id(3), Object::Part(part.clone())),
        Command::Add(id(4), Object::Track(track)),
        Command::Replace(
            id(3),
            Object::Part(Part {
                turn: 90_000,
                ..part
            }),
        ),
        Command::Remove(id(2)),
        Command::SetOutline(Some(outline.clone())),
        Command::SetLayers(4),
        Command::SetRules(Rules::default()),
        Command::Add(id(5), Object::Via(Via::default())),
        Command::Add(id(6), Object::Zone(Zone::default())),
        Command::Add(id(7), Object::Keepout(Keepout::default())),
        Command::Add(id(8), Object::Hole(hole(3))),
        Command::Add(id(9), Object::Cut(outline.clone())),
        Command::Add(id(10), Object::Drawing(line())),
        Command::Replace(id(8), Object::Hole(hole(4))),
        Command::Remove(id(9)),
    ];

    let mut project = Project::default();
    let mut before = Vec::new();
    let mut inverses = Vec::new();
    for command in commands {
        before.push(project.clone());
        inverses.push(command.apply(&mut project).unwrap());
    }
    let board = &project.board;
    assert_eq!((&board.outline, board.layers), (&Some(outline), 4));
    assert_eq!((board.vias.len(), board.zones.len()), (1, 1));
    assert_eq!((board.keepouts.len(), board.drawings.len()), (1, 1));
    assert_eq!((board.holes[&id(8)], board.cuts.len()), (hole(4), 0));
    assert_eq!(project.board.parts[&id(3)].turn, 90_000);
    assert!(project.schematic.wires.is_empty());

    while let Some(inverse) = inverses.pop() {
        inverse.apply(&mut project).unwrap();
        assert_eq!(project, before.pop().unwrap());
    }
}

#[test]
fn a_bad_command_changes_nothing() {
    let (mut project, mut history) = three_steps();
    let before = project.clone();
    let cases = [
        (
            Command::Add(id(1), wire()),
            CommandError::DuplicateId(id(1)),
        ),
        (Command::Remove(id(9)), CommandError::NotFound(id(9))),
        (
            Command::Replace(id(9), wire()),
            CommandError::NotFound(id(9)),
        ),
        (
            Command::Replace(id(1), wire()),
            CommandError::KindMismatch(id(1)),
        ),
    ];
    for (command, error) in cases {
        assert_eq!(history.execute(&mut project, command), Err(error));
        assert_eq!(project, before);
        assert_eq!(history.position(), 3);
    }
}

#[test]
fn every_step_gets_a_short_name() {
    let mut project = Project::default();
    let mut history = History::default();
    let mut run = |project: &mut Project, command: Command| {
        history.execute(project, command).unwrap();
        history.undo_names().next().unwrap().to_string()
    };

    assert_eq!(run(&mut project, add_symbol(1, "R1")), "Add symbol R1");
    let step = change_symbol(&project, 1, |symbol| symbol.at = at(1, 1));
    assert_eq!(run(&mut project, step), "Move symbol R1");
    let step = change_symbol(&project, 1, |symbol| symbol.turn = 90_000);
    assert_eq!(run(&mut project, step), "Rotate symbol R1");
    let step = change_symbol(&project, 1, |symbol| symbol.value = "2k".into());
    assert_eq!(run(&mut project, step), "Change value of R1");
    let step = change_symbol(&project, 1, |symbol| symbol.reference = "R7".into());
    assert_eq!(run(&mut project, step), "Rename R1 to R7");
    let step = change_symbol(&project, 1, |symbol| {
        symbol.value = "3k".into();
        symbol.turn = 0;
    });
    assert_eq!(run(&mut project, step), "Edit symbol R7");
    assert_eq!(
        run(&mut project, Command::Remove(id(1))),
        "Delete symbol R7"
    );

    assert_eq!(run(&mut project, Command::Add(id(2), wire())), "Add wire");
    let outline = |size| Some(Contour::rectangle(at(0, 0), at(size, size)));
    let track = |to, width| {
        Object::Track(Track {
            to: at(to, 0),
            width,
            ..Track::default()
        })
    };
    let via = |x, size| {
        Object::Via(Via {
            at: at(x, 0),
            size,
            ..Via::default()
        })
    };
    let mut rules = Rules::default();
    rules.limits.width = 1;
    for (command, name) in [
        (Command::SetOutline(outline(9)), "Add outline"),
        (Command::SetOutline(outline(8)), "Change outline"),
        (Command::SetOutline(None), "Delete outline"),
        (Command::SetLayers(4), "Change the board to 4 layers"),
        (Command::SetRules(rules), "Change the rules of the board"),
        (Command::Add(id(3), track(1, 1)), "Add track"),
        (Command::Replace(id(3), track(2, 1)), "Move track"),
        (Command::Replace(id(3), track(2, 2)), "Change track width"),
        (Command::Add(id(4), via(0, 5)), "Add via"),
        (Command::Replace(id(4), via(1, 5)), "Move via"),
        (Command::Replace(id(4), via(1, 6)), "Edit via"),
        (Command::Add(id(5), Object::Hole(hole(3))), "Add hole"),
        (Command::Replace(id(5), Object::Hole(hole(4))), "Edit hole"),
        (Command::Add(id(6), Object::Drawing(line())), "Add drawing"),
        (Command::Remove(id(6)), "Delete drawing"),
    ] {
        assert_eq!(run(&mut project, command), name);
    }
}

#[test]
fn undo_and_redo_list_the_names_nearest_first() {
    let (mut project, mut history) = three_steps();
    let all = ["Move symbol R1", "Add symbol R2", "Add symbol R1"];
    assert_eq!(names(history.undo_names()), all);
    assert!(names(history.redo_names()).is_empty());

    assert_eq!(history.undo(&mut project), Ok(true));
    assert_eq!(history.undo(&mut project), Ok(true));
    assert_eq!(names(history.undo_names()), ["Add symbol R1"]);
    assert_eq!(
        names(history.redo_names()),
        ["Add symbol R2", "Move symbol R1"]
    );

    assert_eq!(history.redo(&mut project), Ok(true));
    assert_eq!(names(history.redo_names()), ["Move symbol R1"]);
}

#[test]
fn going_to_a_checkpoint_gives_the_design_of_that_time() {
    let mut project = Project::default();
    let mut history = History::default();
    let mut seen = vec![project.clone()];
    for number in 1..=4 {
        let command = add_symbol(number, "R1");
        history.execute(&mut project, command).unwrap();
        seen.push(project.clone());
    }

    // Back, forward, to both ends, and staying.
    for position in [1, 3, 0, 4, 2, 2] {
        history.go_to(&mut project, position).unwrap();
        assert_eq!(history.position(), position);
        assert_eq!(project, seen[position]);
    }
    assert_eq!(history.len(), 4);

    // Past the end means the end.
    history.go_to(&mut project, 100).unwrap();
    assert_eq!(history.position(), 4);
}

#[test]
fn undo_and_redo_say_when_there_is_nothing_left() {
    let mut project = Project::default();
    let mut history = History::default();
    assert_eq!(history.undo(&mut project), Ok(false));
    assert_eq!(history.redo(&mut project), Ok(false));
    assert!(history.is_empty());
}

#[test]
fn a_new_step_drops_what_was_undone() {
    let (mut project, mut history) = three_steps();
    history.go_to(&mut project, 1).unwrap();
    history.execute(&mut project, add_symbol(3, "R3")).unwrap();
    assert_eq!(
        names(history.undo_names()),
        ["Add symbol R3", "Add symbol R1"]
    );
    assert!(names(history.redo_names()).is_empty());
    assert_eq!(history.len(), 2);
}

#[test]
fn a_group_is_one_step() {
    let (mut project, mut history) = three_steps();
    let before = project.clone();
    let delete = vec![Command::Remove(id(1)), Command::Remove(id(2))];
    history
        .execute_group(&mut project, "Delete 2 symbols", delete)
        .unwrap();
    assert!(project.schematic.symbols.is_empty());
    assert_eq!(history.undo_names().next(), Some("Delete 2 symbols"));
    assert_eq!(history.position(), 4);

    history.undo(&mut project).unwrap();
    assert_eq!(project, before);
}

#[test]
fn a_group_with_a_bad_command_changes_nothing() {
    let (mut project, mut history) = three_steps();
    let before = project.clone();
    let commands = vec![Command::Remove(id(1)), Command::Remove(id(9))];
    let result = history.execute_group(&mut project, "Delete", commands);
    assert_eq!(result, Err(CommandError::NotFound(id(9))));
    assert_eq!(project, before);
    assert_eq!(history.position(), 3);
}

#[test]
fn a_command_that_changes_nothing_is_not_a_step() {
    let (mut project, mut history) = three_steps();
    history.undo(&mut project).unwrap();

    // Such as a click on a symbol without dragging it.
    let same = change_symbol(&project, 1, |_| {});
    history.execute(&mut project, same).unwrap();
    history
        .execute_group(&mut project, "Nothing", vec![Command::SetOutline(None)])
        .unwrap();

    assert_eq!(history.position(), 2);
    assert_eq!(names(history.redo_names()), ["Move symbol R1"]);
}

#[test]
fn knows_whether_the_design_differs_from_the_saved_one() {
    let (mut project, mut history) = three_steps();
    assert!(history.is_changed());
    history.mark_saved();
    assert!(!history.is_changed());

    history.undo(&mut project).unwrap();
    assert!(history.is_changed());
    history.redo(&mut project).unwrap();
    assert!(!history.is_changed());

    // The saved design cannot be reached after another step replaces it, even
    // at the same position.
    history.undo(&mut project).unwrap();
    history.execute(&mut project, add_symbol(3, "R3")).unwrap();
    assert_eq!(history.position(), 3);
    assert!(history.is_changed());
}

#[test]
fn a_history_of_an_opened_design_starts_unchanged() {
    assert!(!History::default().is_changed());
}

#[test]
fn a_failed_undo_keeps_the_step() {
    let (mut project, mut history) = three_steps();
    // Changed behind the back of the history.
    project.schematic.symbols.clear();
    assert_eq!(
        history.undo(&mut project),
        Err(CommandError::NotFound(id(1)))
    );
    assert_eq!(history.position(), 3);
}

#[test]
fn one_design_becomes_another_by_the_commands_between_them() {
    let (from, _) = three_steps();
    let mut to = from.clone();
    for command in [
        Command::Remove(id(1)),
        // The ID is taken by something else then.
        Command::Add(id(1), wire()),
        change_symbol(&from, 2, |symbol| symbol.value = "2k".into()),
        add_symbol(3, "R3"),
        Command::Add(id(4), Object::Hole(hole(3))),
        Command::SetLayers(4),
        Command::SetOutline(Some(Contour::rectangle(at(0, 0), at(9, 9)))),
    ] {
        command.apply(&mut to).unwrap();
    }
    for (from, to) in [(&from, &to), (&to, &from)] {
        let mut project = from.clone();
        let commands = Command::between(from, to);
        assert_eq!(commands.len(), 7);
        for command in commands {
            command.apply(&mut project).unwrap();
        }
        assert_eq!(project, *to);
    }
    assert!(Command::between(&from, &from).is_empty());
}
