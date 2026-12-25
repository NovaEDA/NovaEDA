//! Simulating a design in the window. ngspice itself is not needed: a small
//! program that always gives the same results takes its place.

#![cfg(unix)]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::TempDir;
use common::window::{
    Window, button, click_at, command, drag, g, is_dialog_open, press, retype, screen, shows,
    window,
};
use eframe::egui::{Key, Modifiers, PointerButton, Pos2, Rect, Role};
use egui_kittest::kittest::{NodeT, Queryable};
use nova_app::NovaApp;
use nova_core::{Analysis, Id, LabelKind, Plain, Role as Part, Shape, Simulation, Source, Spice};
use nova_schematic::{Editor, SIMULATIONS_STEP};
use nova_sim::{Models, circuit};

/// How many times there are in the results, 10 µs apart.
const COUNT: usize = 501;

/// An RC low-pass of 1k and 1u between `IN` and `OUT`, and a program that
/// simulates it like `script`.
struct Bench {
    dir: TempDir,
    window: Window,
    resistor: Id,
}

fn step(stop: &str) -> Simulation {
    Simulation {
        name: "Step".into(),
        analysis: Analysis::Time {
            stop: stop.into(),
            step: String::new(),
        },
        sources: vec![Source {
            name: "VIN".into(),
            plus: "IN".into(),
            drive: "PULSE(0 5 0)".into(),
            ..Source::default()
        }],
        probes: vec!["V(IN)".into(), "V(OUT)".into(), "I(R1)".into()],
        ..Simulation::default()
    }
}

impl Bench {
    fn new(simulations: Vec<Simulation>) -> Self {
        let dir = TempDir::new();
        let config = dir.path("config");
        std::fs::create_dir_all(&config).unwrap();
        let settings = format!("ngspice: '{}'\n", dir.path("spice.sh").display());
        std::fs::write(config.join("settings.yaml"), settings).unwrap();
        let mut app = NovaApp::new(Some(config));
        app.create(&dir.path("blink"));
        let editor = app.editor_mut().unwrap();
        let mut place = |name: &str, y: i64, value: &str| {
            let id = editor.place_symbol(name, g(0, y), 0, false).unwrap();
            editor.set_values([id], value).unwrap();
            id
        };
        let resistor = place("std/Passive/R", 0, "1k");
        let capacitor = place("std/Passive/C", 20, "1u");
        for (id, nets) in [(resistor, ["IN", "OUT"]), (capacitor, ["OUT", "GND"])] {
            let symbol = editor.page().symbols[&id].clone();
            let lib = symbol.lib.as_deref().unwrap();
            let info = editor.project().libraries.symbol(lib).unwrap();
            for shape in info.shapes {
                let Shape::Pin(pin) = shape else {
                    continue;
                };
                let net = nets[if pin.number == "1" { 0 } else { 1 }];
                let kind = match net {
                    "GND" => LabelKind::Ground,
                    _ => LabelKind::Signal,
                };
                editor
                    .add_label(net, kind, symbol.place(pin.at).unwrap())
                    .unwrap();
            }
        }
        editor.set_simulations(simulations).unwrap();
        editor.select([]);
        let bench = Bench {
            dir,
            window: window(app),
            resistor,
        };
        bench.program("exec /bin/cp \"$(/usr/bin/dirname \"$0\")/results\" \"$3\"");
        bench
    }

