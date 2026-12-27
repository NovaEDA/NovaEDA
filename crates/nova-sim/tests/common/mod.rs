//! Small designs to simulate.

#![allow(dead_code)]

use std::sync::atomic::AtomicBool;

use nova_core::{
    Analysis, Direction, Entry, FIRST_SHEET, Id, Label, LabelKind, Pin, PinKind, PlacedSymbol,
    Point, Project, Shape, Simulation, Source, Spice, SymbolInfo, SymbolLibrary,
};
use nova_sim::{Circuit, Engine, Limits, Models, Outcome, SimulationError, Trouble, circuit};

/// A design whose parts are far from one another and connected by labels only.
pub struct Design {
    pub project: Project,
    pub simulation: Simulation,
    pub models: Models,
}

impl Design {
    pub fn new() -> Self {
        let library = SymbolLibrary {
            name: "t".into(),
            entries: Vec::new(),
        };
        let mut design = Design {
            project: Project::default(),
            simulation: Simulation::default(),
            models: Models::default(),
        };
        design.project.libraries.symbols.push(library);
        design
    }

    /// Adds a part. Each pin is `number=net`, or `number:name=net`.
    pub fn part(&mut self, reference: &str, value: &str, pins: &str) -> Id {
        let count = self.project.schematic.symbols.len();
        let id = Id::from_u128(1 + count as u128);
        let at = Point {
            x: 0,
            y: 1_000_000 * count as i64,
        };
        let mut shapes = Vec::new();
        for (place, pin) in pins.split_whitespace().enumerate() {
            let (pin, net) = pin.split_once('=').unwrap();
            let (number, name) = pin.split_once(':').unwrap_or((pin, ""));
            let end = Point {
                x: 1000 * place as i64,
                y: 0,
            };
            shapes.push(Shape::Pin(Pin {
                number: number.into(),
                kind: PinKind::Passive,
                name: (!name.is_empty()).then(|| name.into()),
                at: end,
                length: 0,
                toward: Direction::Left,
            }));
            if !net.is_empty() {
                self.label(
                    net,
                    Point {
                        x: at.x + end.x,
                        ..at
                    },
                );
            }
        }
        let name = format!("S{count}");
        self.project.libraries.symbols[0]
            .entries
            .push(Entry::Symbol(SymbolInfo {
                name: name.clone(),
                shapes,
                ..SymbolInfo::default()
            }));
        let symbol = PlacedSymbol {
            sheet: FIRST_SHEET,
            lib: Some(format!("t/{name}")),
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
        };
        self.project.schematic.symbols.insert(id, symbol);
        id
    }

    fn label(&mut self, name: &str, at: Point) {
        let labels = &mut self.project.schematic.labels;
        let id = Id::from_u128((1 << 64) + labels.len() as u128);
        let kind = match name.ends_with("GND") {
            true => LabelKind::Ground,
            false => LabelKind::Signal,
        };
        let label = Label {
            sheet: FIRST_SHEET,
            name: name.into(),
            kind,
            at,
        };
        labels.insert(id, label);
    }

    pub fn spice(&mut self, id: Id, spice: Spice) {
        self.project.schematic.symbols.get_mut(&id).unwrap().spice = spice;
    }

    /// Feeds a net.
    pub fn source(&mut self, name: &str, net: &str, drive: &str) {
        self.simulation.sources.push(Source {
            name: name.into(),
            plus: net.into(),
            drive: drive.into(),
            ..Source::default()
        });
    }

    pub fn probes(&mut self, probes: &[&str]) {
        self.simulation.probes = probes.iter().map(|probe| probe.to_string()).collect();
    }

    pub fn circuit(&self) -> Result<Circuit, Vec<Trouble>> {
        circuit(&self.project, &self.simulation, &self.models)
    }

    /// The lines of the circuit without the comments, the title and the end,
    /// with the names of the nets in place of those that ngspice has.
    pub fn lines(&self) -> Vec<String> {
        let circuit = self.circuit().unwrap();
        let mut names = Vec::new();
        let mut lines = Vec::new();
        for line in circuit.text().lines().skip(1) {
            match line.strip_prefix("* ") {
                Some(legend) => names.push(legend.split_once(" = ").unwrap()),
                None if line == ".end" => {}
                None => lines.push(line),
            }
        }
        let named = |word: &str| {
            let name = names.iter().find(|(node, _)| *node == word);
            name.map_or(word, |(_, name)| *name).to_string()
        };
        let lines = lines.into_iter().map(|line| {
            let words = line.split(' ').map(|word| match word.strip_prefix("v(") {
                Some(node) => format!("v({})", named(node.trim_end_matches(')'))),
                None => named(word),
            });
            words.collect::<Vec<_>>().join(" ")
        });
        lines.collect()
    }

    /// What is wrong with it.
    pub fn wrong(&self) -> Vec<String> {
        let troubles = self.circuit().unwrap_err();
        troubles
            .into_iter()
            .map(|trouble| trouble.message)
            .collect()
    }

    pub fn run(&self, engine: &Engine) -> Result<Outcome, SimulationError> {
        let circuit = self.circuit().unwrap();
        engine.run(&circuit, Limits::default(), &AtomicBool::new(false))
    }
}

/// An RC low-pass that is fed by `drive`: 1 kΩ and 1 µF, so 1 ms.
pub fn filter(drive: &str, analysis: Analysis) -> Design {
    let mut design = Design::new();
    design.part("R1", "1k", "1=IN 2=OUT");
    design.part("C1", "1uF/50V X7R", "1=OUT 2=GND");
    design.source("VIN", "IN", drive);
    design.simulation.analysis = analysis;
    design
}

pub fn time(stop: &str) -> Analysis {
    Analysis::Time {
        stop: stop.into(),
        step: String::new(),
    }
}

/// The ngspice of this computer. Where there is none these tests do nothing,
/// unless the variable says that there has to be one.
pub fn engine() -> Option<Engine> {
    let engine = Engine::find();
    let is_needed = std::env::var_os("NOVA_TEST_NGSPICE").is_some();
    assert!(engine.is_some() || !is_needed, "ngspice is not installed");
    engine
}
