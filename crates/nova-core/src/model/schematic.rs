//! The schematic: placed symbols, the wires between them, and the marks that
//! say how they are connected.

use std::collections::{BTreeMap, HashSet};

use uuid::Uuid;

use crate::units::Point;
use crate::{Ink, free_file_name};

/// The ID of the sheet that every schematic has.
pub const FIRST_SHEET: Uuid = Uuid::nil();

/// What is on the sheets of a design. An ID is used by one object only.
///
/// Every object says which sheet it is on. A `.nva_sch` file holds one sheet,
/// and read alone, everything in it is on the first one.
#[derive(Debug, Clone, PartialEq)]
pub struct Schematic {
    /// The sheets in their order. The first one is always there and has the ID
    /// [`FIRST_SHEET`].
    pub sheets: Vec<Sheet>,
    /// The parts on the sheet.
    pub symbols: BTreeMap<Uuid, PlacedSymbol>,
    /// The connections between them.
    pub wires: BTreeMap<Uuid, Wire>,
    /// Names given to nets, which also join the nets of one name.
    pub labels: BTreeMap<Uuid, Label>,
    /// Pins that are left unconnected on purpose.
    pub no_connects: BTreeMap<Uuid, NoConnect>,
    /// Texts and figures for the reader.
    pub sketches: BTreeMap<Uuid, Sketch>,
}

impl Default for Schematic {
    fn default() -> Self {
        Schematic {
            sheets: vec![Sheet {
                id: FIRST_SHEET,
                name: String::new(),
                file: String::new(),
            }],
            symbols: BTreeMap::new(),
            wires: BTreeMap::new(),
            labels: BTreeMap::new(),
            no_connects: BTreeMap::new(),
            sketches: BTreeMap::new(),
        }
    }
}

/// One sheet of a schematic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    /// What the objects on it name. It is made from the file, so it is the
    /// same whenever the design is read.
    pub id: Uuid,
    /// The name, such as `Power`. It may be empty. See [`Sheet::title`].
    pub name: String,
    /// The file it is kept in, relative to the folder of the project.
    pub file: String,
}

impl Sheet {
    /// A sheet that is not the first one.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::Sheet;
    ///
    /// let sheet = Sheet::new("Power", "power.nva_sch");
    /// assert_eq!(sheet.id, Sheet::new("Supply", "power.nva_sch").id);
    /// ```
    pub fn new(name: impl Into<String>, file: impl Into<String>) -> Self {
        let file = file.into();
        // FNV-1a with 128 bits, which spreads names that are much alike.
        let hash = (file.bytes()).fold(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d, |hash, byte| {
            (hash ^ u128::from(byte)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b)
        });
        Sheet {
            id: uuid::Builder::from_custom_bytes(u128::to_be_bytes(hash)).into_uuid(),
            name: name.into(),
            file,
        }
    }

    /// The file for a new sheet called `name`, which is in the folder `sheets`
    /// of the project. `is_taken` says whether there is such a file.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::Sheet;
    ///
    /// let file = Sheet::free_file("Power", |file| file == "sheets/Power.nva_sch");
    /// assert_eq!(file, "sheets/Power_2.nva_sch");
    /// ```
    pub fn free_file(name: &str, mut is_taken: impl FnMut(&str) -> bool) -> String {
        let path = |file: &str| format!("sheets/{file}");
        path(&free_file_name(name, "nva_sch", |file| {
            is_taken(&path(file))
        }))
    }

    /// What to call it: its name, or else that of its file.
    pub fn title(&self) -> &str {
        let file = self.file.rsplit('/').next().unwrap_or_default();
        let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
        match (self.name.as_str(), stem) {
            ("", "") => "Main",
            ("", stem) => stem,
            (name, _) => name,
        }
    }
}

impl Schematic {
    /// The sheet with this ID.
    pub fn sheet(&self, id: Uuid) -> Option<&Sheet> {
        self.sheets.iter().find(|sheet| sheet.id == id)
    }

