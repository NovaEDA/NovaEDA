use nova_core::{
    Alike, Arrangement, Command, Footprint, Id, LabelKind, Point, Project, Shape, SymbolLibrary,
    nets,
};
use nova_parser::parser::sym_parser::parse_sym_str;
use nova_schematic::{DEFAULT_SYMBOLS, Editor, GRID, Tool, snap};

const R: &str = "std/Passive/R";

/// A point so many grid steps right of and below the origin.
fn g(x: i64, y: i64) -> Point {
    Point {
        x: x * GRID,
        y: y * GRID,
    }
}

fn editor() -> Editor {
    let mut project = Project::default();
    let symbols = parse_sym_str(DEFAULT_SYMBOLS).unwrap();
    project.libraries.symbols.push(symbols);
    Editor::new(project)
}

fn place(editor: &mut Editor, at: Point) -> Id {
    editor.place_symbol(R, at, 0, false).unwrap()
}

fn reference(editor: &Editor, id: Id) -> String {
    editor.project().schematic.symbols[&id].reference.clone()
}

fn wires(editor: &Editor) -> Vec<(Point, Point)> {
    let wires = editor.project().schematic.wires.values();
    let mut ends: Vec<_> = wires.map(|wire| (wire.from, wire.to)).collect();
    ends.sort_by_key(|(a, b)| (a.x, a.y, b.x, b.y));
    ends
}

/// The pins of each net of two or more, such as `R1.2 R2.1`.
fn connected(editor: &Editor) -> Vec<String> {
    let project = editor.project();
    (nets(project).iter())
        .filter(|net| net.pins.len() > 1)
        .map(|net| {
            let pins = net.pins.iter().map(|pin| {
                let reference = &project.schematic.symbols[&pin.symbol].reference;
                format!("{reference}.{}", pin.number)
            });
            pins.collect::<Vec<_>>().join(" ")
        })
        .collect()
}

fn last_step(editor: &Editor) -> String {
    editor.history().undo_names().next().unwrap().to_string()
}

#[test]
fn steps_on_the_board_are_in_the_same_history() {
    let mut editor = editor();
    let id = place(&mut editor, g(0, 0));
    editor.mark_saved();
    let revision = editor.revision();
    editor
        .execute("Set layers", vec![Command::SetLayers(4)])
        .unwrap();
    assert_eq!(editor.project().board.layers, 4);
    assert_eq!(last_step(&editor), "Set layers");
    assert!(editor.is_changed() && editor.revision() != revision);
    // One that does not fit is no step.
    let twice = vec![Command::Remove(id), Command::Remove(id)];
    assert!(editor.execute("Remove", twice).is_err());
    assert_eq!(last_step(&editor), "Set layers");
    editor.undo();
    assert_eq!(editor.project().board.layers, 2);
    assert!(!editor.is_changed());
}

#[test]
fn a_net_gets_a_class_of_the_board_in_one_step() {
    let mut editor = editor();
    editor.set_net_class("VCC", Some(" power ")).unwrap();
    assert_eq!(last_step(&editor), "Put the net VCC into the class power");
    let class = |editor: &Editor| {
        let rules = &editor.project().board.rules;
        rules.class_of("VCC").map(|class| class.name.clone())
    };
    assert_eq!(class(&editor).as_deref(), Some("power"));
    // The same once more is no step.
    editor.set_net_class("VCC", Some("power")).unwrap();
    assert_eq!(editor.history().undo_names().count(), 1);
    assert!(editor.set_net_class("VCC", Some(" ")).is_err());
    editor.set_net_class("VCC", None).unwrap();
    assert_eq!(last_step(&editor), "Take the net VCC out of its class");
    assert_eq!(class(&editor), None);
    editor.undo();
    editor.undo();
    assert!(editor.project().board.rules.classes.is_empty());
}