    /// What takes the place of ngspice.
    fn program(&self, script: &str) {
        let path = self.dir.path("spice.sh");
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        let may_run = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&path, may_run).unwrap();
    }

    /// Makes the program give results: a value for each time and number of a
    /// result.
    fn results(&mut self, value: impl Fn(f64, usize) -> f64) {
        let project = self.editor().project();
        let simulation = &project.schematic.simulations[0];
        let circuit = circuit(project, simulation, &Models::default()).unwrap();
        let mut lines = circuit.text().lines();
        let saved = lines.find_map(|line| line.strip_prefix(".save ")).unwrap();
        let names: Vec<&str> = saved.split(' ').collect();
        let mut file = format!(
            "Title: nova\nFlags: real\nNo. Variables: {}\nNo. Points: {COUNT}\nVariables:\n\
             \t0\ttime\ttime\n",
            names.len() + 1
        );
        for (number, name) in names.iter().enumerate() {
            file.push_str(&format!("\t{}\t{name}\tvoltage\n", number + 1));
        }
        file.push_str("Binary:\n");
        let mut file = file.into_bytes();
        for point in 0..COUNT {
            let time = point as f64 * 1e-5;
            file.extend(time.to_le_bytes());
            for number in 0..names.len() {
                file.extend(value(time, number).to_le_bytes());
            }
        }
        std::fs::write(self.dir.path("results"), file).unwrap();
    }

    fn editor(&mut self) -> &mut Editor {
        self.window.state_mut().editor_mut().unwrap()
    }

    fn simulations(&mut self) -> Vec<Simulation> {
        self.editor().project().schematic.simulations.clone()
    }

    fn last_step(&mut self) -> String {
        let history = self.editor().history();
        history.undo_names().next().unwrap().to_string()
    }

    fn open(&mut self) {
        self.window.key_press_modifiers(Modifiers::ALT, Key::Num4);
        self.window.run();
    }

    fn is_open(&self) -> bool {
        shows(&self.window, "Drag to zoom in") || self.window.query_by_label("Results").is_some()
    }

    fn wait_for(&mut self, text: &str) {
        let start = Instant::now();
        while !shows(&self.window, text) {
            assert!(start.elapsed() < Duration::from_secs(20), "no {text:?}");
            std::thread::sleep(Duration::from_millis(5));
            self.window.step();
        }
        self.window.run();
    }

    /// Runs the simulation that is shown until it is done.
    fn run(&mut self) {
        press(&mut self.window, Key::F5);
        self.wait_for("Done in");
    }

    fn curves(&self) -> Rect {
        let curves = self.window.get_by_role_and_label(Role::Canvas, "Curves");
        curves.rect()
    }

    /// The place of a time on the screen while all 5 ms are shown.
    fn at(&self, time: f64) -> Pos2 {
        let area = self.curves();
        let (left, right) = (area.left() + 58.0, area.right() - 12.0);
        let x = left + (time / 5e-3) as f32 * (right - left);
        Pos2::new(x, area.center().y)
    }
}

#[test]
fn simulations_are_made_and_changed_on_their_page() {
    let mut bench = Bench::new(vec![]);
    assert!(!bench.is_open());
    bench.open();
    assert!(bench.is_open());
    assert!(shows(&bench.window, "Add a simulation to begin"));

    button(&mut bench.window, "Add");
    button(&mut bench.window, "Transient");
    button(&mut bench.window, "Add a source");
    retype(&mut bench.window, "Plus, VIN", "IN");
    retype(&mut bench.window, "Gives, VIN", " PULSE(0 5 0) ");
    retype(&mut bench.window, "Until", "5ms");
    retype(&mut bench.window, "Looks at", "V(IN)\n\n V(OUT)\nI(R1)");
    retype(&mut bench.window, "Name", "Step");
    press(&mut bench.window, Key::Enter);
    assert_eq!(bench.simulations(), [step("5ms")]);
    assert_eq!(bench.last_step(), SIMULATIONS_STEP);

    // Another one begins with the same sources.
    button(&mut bench.window, "Add");
    button(&mut bench.window, "DC sweep");
    let simulations = bench.simulations();
    assert_eq!(simulations[1].sources, simulations[0].sources);
    let Analysis::Sweep { source, .. } = &simulations[1].analysis else {
        panic!("{simulations:?}");
    };
    assert_eq!(source, "VIN");
    button(&mut bench.window, "Copy");
    assert_eq!(bench.simulations()[2].name, "DC sweep copy");
    button(&mut bench.window, "Delete");
    button(&mut bench.window, "Undo");
    assert_eq!(bench.simulations().len(), 3);

    // A name that another one has is not taken.
    retype(&mut bench.window, "Name", "Step");
    press(&mut bench.window, Key::Enter);
    assert!(shows(&bench.window, "another simulation is called"));
    assert_eq!(bench.simulations().len(), 3);

    // What is typed counts, also if the page is closed right after it.
    retype(&mut bench.window, "Name", "Curve");
    bench.open();
    assert!(!bench.is_open());
    let names: Vec<String> = (bench.simulations().into_iter())
        .map(|simulation| simulation.name)
        .collect();
    assert!(names.contains(&"Curve".to_string()), "{names:?}");
}

#[test]
fn only_what_is_seen_is_undone() {
    let mut bench = Bench::new(vec![]);
    let resistor = bench.resistor;
    bench.editor().set_values([resistor], "2k").unwrap();
    bench.open();
    command(&mut bench.window, Key::Z);
    let schematic = &bench.editor().project().schematic;
    assert_eq!(schematic.symbols[&resistor].value, "2k");
    // Neither do other keys reach the design.
    press(&mut bench.window, Key::Delete);
    command(&mut bench.window, Key::A);
    assert_eq!(bench.editor().project().schematic.symbols.len(), 2);
}