    /// What is on one sheet, as a schematic of that sheet alone.
    pub fn page(&self, sheet: Uuid) -> Schematic {
        fn on<T: Clone>(all: &BTreeMap<Uuid, T>, is_on: impl Fn(&T) -> bool) -> BTreeMap<Uuid, T> {
            let found = all.iter().filter(|(_, object)| is_on(object));
            found.map(|(id, object)| (*id, object.clone())).collect()
        }
        Schematic {
            sheets: self.sheet(sheet).cloned().into_iter().collect(),
            symbols: on(&self.symbols, |symbol| symbol.sheet == sheet),
            wires: on(&self.wires, |wire| wire.sheet == sheet),
            labels: on(&self.labels, |label| label.sheet == sheet),
            no_connects: on(&self.no_connects, |mark| mark.sheet == sheet),
            sketches: on(&self.sketches, |sketch| sketch.sheet == sheet),
        }
    }

    /// Puts everything of another schematic on the sheet `sheet` of this one.
    /// The sheets of the other one are not looked at.
    pub fn add_page(&mut self, sheet: Uuid, page: Schematic) {
        fn put<T>(all: &mut BTreeMap<Uuid, T>, new: BTreeMap<Uuid, T>, onto: impl Fn(&mut T)) {
            all.extend(new.into_iter().map(|(id, mut object)| {
                onto(&mut object);
                (id, object)
            }));
        }
        put(&mut self.symbols, page.symbols, |symbol| {
            symbol.sheet = sheet
        });
        put(&mut self.wires, page.wires, |wire| wire.sheet = sheet);
        put(&mut self.labels, page.labels, |label| label.sheet = sheet);
        put(&mut self.no_connects, page.no_connects, |mark| {
            mark.sheet = sheet
        });
        put(&mut self.sketches, page.sketches, |sketch| {
            sketch.sheet = sheet
        });
    }

    /// The sheets that something is on.
    pub fn sheets_in_use(&self) -> HashSet<Uuid> {
        (self.symbols.values().map(|symbol| symbol.sheet))
            .chain(self.wires.values().map(|wire| wire.sheet))
            .chain(self.labels.values().map(|label| label.sheet))
            .chain(self.no_connects.values().map(|mark| mark.sheet))
            .chain(self.sketches.values().map(|sketch| sketch.sheet))
            .collect()
    }

    /// The sheets of which something differs from another schematic: what is
    /// on them, or their own names.
    pub fn sheets_changed(&self, other: &Schematic) -> HashSet<Uuid> {
        fn compare<T: PartialEq>(
            all: [&BTreeMap<Uuid, T>; 2],
            sheet: impl Fn(&T) -> Uuid,
            found: &mut HashSet<Uuid>,
        ) {
            for [one, two] in [all, [all[1], all[0]]] {
                let changed = one
                    .iter()
                    .filter(|(id, object)| two.get(id) != Some(object));
                found.extend(changed.map(|(_, object)| sheet(object)));
            }
        }
        let known = |all: &Schematic, sheet: &&Sheet| all.sheets.contains(sheet);
        let own = self.sheets.iter().filter(|sheet| !known(other, sheet));
        let others = other.sheets.iter().filter(|sheet| !known(self, sheet));
        let mut found = own.chain(others).map(|sheet| sheet.id).collect();
        compare([&self.symbols, &other.symbols], |it| it.sheet, &mut found);
        compare([&self.wires, &other.wires], |it| it.sheet, &mut found);
        compare([&self.labels, &other.labels], |it| it.sheet, &mut found);
        let marks = [&self.no_connects, &other.no_connects];
        compare(marks, |it| it.sheet, &mut found);
        compare([&self.sketches, &other.sketches], |it| it.sheet, &mut found);
        found
    }

    /// The IDs of everything on it.
    pub fn ids(&self) -> impl Iterator<Item = Uuid> {
        (self.symbols.keys())
            .chain(self.wires.keys())
            .chain(self.labels.keys())
            .chain(self.no_connects.keys())
            .chain(self.sketches.keys())
            .copied()
    }
}

/// A symbol placed on a schematic.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedSymbol {
    /// The sheet it is on.
    pub sheet: Uuid,
    /// Which library symbol it is, such as `R_0603/Resistor/0603`.
    pub lib: Option<String>,
    /// Reference designator, such as `R1`.
    pub reference: String,
    /// Value shown beside the part, such as `330`.
    pub value: String,
    /// Footprint to use instead of the one of the library symbol.
    pub footprint: Option<String>,
    /// Position of the symbol's origin.
    pub at: Point,
    /// Rotation in millidegrees, below `360_000`, counter-clockwise on the
    /// screen.
    pub turn: u32,
    /// Whether the drawing is mirrored left to right, before it is turned.
    pub flip: bool,
}