#[test]
fn all_that_is_alike_is_selected() {
    let mut editor = editor();
    let ids = [g(0, 0), g(0, 20), g(0, 40)].map(|at| place(&mut editor, at));
    editor.set_value(ids[0], "10k").unwrap();
    editor.set_value(ids[2], "10k").unwrap();
    editor.set_footprint(ids[0], Some("R_0603".into())).unwrap();
    editor.set_footprint(ids[1], Some("R_0603".into())).unwrap();
    editor.select([ids[0]]);
    editor.select_alike(Alike::Value);
    assert_eq!(*editor.selection(), [ids[0], ids[2]].into());
    editor.select([ids[0]]);
    editor.select_alike(Alike::Footprint);
    assert_eq!(*editor.selection(), [ids[0], ids[1]].into());

    // Two pieces of a wire, and one of another net.
    let near = GRID / 2;
    editor.set_tool(Tool::Wire { from: None });
    for at in [g(20, 0), g(25, 0), g(25, 5)] {
        editor.click(at, near, false).unwrap();
    }
    editor.set_tool(Tool::Wire { from: None });
    editor.click(g(20, 9), near, false).unwrap();
    editor.click(g(25, 9), near, false).unwrap();
    editor.set_tool(Tool::Select);
    editor.click(g(22, 0), near, false).unwrap();
    assert_eq!(editor.selection().len(), 1);
    editor.select_alike(Alike::Net);
    assert_eq!(editor.selection().len(), 2);
}

#[test]
fn a_changed_library_shows_on_the_sheet_and_is_no_step() {
    let mut editor = editor();
    let id = place(&mut editor, g(0, 0));
    editor.mark_saved();
    editor.select([id]);
    editor.highlight_at(g(0, 3), 0);
    let revision = editor.revision();

    let mut library = editor.project().libraries.symbols[0].clone();
    let mut symbol = library.get("Passive/R").unwrap().clone();
    for shape in &mut symbol.shapes {
        if let Shape::Pin(pin) = shape {
            pin.at.y *= 2;
        }
    }
    library.put("Passive", symbol).unwrap();
    editor.set_library(library);
    assert!(editor.is_connection(g(0, 6)) && !editor.is_connection(g(0, 3)));
    assert_ne!(editor.revision(), revision);
    assert!(editor.highlight().is_some() && editor.selection().contains(&id));
    assert!(!editor.is_changed());
    assert_eq!(editor.history().position(), 1);

    // One of another name is added.
    let mine = SymbolLibrary {
        name: "mine".into(),
        entries: Vec::new(),
    };
    editor.set_library(mine);
    assert_eq!(editor.project().libraries.symbols.len(), 2);
}

#[test]
fn a_changed_footprint_takes_the_place_of_the_one_of_its_name() {
    let mut editor = editor();
    let footprint = |about: &str| Footprint {
        name: "R_0603".into(),
        about: Some(about.into()),
        ..Footprint::default()
    };
    for about in ["first", "second"] {
        editor.set_library_footprint(footprint(about));
        let known = &editor.project().libraries.footprints;
        assert_eq!(known[..], [footprint(about)]);
    }
    assert!(!editor.is_changed());
}

#[test]
fn snaps_to_the_nearest_grid_point() {
    let point = Point {
        x: GRID + GRID / 3,
        y: -GRID - GRID * 2 / 3,
    };
    assert_eq!(snap(point, GRID), g(1, -2));
    assert_eq!(snap(point, 0), point);
}

#[test]
fn a_placed_symbol_is_numbered_and_one_undo_takes_it_away() {
    let mut editor = editor();
    let first = place(&mut editor, g(0, 0));
    let second = place(&mut editor, g(10, 0));
    assert_eq!(reference(&editor, first), "R1");
    assert_eq!(reference(&editor, second), "R2");
    assert_eq!(editor.project().schematic.symbols[&second].value, "R");
    assert_eq!(last_step(&editor), "Place R2");
    assert!(editor.undo());
    assert_eq!(editor.project().schematic.symbols.len(), 1);
    assert!(editor.redo());
    assert_eq!(editor.project().schematic.symbols.len(), 2);
    assert!(
        editor
            .place_symbol("std/No/Such", g(0, 0), 0, false)
            .is_err()
    );
}

#[test]
fn a_wire_between_points_that_are_not_in_line_turns_one_corner() {
    let mut editor = editor();
    editor.add_wire(g(0, 0), g(4, 3)).unwrap();
    assert_eq!(wires(&editor), [(g(0, 0), g(4, 0)), (g(4, 0), g(4, 3))]);
    assert_eq!(last_step(&editor), "Draw wire");
    editor.add_wire(g(7, 7), g(7, 7)).unwrap();
    assert_eq!(wires(&editor).len(), 2);
}

#[test]
fn picks_what_is_under_the_pointer() {
    let mut editor = editor();
    let resistor = place(&mut editor, g(0, 0));
    editor.add_wire(g(10, 0), g(20, 0)).unwrap();
    let wire = *editor.project().schematic.wires.keys().next().unwrap();
    let label = editor.add_label("A", LabelKind::Signal, g(15, 0)).unwrap();
    let near = GRID / 2;
    assert_eq!(editor.hit(g(0, 0), near), Some(resistor));
    assert_eq!(editor.hit(g(12, 0), near), Some(wire));
    assert_eq!(editor.hit(g(15, 0), near), Some(label));
    assert_eq!(editor.hit(g(40, 40), near), None);
}

