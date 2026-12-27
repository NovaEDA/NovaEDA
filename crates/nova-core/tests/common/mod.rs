//! A small design to connect things in.

#![allow(dead_code)]

use nova_core::{
    Block, BlockPin, Direction, Entry, FIRST_SHEET, FindingKind, Id, Label, LabelKind, Object, Pin,
    PinKind, PlacedSymbol, PlacedUnit, Point, Project, Shape, Sheet, Size, SymbolInfo,
    SymbolLibrary, SymbolUnit, Wire, erc, nets, whole,
};

/// A project with the library symbol `basic/R`, which has the pins 1 and 2 two
/// nanometers above and below its origin, and `basic/DUAL` with two such units:
/// `A` with the pins 1 and 2, and `B` with 3 and 4. Its pin 5, five nanometers
/// to the right, is of no unit. Things are put on `sheet`.
pub struct Design {
    pub project: Project,
    sheet: Id,
}

fn point((x, y): (i64, i64)) -> Point {
    Point { x, y }
}

impl Design {
    pub fn new() -> Self {
        let pin_at = |number: &str, at| {
            Shape::Pin(Pin {
                number: number.into(),
                kind: PinKind::Passive,
                name: None,
                at: point(at),
                length: 0,
                toward: Direction::Down,
            })
        };
        let pin = |number: &str, y| pin_at(number, (0, y));
        let unit = |name: &str, pins: [&str; 2]| SymbolUnit {
            name: name.into(),
            shapes: vec![pin(pins[0], -2), pin(pins[1], 2)],
        };
        let line = Shape::Stroke {
            from: point((-1, 0)),
            to: point((1, 0)),
        };
        let dual = SymbolInfo {
            name: "DUAL".into(),
            prefix: Some("U".into()),
            shapes: vec![line, pin_at("5", (5, 0))],
            units: vec![unit("A", ["1", "2"]), unit("B", ["3", "4"])],
            ..SymbolInfo::default()
        };
        let mut project = Project::default();
        project.libraries.symbols.push(SymbolLibrary {
            name: "basic".into(),
            entries: vec![
                Entry::Symbol(SymbolInfo {
                    name: "R".into(),
                    prefix: Some("R".into()),
                    shapes: vec![pin("1", -2), pin("2", 2)],
                    ..SymbolInfo::default()
                }),
                Entry::Symbol(dual),
            ],
        });
        Design {
            project,
            sheet: FIRST_SHEET,
        }
    }

    /// Adds a sheet, kept in a file of its name.
    pub fn sheet(&mut self, name: &str) -> Id {
        let sheet = Sheet::new(name, format!("{name}.nva_sch"));
        let id = sheet.id;
        self.project.schematic.sheets.push(sheet);
        id
    }

    /// What is added from now on is on this sheet.
    pub fn on(&mut self, sheet: Id) {
        self.sheet = sheet;
    }

    /// Adds an object with the next ID.
    fn add(&mut self, object: Object) -> Id {
        let id = Id::from_u128(1 + self.project.schematic.ids().count() as u128);
        nova_core::Command::Add(id, object)
            .apply(&mut self.project)
            .unwrap();
        id
    }

    pub fn resistor(&mut self, reference: &str, at: (i64, i64)) -> Id {
        self.symbol("basic/R", reference, at)
    }

    /// The first unit of a part with two.
    pub fn dual(&mut self, reference: &str, at: (i64, i64)) -> Id {
        self.symbol("basic/DUAL", reference, at)
    }

    /// A further unit of a part.
    pub fn unit(&mut self, symbol: Id, unit: &str, at: (i64, i64)) -> Id {
        self.add(Object::Unit(PlacedUnit {
            sheet: self.sheet,
            symbol,
            unit: unit.into(),
            at: point(at),
            turn: 0,
            flip: false,
        }))
    }

    fn symbol(&mut self, lib: &str, reference: &str, at: (i64, i64)) -> Id {
        self.add(Object::Symbol(PlacedSymbol {
            sheet: self.sheet,
            lib: Some(lib.into()),
            unit: None,
            reference: reference.into(),
            value: String::new(),
            footprint: None,
            fields: Default::default(),
            at: point(at),
            turn: 0,
            flip: false,
            build: Default::default(),
            spice: Default::default(),
            swaps: Default::default(),
        }))
    }

    pub fn wire(&mut self, from: (i64, i64), to: (i64, i64)) -> Id {
        self.add(Object::Wire(self.line(from, to)))
    }

    pub fn bus(&mut self, from: (i64, i64), to: (i64, i64)) -> Id {
        self.add(Object::Bus(self.line(from, to)))
    }

    fn line(&self, from: (i64, i64), to: (i64, i64)) -> Wire {
        let sheet = self.sheet;
        let (from, to) = (point(from), point(to));
        Wire { sheet, from, to }
    }

    pub fn label(&mut self, name: &str, kind: LabelKind, at: (i64, i64)) -> Id {
        self.add(Object::Label(Label {
            sheet: self.sheet,
            name: name.into(),
            kind,
            at: point(at),
        }))
    }

    /// A block of 100 by 100 that shows the sheet kept in the file of a name.
    pub fn block(&mut self, name: &str, file: &str, at: (i64, i64), pins: &[(&str, i64)]) -> Id {
        let pins = pins.iter().map(|(name, y)| BlockPin {
            name: name.to_string(),
            at: point((at.0, at.1 + y)),
        });
        let block = Block {
            sheet: self.sheet,
            file: format!("{file}.nva_sch"),
            name: name.into(),
            at: point(at),
            size: Size {
                width: 100,
                height: 100,
            },
            pins: pins.collect(),
            references: Default::default(),
            build: Default::default(),
        };
        self.add(Object::Block(block))
    }

    /// Each net with several pins, such as `OUT: R1.2 R2.1`.
    pub fn joined(&self) -> Vec<String> {
        let whole = whole(&self.project.schematic);
        let symbols = &whole.schematic.symbols;
        (nets(&self.project).into_iter())
            .filter(|net| net.pins.len() > 1)
            .map(|net| {
                let pins = net.pins.iter();
                let pins =
                    pins.map(|pin| format!("{}.{}", symbols[&pin.symbol].reference, pin.number));
                format!("{}: {}", net.name, pins.collect::<Vec<_>>().join(" "))
            })
            .collect()
    }

    /// What the rule check says of one kind.
    pub fn erc(&self, kind: FindingKind) -> Vec<String> {
        let findings = erc(&self.project).into_iter();
        let found = findings.filter(|finding| finding.kind == kind);
        found.map(|finding| finding.message).collect()
    }
}
