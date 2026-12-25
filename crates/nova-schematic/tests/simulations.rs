//! Changing the simulations of a design.

use nova_core::{Analysis, Id, Plain, Point, Project, Role, Simulation, Spice};
use nova_parser::parser::sym_parser::parse_sym_str;
use nova_schematic::{DEFAULT_SYMBOLS, EditError, Editor, SIMULATIONS_STEP};

fn simulation(name: &str) -> Simulation {
    Simulation {
        name: name.into(),
        ..Simulation::default()
    }
}

fn editor() -> Editor {
    let mut project = Project::default();
    project.libraries.symbols = vec![parse_sym_str(DEFAULT_SYMBOLS).unwrap()];
    Editor::new(project)
}

fn steps(editor: &Editor) -> Vec<&str> {
    editor.history().undo_names().collect()
}

#[test]
fn simulations_are_changed_in_steps() {
    let mut editor = editor();
    let mut wanted = vec![simulation("Start"), simulation("Hum")];
    editor.set_simulations(wanted.clone()).unwrap();
    // The same again is no step.
    editor.set_simulations(wanted.clone()).unwrap();
    assert_eq!(steps(&editor), [SIMULATIONS_STEP]);
    wanted[1].analysis = Analysis::Time {
        stop: "5m".into(),
        step: String::new(),
    };
    editor.set_simulations(wanted.clone()).unwrap();
    assert_eq!(editor.project().schematic.simulations, wanted);
    editor.undo();
    let kept = &editor.project().schematic.simulations;
    assert_eq!(kept[1].analysis, Analysis::Point);
}

#[test]
fn simulations_have_names_of_their_own() {
    let mut editor = editor();
    let nameless = editor.set_simulations(vec![simulation(" ")]);
    assert!(matches!(nameless, Err(EditError::EmptyName)));
    let twice = editor.set_simulations(vec![simulation("A"), simulation("A")]);
    assert!(matches!(twice, Err(EditError::SimulationName(name)) if name == "A"));
    assert!(editor.project().schematic.simulations.is_empty());
    assert!(steps(&editor).is_empty());
}

#[test]
fn a_symbol_is_something_else_in_a_simulation() {
    let mut editor = editor();
    let at = Point { x: 0, y: 0 };
    let id = editor.place_symbol("std/Passive/R", at, 0, false).unwrap();
    let spice = Spice {
        role: Role::Plain(Plain::Inductor),
        value: Some("1u".into()),
        pins: vec!["2".into(), "1".into()],
    };
    editor.set_spice(id, spice.clone()).unwrap();
    assert_eq!(steps(&editor)[0], "Change the simulation of R1");
    assert_eq!(editor.page().symbols[&id].spice, spice);
    let missing = editor.set_spice(Id::from_u128(7), spice);
    assert!(matches!(missing, Err(EditError::Missing)));
}