#[test]
fn a_box_takes_what_is_inside_or_when_drawn_leftward_what_it_touches() {
    let mut editor = editor();
    let resistor = place(&mut editor, g(0, 0));
    editor.add_wire(g(3, 0), g(30, 0)).unwrap();
    assert_eq!(editor.hit_box(g(-8, -8), g(8, 8)), [resistor]);
    assert_eq!(editor.hit_box(g(8, 8), g(-8, -8)).len(), 2);
}

#[test]
fn moving_a_symbol_takes_the_wires_on_its_pins_along() {
    let mut editor = editor();
    // The pins are 3 grid steps above and below the middle.
    let first = place(&mut editor, g(0, 0));
    place(&mut editor, g(0, 20));
    editor.add_wire(g(0, 3), g(0, 17)).unwrap();
    assert_eq!(connected(&editor), ["R1.2 R2.1"]);

    editor.select([first]);
    editor.move_selection(g(5, -2)).unwrap();
    assert_eq!(connected(&editor), ["R1.2 R2.1"]);
    assert_eq!(last_step(&editor), "Move R1");
    // The wire stays level and upright, with a corner.
    assert_eq!(connected(&editor), ["R1.2 R2.1"]);
    let found = wires(&editor);
    assert_eq!(found.len(), 2);
    for (from, to) in found {
        assert!(from.x == to.x || from.y == to.y, "{from:?} {to:?}");
    }
    assert!(editor.undo());
    assert_eq!(wires(&editor), [(g(0, 3), g(0, 17))]);
}

#[test]
fn symbols_are_lined_up_and_their_wires_follow() {
    let mut editor = editor();
    let ids = [g(0, 0), g(10, 4), g(23, -3)].map(|at| place(&mut editor, at));
    editor.add_wire(g(0, 3), g(10, 7)).unwrap();
    editor.add_wire(g(10, 7), g(23, 0)).unwrap();
    // The name of one is longer, which does not count.
    editor.set_reference(ids[1], "R_with_a_long_name").unwrap();
    let before = connected(&editor);
    editor.select(ids);
    editor.arrange_selection(Arrangement::Top).unwrap();
    let places = |editor: &Editor| {
        let symbols = &editor.project().schematic.symbols;
        ids.map(|id| symbols[&id].at)
    };
    assert_eq!(places(&editor), [g(0, -3), g(10, -3), g(23, -3)]);
    assert_eq!(connected(&editor), before);
    assert_eq!(last_step(&editor), "Align 3 objects");

    editor.arrange_selection(Arrangement::Across).unwrap();
    // Half a step of the grid is no place for a pin.
    assert_eq!(places(&editor), [g(0, -3), g(12, -3), g(23, -3)]);
    assert_eq!(connected(&editor), before);
    let steps = editor.history().len();
    editor.arrange_selection(Arrangement::Middle).unwrap();
    assert_eq!(editor.history().len(), steps, "they are so already");
}

#[test]
fn turning_four_times_and_flipping_twice_change_nothing() {
    let mut editor = editor();
    let resistor = place(&mut editor, g(0, 0));
    editor.add_wire(g(0, 3), g(6, 3)).unwrap();
    editor.add_label("A", LabelKind::Signal, g(6, 3)).unwrap();
    editor.select_all();
    let before = editor.project().schematic.clone();
    for _ in 0..4 {
        editor.rotate_selection().unwrap();
    }
    assert_eq!(editor.project().schematic, before);
    editor.flip_selection().unwrap();
    assert_ne!(editor.project().schematic, before);
    assert!(editor.project().schematic.symbols[&resistor].flip);
    editor.flip_selection().unwrap();
    assert_eq!(editor.project().schematic, before);
}

#[test]
fn a_turned_group_stays_connected() {
    let mut editor = editor();
    place(&mut editor, g(0, 0));
    place(&mut editor, g(0, 20));
    editor.add_wire(g(0, 3), g(0, 17)).unwrap();
    editor.select_all();
    for _ in 0..3 {
        editor.rotate_selection().unwrap();
        assert_eq!(connected(&editor), ["R1.2 R2.1"]);
        editor.flip_selection().unwrap();
        assert_eq!(connected(&editor), ["R1.2 R2.1"]);
    }
}