#[test]
fn names_are_chosen_from_the_design() {
    let mut bench = Bench::new(vec![step("5ms")]);
    bench.open();
    button(&mut bench.window, "Choose: Looks at");
    button(&mut bench.window, "I(C1)");
    let probes = bench.simulations()[0].probes.clone();
    assert_eq!(probes, ["V(IN)", "V(OUT)", "I(R1)", "I(C1)"]);
    button(&mut bench.window, "Choose: Gives, VIN");
    button(&mut bench.window, "Sine: SIN(0 1 1kHz)");
    assert_eq!(bench.simulations()[0].sources[0].drive, "SIN(0 1 1kHz)");
    button(&mut bench.window, "Choose: Ground");
    button(&mut bench.window, "GND");
    assert_eq!(bench.simulations()[0].ground, "GND");
}

#[test]
fn curves_are_read_with_the_pointer() {
    let mut bench = Bench::new(vec![step("5ms")]);
    // Each grows by so many a millisecond.
    bench.results(|time, number| 1000.0 * time * (number + 1) as f64);
    bench.open();
    assert!(shows(&bench.window, "Press Run"));
    bench.run();
    for name in ["V(IN)", "V(OUT)", "I(R1)"] {
        assert!(bench.window.query_by_label(name).is_some(), "{name}");
    }
    let at = bench.at(2e-3);
    bench.window.hover_at(at);
    bench.window.run();
    assert!(shows(&bench.window, "At 2.0"));
    // A click sets a marker, from which is measured.
    click_at(&mut bench.window, at);
    let at = bench.at(3e-3);
    bench.window.hover_at(at);
    bench.window.run();
    assert!(shows(&bench.window, "From the marker 1.0"));
    assert!(shows(&bench.window, "Hz)"));
    assert!(shows(&bench.window, "Δ 1"));
    press(&mut bench.window, Key::Escape);
    assert!(!shows(&bench.window, "From the marker"));

    // What is dragged over is all that is seen then.
    let (from, to) = (bench.at(1e-3), bench.at(2e-3));
    drag(&mut bench.window, from, to);
    let at = bench.at(2.5e-3);
    bench.window.hover_at(at);
    bench.window.run();
    assert!(shows(&bench.window, "At 1.5"), "in the middle of 1 and 2");
    press(&mut bench.window, Key::Home);
    assert!(shows(&bench.window, "At 2.5"));
    // Two clicks do the same.
    drag(&mut bench.window, from, to);
    click_at(&mut bench.window, at);
    click_at(&mut bench.window, at);
    bench.window.hover_at(at);
    bench.window.run();
    assert!(shows(&bench.window, "At 2.5"));

    // With the right button they are moved.
    drag(&mut bench.window, from, to);
    let area = bench.curves();
    let width = (area.width() - 70.0) / 2.0;
    let start = area.center();
    for (offset, pressed) in [(0.0, Some(true)), (width, None), (width, Some(false))] {
        let pos = start - eframe::egui::vec2(offset, 0.0);
        bench.window.hover_at(pos);
        if let Some(pressed) = pressed {
            bench.window.event(eframe::egui::Event::PointerButton {
                pos,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        bench.window.step();
    }
    bench.window.hover_at(at);
    bench.window.run();
    assert!(shows(&bench.window, "At 2.0"), "half of what is seen");
}

#[test]
fn results_are_kept_and_written() {
    let mut bench = Bench::new(vec![step("5ms")]);
    bench.results(|time, _| time);
    bench.open();
    bench.run();
    let file = bench.dir.path("waves.csv");
    bench.window.state_mut().save_waves(&file);
    let table = std::fs::read_to_string(&file).unwrap();
    assert_eq!(table.lines().count(), COUNT + 1, "{table}");
    // Not over the design.
    let design: PathBuf = bench.dir.path("blink/blink.nva_prj");
    let before = std::fs::read(&design).unwrap();
    bench.window.state_mut().save_waves(&design);
    assert_eq!(std::fs::read(&design).unwrap(), before);
    assert!(is_dialog_open(&bench.window) || !bench.window.state().message().is_empty());
    bench.window.run();
    if is_dialog_open(&bench.window) {
        press(&mut bench.window, Key::Escape);
    }

    // They stay while the design is looked at, and it is said if they are of
    // another design.
    assert!(!shows(&bench.window, "changed since"));
    assert_ne!(bench.window.state().message(), "");
    bench.open();
    assert_eq!(bench.window.state().message(), "");
    let resistor = bench.resistor;
    bench.editor().set_values([resistor], "2k").unwrap();
    bench.open();
    assert!(shows(&bench.window, "changed since"));
    assert!(bench.window.query_by_label("V(OUT)").is_some());
    bench.editor().undo();
    bench.window.run();
    assert!(!shows(&bench.window, "changed since"));
    // Another name does not matter.
    retype(&mut bench.window, "Name", "Rise");
    press(&mut bench.window, Key::Enter);
    assert_eq!(bench.simulations()[0].name, "Rise");
    assert!(bench.window.query_by_label("V(OUT)").is_some());
    assert!(!shows(&bench.window, "changed since"));
}

#[test]
fn what_is_wrong_leads_to_the_part() {
    let mut bench = Bench::new(vec![step("5ms")]);
    let resistor = bench.resistor;
    bench.editor().set_values([resistor], "apple").unwrap();
    bench.open();
    press(&mut bench.window, Key::F5);
    bench.wait_for("could not be run");
    bench.window.get_by_label_contains("apple").click();
    bench.window.run();
    assert!(!bench.is_open());
    let selected: Vec<Id> = bench.editor().selection().iter().copied().collect();
    assert_eq!(selected, [resistor]);
}

#[test]
fn a_program_that_is_missing_or_fails_is_said() {
    let mut bench = Bench::new(vec![step("5ms")]);
    bench.program("echo 'Error: out of order' >&2; exit 1");
    bench.open();
    press(&mut bench.window, Key::F5);
    bench.wait_for("could not be run");
    assert!(shows(&bench.window, "out of order"));
    std::fs::remove_file(bench.dir.path("spice.sh")).unwrap();
    press(&mut bench.window, Key::F5);
    bench.wait_for("spice.sh");
}

#[test]
fn a_simulation_can_be_stopped() {
    let mut bench = Bench::new(vec![step("5ms")]);
    bench.program("exec /bin/sleep 60");
    bench.open();
    let start = Instant::now();
    press(&mut bench.window, Key::F5);
    assert!(shows(&bench.window, "Step, 0 s"));
    button(&mut bench.window, "Stop");
    bench.wait_for("Stopped");
    // Closing the page stops it too.
    press(&mut bench.window, Key::F5);
    bench.open();
    assert!(!bench.is_open());
    assert!(start.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_part_is_something_else_in_a_simulation() {
    let mut bench = Bench::new(vec![]);
    let resistor = bench.resistor;
    let at = screen(&bench.window, g(0, 0));
    click_at(&mut bench.window, at);
    click_at(&mut bench.window, at);
    assert!(is_dialog_open(&bench.window));
    let role = (bench.window).get_by_role_and_label(Role::ComboBox, "It is");
    assert!(
        role.accesskit_node()
            .value()
            .is_some_and(|value| value.contains("As its value"))
    );
    role.scroll_to_me();
    bench.window.run();
    (bench.window.get_by_role_and_label(Role::ComboBox, "It is")).click();
    bench.window.run();
    button(&mut bench.window, "Inductor");
    retype(&mut bench.window, "Simulated value", "10u");
    retype(&mut bench.window, "Pins in order", "2 1");
    button(&mut bench.window, "OK");
    assert!(!is_dialog_open(&bench.window));
    let expected = Spice {
        role: Part::Plain(Plain::Inductor),
        value: Some("10u".into()),
        pins: vec!["2".into(), "1".into()],
    };
    let schematic = &bench.editor().project().schematic;
    assert_eq!(schematic.symbols[&resistor].spice, expected);
    assert_eq!(bench.last_step(), "Change the simulation of R1");
}

/// Writes pictures of the page to look at, if `NOVA_PICTURES` names a folder
/// for them. This is with ngspice itself.
#[test]
fn pictures_of_the_page() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES").map(PathBuf::from) else {
        return;
    };
    let sweep = Simulation {
        name: "Sweep".into(),
        analysis: Analysis::Frequency {
            from: "1Hz".into(),
            to: "1MHz".into(),
            points: String::new(),
        },
        sources: vec![Source {
            drive: "AC 1".into(),
            ..step("").sources.remove(0)
        }],
        probes: vec!["V(OUT)".into()],
        ..Simulation::default()
    };
    let mut start = step("5ms");
    start.name = "Start".into();
    start.analysis = Analysis::Point;
    let mut bench = Bench::new(vec![step("5ms"), sweep, start]);
    let engine = nova_sim::Engine::find().expect("ngspice");
    bench.program(&format!("exec '{}' \"$@\"", engine.program().display()));
    bench.open();
    for (name, theme) in [("step", "Light"), ("sweep", "Dark"), ("start", "Light")] {
        let mut label = name.to_string();
        label[..1].make_ascii_uppercase();
        if name != "step" {
            button(&mut bench.window, &label);
        }
        command(&mut bench.window, Key::Comma);
        (bench.window.get_by_role_and_label(Role::ComboBox, "Theme")).click();
        bench.window.run();
        button(&mut bench.window, theme);
        button(&mut bench.window, "OK");
        bench.run();
        if name != "start" {
            let at = bench.at(1e-3);
            click_at(&mut bench.window, at);
            let at = bench.at(2.2e-3);
            bench.window.hover_at(at);
            bench.window.run();
        }
        let picture = bench.window.render().unwrap();
        picture.save(folder.join(format!("{name}.png"))).unwrap();
        press(&mut bench.window, Key::Escape);
    }
}