impl PlacedSymbol {
    /// Where a point of the symbol's drawing lies on the sheet. Returns `None`
    /// if the symbol is not turned by a multiple of 90 degrees.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{FIRST_SHEET, PlacedSymbol, Point};
    ///
    /// let symbol = PlacedSymbol {
    ///     sheet: FIRST_SHEET,
    ///     lib: None,
    ///     reference: "R1".into(),
    ///     value: String::new(),
    ///     footprint: None,
    ///     at: Point { x: 10, y: 10 },
    ///     turn: 90_000,
    ///     flip: false,
    /// };
    /// // A point to the right of the origin turns to above it.
    /// assert_eq!(symbol.place(Point { x: 2, y: 0 }), Some(Point { x: 10, y: 8 }));
    /// ```
    pub fn place(&self, point: Point) -> Option<Point> {
        let Point { x, y } = point;
        let x = if self.flip { x.saturating_neg() } else { x };
        let (x, y) = match self.turn {
            0 => (x, y),
            90_000 => (y, x.saturating_neg()),
            180_000 => (x.saturating_neg(), y.saturating_neg()),
            270_000 => (y.saturating_neg(), x),
            _ => return None,
        };
        Some(Point {
            x: self.at.x.saturating_add(x),
            y: self.at.y.saturating_add(y),
        })
    }
}

/// A straight connection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wire {
    /// The sheet it is on.
    pub sheet: Uuid,
    /// One end.
    pub from: Point,
    /// The other end.
    pub to: Point,
}

impl Wire {
    /// Whether `point` lies on the wire, its ends included.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{FIRST_SHEET, Point, Wire};
    ///
    /// let wire = Wire {
    ///     sheet: FIRST_SHEET,
    ///     from: Point { x: 0, y: 0 },
    ///     to: Point { x: 4, y: 2 },
    /// };
    /// assert!(wire.contains(Point { x: 2, y: 1 }));
    /// assert!(!wire.contains(Point { x: 2, y: 2 }));
    /// ```
    pub fn contains(&self, point: Point) -> bool {
        let (a, b) = (self.from, self.to);
        let within = |value: i64, a: i64, b: i64| (a.min(b)..=a.max(b)).contains(&value);
        // Within the bounds of the wire the two products have the same sign,
        // so comparing their sizes is enough. Any two coordinates are less
        // than 2^64 apart, so neither product overflows.
        let product = |a: u64, b: u64| u128::from(a) * u128::from(b);
        within(point.x, a.x, b.x)
            && within(point.y, a.y, b.y)
            && product(a.x.abs_diff(b.x), a.y.abs_diff(point.y))
                == product(a.y.abs_diff(b.y), a.x.abs_diff(point.x))
    }
}

/// What a label stands for, written like `:kind power`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelKind {
    /// A signal of one sheet. It is the kind of a label that names none.
    Signal,
    /// A signal that has this name on every sheet.
    Global,
    /// A supply rail, drawn as a power symbol. It is the same on every sheet.
    Power,
    /// Ground, drawn as a ground symbol. It is the same on every sheet.
    Ground,
}

impl LabelKind {
    /// Whether the name means the same net on every sheet.
    pub fn is_global(self) -> bool {
        self != LabelKind::Signal
    }
}

/// A name for the net at a point. Nets with labels of one name are one net, if
/// they are on one sheet or the labels are for all sheets.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// The sheet it is on.
    pub sheet: Uuid,
    /// The name, not empty.
    pub name: String,
    /// What it stands for.
    pub kind: LabelKind,
    /// Where it is attached.
    pub at: Point,
}

/// A mark on a pin that is not to be connected.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoConnect {
    /// The sheet it is on.
    pub sheet: Uuid,
    /// The end of the pin.
    pub at: Point,
}

/// A text or a figure on the schematic that connects nothing, such as a note
/// or a frame around some parts.
#[derive(Debug, Clone, PartialEq)]
pub struct Sketch {
    /// The sheet it is on.
    pub sheet: Uuid,
    /// What is drawn. A width of zero is that of the other lines.
    pub ink: Ink,
}