#[test]
fn a_pasted_copy_gets_free_numbers() {
    let mut editor = editor();
    let first = place(&mut editor, g(0, 0));
    editor.add_wire(g(0, 3), g(4, 3)).unwrap();
    editor.select_all();
    assert!(editor.copy());
    editor.paste(g(20, 0)).unwrap();
    assert_eq!(editor.project().schematic.symbols.len(), 2);
    assert_eq!(editor.project().schematic.wires.len(), 2);
    let pasted: Vec<_> = editor.selection().iter().copied().collect();
    assert_eq!(pasted.len(), 2);
    assert!(!pasted.contains(&first));
    let references: Vec<_> = (editor.project().schematic.symbols.values())
        .map(|symbol| symbol.reference.as_str())
        .collect();
    assert!(references.contains(&"R2"), "{references:?}");

    // What was cut keeps its number when pasted back.
    editor.select([first]);
    editor.cut().unwrap();
    editor.paste(g(40, 0)).unwrap();
    let back = *editor.selection().iter().next().unwrap();
    assert_eq!(reference(&editor, back), "R1");
}

#[test]
fn delete_and_the_history_of_named_steps() {
    let mut editor = editor();
    place(&mut editor, g(0, 0));
    editor.add_wire(g(0, 3), g(4, 3)).unwrap();
    editor.select_all();
    editor.delete_selection().unwrap();
    assert_eq!(last_step(&editor), "Delete 2 objects");
    assert!(editor.project().schematic.symbols.is_empty());
    assert!(editor.selection().is_empty());
    editor.go_to(1).unwrap();
    assert_eq!(editor.project().schematic.symbols.len(), 1);
    assert!(editor.project().schematic.wires.is_empty());
}

#[test]
fn properties_are_changed_as_steps_of_their_own() {
    let mut editor = editor();
    let resistor = place(&mut editor, g(0, 0));
    assert!(!editor.history().redo_names().any(|_| true));
    editor.set_value(resistor, "330").unwrap();
    assert_eq!(last_step(&editor), "Change value of R1");
    editor.set_reference(resistor, "R7").unwrap();
    editor
        .set_footprint(resistor, Some("R_0603".into()))
        .unwrap();
    assert_eq!(last_step(&editor), "Change footprint of R7");
    let steps = editor.history().len();
    editor.set_value(resistor, "330").unwrap();
    assert_eq!(editor.history().len(), steps, "nothing changed");

    let label = editor.add_label("A", LabelKind::Signal, g(9, 9)).unwrap();
    editor.set_label(label, "B", LabelKind::Power).unwrap();
    assert_eq!(editor.project().schematic.labels[&label].name, "B");
    assert!(editor.set_label(label, "", LabelKind::Power).is_err());
}

#[test]
fn several_properties_change_as_one_step_named_by_what_changed() {
    let mut editor = editor();
    let id = place(&mut editor, g(0, 0));
    let steps = editor.history().len();
    let footprint = || Some("R_0603".to_string());
    editor.set_properties(id, "R7", "330", footprint()).unwrap();
    assert_eq!(editor.history().len(), steps + 1);
    assert_eq!(last_step(&editor), "Change properties of R1");
    let symbol = &editor.project().schematic.symbols[&id];
    assert_eq!(
        (symbol.reference.as_str(), symbol.value.as_str()),
        ("R7", "330")
    );
    assert_eq!(symbol.footprint, footprint());

    editor.set_properties(id, "R7", "470", footprint()).unwrap();
    assert_eq!(last_step(&editor), "Change value of R7");
    editor.set_properties(id, "R8", "470", footprint()).unwrap();
    assert_eq!(last_step(&editor), "Rename R7 to R8");
    editor
        .set_properties(id, "R8", "470", Some(" ".into()))
        .unwrap();
    assert_eq!(last_step(&editor), "Change footprint of R8");
    assert_eq!(editor.project().schematic.symbols[&id].footprint, None);

    let steps = editor.history().len();
    editor.set_properties(id, "R8", "470", None).unwrap();
    assert_eq!(editor.history().len(), steps, "nothing changed");
    assert!(editor.set_properties(id, " ", "1", None).is_err());
    assert_eq!(editor.project().schematic.symbols[&id].value, "470");
}

#[test]
fn every_selected_symbol_gets_a_footprint_in_one_step() {
    let mut editor = editor();
    let ids = [0, 10, 20].map(|x| place(&mut editor, g(x, 0)));
    let label = editor.add_label("A", LabelKind::Signal, g(9, 9)).unwrap();
    let footprints = |editor: &Editor| {
        let symbols = &editor.project().schematic.symbols;
        ids.map(|id| symbols[&id].footprint.clone().unwrap_or_default())
    };
    editor.select([ids[0], ids[1], label]);
    editor.set_footprints("R_0603").unwrap();
    assert_eq!(footprints(&editor), ["R_0603", "R_0603", ""]);
    assert_eq!(last_step(&editor), "Change footprint of 2 symbols");
    editor.undo();
    assert_eq!(footprints(&editor), ["", "", ""]);

    editor.select([ids[2]]);
    editor.set_footprints("R_0402").unwrap();
    assert_eq!(last_step(&editor), "Change footprint of R3");
    let steps = editor.history().len();
    editor.set_footprints("R_0402").unwrap();
    editor.select([label]);
    editor.set_footprints("R_0402").unwrap();
    assert_eq!(editor.history().len(), steps, "nothing changed");
}

#[test]
fn several_symbols_get_a_value_in_one_step() {
    let mut editor = editor();
    let ids = [0, 10, 20].map(|x| place(&mut editor, g(x, 0)));
    let label = editor.add_label("A", LabelKind::Signal, g(9, 9)).unwrap();
    // Whatever is selected.
    editor.select([ids[2]]);
    editor.set_values([ids[0], ids[1], label], "4k7").unwrap();
    let symbols = &editor.project().schematic.symbols;
    assert_eq!(
        ids.map(|id| symbols[&id].value.as_str()),
        ["4k7", "4k7", "R"]
    );
    assert_eq!(last_step(&editor), "Change value of 2 symbols");
}

#[test]
fn knows_whether_there_is_something_to_save() {
    let mut editor = editor();
    assert!(!editor.is_changed());
    place(&mut editor, g(0, 0));
    assert!(editor.is_changed());
    editor.mark_saved();
    assert!(!editor.is_changed());
    editor.undo();
    assert!(editor.is_changed());
}

#[test]
fn the_wire_tool_goes_on_until_it_reaches_a_connection() {
    let mut editor = editor();
    place(&mut editor, g(0, 0));
    place(&mut editor, g(10, 10));
    editor.set_tool(Tool::Wire { from: None });
    let near = GRID / 2;
    // Clicks a little beside the pin still start on it.
    let beside = Point {
        x: GRID / 4,
        y: 3 * GRID,
    };
    editor.click(beside, near, false).unwrap();
    assert_eq!(
        editor.tool(),
        &Tool::Wire {
            from: Some(g(0, 3))
        }
    );
    editor.click(g(5, 7), near, false).unwrap();
    assert_eq!(
        editor.tool(),
        &Tool::Wire {
            from: Some(g(5, 7))
        }
    );
    assert!(!editor.preview(g(9, 9), near).is_empty());
    editor.click(g(10, 7), near, false).unwrap();
    assert_eq!(editor.tool(), &Tool::Wire { from: None });
    assert_eq!(connected(&editor), ["R1.2 R2.1"]);
}

#[test]
fn the_other_tools_place_select_and_cancel() {
    let mut editor = editor();
    let near = GRID / 2;
    editor.set_tool(Tool::Place {
        lib: R.into(),
        turn: 0,
        flip: false,
    });
    assert!(!editor.preview(g(1, 1), near).is_empty());
    editor.rotate().unwrap();
    editor.click(g(0, 0), near, false).unwrap();
    let symbols = &editor.project().schematic.symbols;
    assert_eq!(symbols.values().next().unwrap().turn, 90_000);
    editor.cancel();
    assert_eq!(editor.tool(), &Tool::Select);

    editor.set_tool(Tool::NoConnect);
    editor.click(g(3, 0), near, false).unwrap();
    assert_eq!(editor.project().schematic.no_connects.len(), 1);
    editor.set_tool(Tool::Label {
        name: "GND".into(),
        kind: LabelKind::Ground,
    });
    editor.click(g(-3, 0), near, false).unwrap();
    assert_eq!(editor.project().schematic.labels.len(), 1);

    editor.set_tool(Tool::Select);
    editor.click(g(0, 0), near, false).unwrap();
    assert_eq!(editor.selection().len(), 1);
    // With the key that adds, a second click on it takes it away again.
    editor.click(g(0, 0), near, true).unwrap();
    assert!(editor.selection().is_empty());
}
