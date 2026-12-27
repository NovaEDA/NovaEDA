//! The schematic: placed symbols, the wires between them, and the marks that
//! say how they are connected.

use std::collections::{BTreeMap, HashSet};

use uuid::Uuid;

use super::bom::BomLayout;
use super::bundle::Bundles;
use super::exception::{Exception, Levels};
use super::heading::{Frame, Heading};
use super::simulation::{Simulation, Spice};
use super::swaps::Swaps;
use super::variant::{Build, Variant};
use crate::units::Point;
use crate::{Ink, Size, free_file_name};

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
    /// The versions of the design that are built with other parts. As the list
    /// of the sheets, they are kept in the project file.
    pub variants: Vec<Variant>,
    /// The simulations of the design, which are kept there too.
    pub simulations: Vec<Simulation>,
    /// The parts on the sheet.
    pub symbols: BTreeMap<Uuid, PlacedSymbol>,
    /// The further units of parts that are drawn in pieces.
    pub units: BTreeMap<Uuid, PlacedUnit>,
    /// The connections between them.
    pub wires: BTreeMap<Uuid, Wire>,
    /// Lines that stand for several nets at once. Wires end on them, and a
    /// label such as `D[0..7]` says [which nets](crate::bus_members).
    pub buses: BTreeMap<Uuid, Wire>,
    /// Names given to nets, which also join the nets of one name.
    pub labels: BTreeMap<Uuid, Label>,
    /// Pins that are left unconnected on purpose.
    pub no_connects: BTreeMap<Uuid, NoConnect>,
    /// Other sheets that are a part of this one.
    pub blocks: BTreeMap<Uuid, Block>,
    /// Texts and figures for the reader.
    pub sketches: BTreeMap<Uuid, Sketch>,
    /// Which of these go together.
    pub groups: Bundles,
    /// What is against the electrical rules and fine as it is. It is about the
    /// whole design and kept in the file of the first sheet.
    pub exceptions: BTreeMap<Uuid, Exception>,
    /// How bad it is to be against some of these rules. It is kept there too.
    pub levels: Levels,
    /// How the bill of materials is laid out.
    pub bom: BomLayout,
    /// What is written in the title block of its sheets.
    pub heading: Heading,
}

impl Default for Schematic {
    fn default() -> Self {
        Schematic {
            sheets: vec![Sheet {
                id: FIRST_SHEET,
                name: String::new(),
                file: String::new(),
                frame: None,
            }],
            variants: Vec::new(),
            simulations: Vec::new(),
            symbols: BTreeMap::new(),
            units: BTreeMap::new(),
            wires: BTreeMap::new(),
            buses: BTreeMap::new(),
            labels: BTreeMap::new(),
            no_connects: BTreeMap::new(),
            blocks: BTreeMap::new(),
            sketches: BTreeMap::new(),
            groups: Bundles::new(),
            exceptions: BTreeMap::new(),
            levels: Levels::new(),
            bom: BomLayout::default(),
            heading: Heading::default(),
        }
    }
}

/// Does the same with everything that is on sheets.
macro_rules! each_map {
    ($do:ident!($($given:tt)*)) => {
        $do!($($given)*; symbols);
        $do!($($given)*; units);
        $do!($($given)*; wires);
        $do!($($given)*; buses);
        $do!($($given)*; labels);
        $do!($($given)*; no_connects);
        $do!($($given)*; blocks);
        $do!($($given)*; sketches);
        $do!($($given)*; groups);
    };
}

/// An ID made from bytes, which is always the same for them.
pub(crate) fn hashed_id(bytes: impl IntoIterator<Item = u8>) -> Uuid {
    // FNV-1a with 128 bits, which spreads names that are much alike.
    let hash = (bytes.into_iter()).fold(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d, |hash, byte| {
        (hash ^ u128::from(byte)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b)
    });
    uuid::Builder::from_custom_bytes(u128::to_be_bytes(hash)).into_uuid()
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
    /// The paper that it is drawn on, if it is on one.
    pub frame: Option<Frame>,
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
        Sheet {
            id: hashed_id(file.bytes()),
            name: name.into(),
            file,
            frame: None,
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

    /// What is on one sheet, as a schematic of that sheet alone. What is about
    /// the whole design is left out.
    pub fn page(&self, sheet: Uuid) -> Schematic {
        let mut page = Schematic {
            sheets: self.sheet(sheet).cloned().into_iter().collect(),
            ..Schematic::default()
        };
        macro_rules! take {
            (; $map:ident) => {
                let found = self.$map.iter().filter(|(_, object)| object.sheet == sheet);
                page.$map = found.map(|(id, object)| (*id, object.clone())).collect();
            };
        }
        each_map!(take!());
        page
    }

    /// Puts everything of another schematic on the sheet `sheet` of this one.
    /// The sheets of the other one are not looked at, and neither is what is
    /// about its whole design.
    pub fn add_page(&mut self, sheet: Uuid, page: Schematic) {
        macro_rules! put {
            (; $map:ident) => {
                self.$map
                    .extend(page.$map.into_iter().map(|(id, mut object)| {
                        object.sheet = sheet;
                        (id, object)
                    }));
            };
        }
        each_map!(put!());
    }

    /// The same with other IDs.
    pub(crate) fn with_ids(self, new: impl Fn(Uuid) -> Uuid) -> Schematic {
        let mut all = Schematic {
            sheets: self.sheets,
            variants: self.variants,
            ..Schematic::default()
        };
        macro_rules! put {
            (; $map:ident) => {
                let objects = self.$map.into_iter();
                all.$map = objects.map(|(id, object)| (new(id), object)).collect();
            };
        }
        each_map!(put!());
        for group in all.groups.values_mut() {
            let members = std::mem::take(&mut group.members);
            group.members = members.into_iter().map(&new).collect();
        }
        all
    }

    /// The sheet that something is on, if there is anything with this ID.
    pub fn sheet_of(&self, id: Uuid) -> Option<Uuid> {
        let mut found = None;
        macro_rules! look {
            (; $map:ident) => {
                found = found.or_else(|| self.$map.get(&id).map(|object| object.sheet));
            };
        }
        each_map!(look!());
        found
    }

    /// The sheets that something is on.
    pub fn sheets_in_use(&self) -> HashSet<Uuid> {
        let mut found = HashSet::new();
        macro_rules! note {
            (; $map:ident) => {
                found.extend(self.$map.values().map(|object| object.sheet));
            };
        }
        each_map!(note!());
        found
    }

    /// The sheets of which something differs from another schematic: what is
    /// on them or kept in their files, or their own names.
    pub fn sheets_changed(&self, other: &Schematic) -> HashSet<Uuid> {
        let known = |all: &Schematic, sheet: &&Sheet| all.sheets.contains(sheet);
        let own = self.sheets.iter().filter(|sheet| !known(other, sheet));
        let others = other.sheets.iter().filter(|sheet| !known(self, sheet));
        let mut found: HashSet<Uuid> = own.chain(others).map(|sheet| sheet.id).collect();
        macro_rules! compare {
            (; $map:ident) => {
                for (one, two) in [(self, other), (other, self)] {
                    let changed =
                        (one.$map.iter()).filter(|(id, object)| two.$map.get(id) != Some(object));
                    found.extend(changed.map(|(_, object)| object.sheet));
                }
            };
        }
        each_map!(compare!());
        if (&self.exceptions, &self.levels) != (&other.exceptions, &other.levels) {
            found.insert(FIRST_SHEET);
        }
        found
    }

    /// The IDs of everything on its sheets, and of the groups there.
    pub fn ids(&self) -> impl Iterator<Item = Uuid> {
        (self.symbols.keys())
            .chain(self.units.keys())
            .chain(self.wires.keys())
            .chain(self.buses.keys())
            .chain(self.labels.keys())
            .chain(self.no_connects.keys())
            .chain(self.blocks.keys())
            .chain(self.sketches.keys())
            .chain(self.groups.keys())
            .copied()
    }
}

/// Texts about a part, by their names.
pub type Fields = BTreeMap<String, String>;

/// A symbol placed on a schematic.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlacedSymbol {
    /// The sheet it is on.
    pub sheet: Uuid,
    /// Which library symbol it is, such as `R_0603/Resistor/0603`.
    pub lib: Option<String>,
    /// Which unit of a part in several pieces is here. `None` is the first
    /// one, or all of a part in one piece. The others are [`PlacedUnit`]s.
    pub unit: Option<String>,
    /// Reference designator, such as `R1`.
    pub reference: String,
    /// Value shown beside the part, such as `330`.
    pub value: String,
    /// Footprint to use instead of the one of the library symbol.
    pub footprint: Option<String>,
    /// What else is said about the part, such as its [maker](super::MAKER),
    /// each by a name. It counts more than what the library symbol says.
    pub fields: Fields,
    /// Position of the symbol's origin.
    pub at: Point,
    /// Rotation in millidegrees, below `360_000`, counter-clockwise on the
    /// screen.
    pub turn: u32,
    /// Whether the drawing is mirrored left to right, before it is turned.
    pub flip: bool,
    /// Whether the part is put on the board, and what is different in
    /// [variants](Variant) of the design.
    pub build: Build,
    /// What it is in a simulation. What it does not say is as the library
    /// symbol says.
    pub spice: Spice,
    /// The pins that are where the library symbol has others.
    pub swaps: Swaps,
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
    ///     unit: None,
    ///     reference: "R1".into(),
    ///     value: String::new(),
    ///     footprint: None,
    ///     at: Point { x: 10, y: 10 },
    ///     turn: 90_000,
    ///     flip: false,
    ///     build: Default::default(),
    ///     spice: Default::default(),
    ///     swaps: Default::default(),
    ///     fields: Default::default(),
    /// };
    /// // A point to the right of the origin turns to above it.
    /// assert_eq!(symbol.place(Point { x: 2, y: 0 }), Some(Point { x: 10, y: 8 }));
    /// ```
    pub fn place(&self, point: Point) -> Option<Point> {
        place(point, self.at, self.turn, self.flip)
    }

    /// The same part with another unit of it in its place, where that one is.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{FIRST_SHEET, Id, PlacedSymbol, PlacedUnit, Point};
    ///
    /// let symbol = PlacedSymbol { reference: "U1".into(), ..Default::default() };
    /// let unit = PlacedUnit {
    ///     sheet: FIRST_SHEET,
    ///     symbol: Id::from_u128(1),
    ///     unit: "B".into(),
    ///     at: Point { x: 50, y: 0 },
    ///     turn: 0,
    ///     flip: false,
    /// };
    /// let shown = symbol.as_unit(&unit);
    /// assert_eq!((shown.unit.as_deref(), shown.at.x), (Some("B"), 50));
    /// assert_eq!(shown.reference, "U1");
    /// ```
    #[must_use]
    pub fn as_unit(&self, unit: &PlacedUnit) -> PlacedSymbol {
        PlacedSymbol {
            sheet: unit.sheet,
            unit: Some(unit.unit.clone()),
            at: unit.at,
            turn: unit.turn,
            flip: unit.flip,
            ..self.clone()
        }
    }
}

/// Where a point of a drawing lies on the sheet that it is placed on.
fn place(point: Point, at: Point, turn: u32, flip: bool) -> Option<Point> {
    let Point { x, y } = point;
    let x = if flip { x.saturating_neg() } else { x };
    let (x, y) = match turn {
        0 => (x, y),
        90_000 => (y, x.saturating_neg()),
        180_000 => (x.saturating_neg(), y.saturating_neg()),
        270_000 => (y.saturating_neg(), x),
        _ => return None,
    };
    Some(Point {
        x: at.x.saturating_add(x),
        y: at.y.saturating_add(y),
    })
}

/// A further unit of a part that is placed apart from its symbol. All that is
/// said about the part is in the symbol, which can be on another sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedUnit {
    /// The sheet it is on.
    pub sheet: Uuid,
    /// The symbol of the part.
    pub symbol: Uuid,
    /// The name of the unit in the library symbol, such as `B`.
    pub unit: String,
    /// Position of the unit's origin.
    pub at: Point,
    /// Rotation, as of a [`PlacedSymbol`].
    pub turn: u32,
    /// Whether the drawing is mirrored left to right, before it is turned.
    pub flip: bool,
}

impl PlacedUnit {
    /// Where a point of the unit's drawing lies on the sheet, as
    /// [`PlacedSymbol::place`].
    pub fn place(&self, point: Point) -> Option<Point> {
        place(point, self.at, self.turn, self.flip)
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LabelKind {
    /// A signal of one sheet. It is the kind of a label that names none.
    Signal,
    /// A signal that has this name on every sheet.
    Global,
    /// A supply rail, drawn as a power symbol. It is the same on every sheet.
    Power,
    /// Ground, drawn as a ground symbol. It is the same on every sheet.
    Ground,
    /// A signal of one sheet that leads to the pin of this name of each block
    /// that shows the sheet.
    Port,
}

impl LabelKind {
    /// Whether the name means the same net on every sheet.
    pub fn is_global(self) -> bool {
        !matches!(self, LabelKind::Signal | LabelKind::Port)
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

/// Another sheet that is a part of the one the block is on. A sheet can be shown
/// by several blocks; it is then in the design as often.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// The sheet it is on.
    pub sheet: Uuid,
    /// The file of the sheet that it shows, as [`Sheet::file`].
    pub file: String,
    /// What it is called, such as `Left`. It may be empty.
    pub name: String,
    /// Its top left corner.
    pub at: Point,
    /// How large it is drawn.
    pub size: Size,
    /// Where wires outside are connected to labels inside.
    pub pins: Vec<BlockPin>,
    /// References that symbols have when they are reached through this block, if
    /// not those that the symbols name themselves. Each is found by the blocks
    /// inside of this one that lead to the symbol, and then the symbol.
    pub references: BTreeMap<Vec<Uuid>, String>,
    /// Whether all in it is put on the board, in the design and its
    /// [variants](Variant).
    pub build: Build,
}

/// A pin of a [`Block`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockPin {
    /// The name of the [ports](LabelKind::Port) that it leads to.
    pub name: String,
    /// Where it is on the sheet, on an edge of the block.
    pub at: Point,
}

impl Block {
    /// The corner across from [`Block::at`].
    pub fn end(&self) -> Point {
        Point {
            x: self.at.x.saturating_add(self.size.width),
            y: self.at.y.saturating_add(self.size.height),
        }
    }

    /// The same block with its corner at another place. Its pins go along.
    pub fn moved_to(mut self, at: Point) -> Block {
        for pin in &mut self.pins {
            pin.at = Point {
                x: (pin.at.x.saturating_sub(self.at.x)).saturating_add(at.x),
                y: (pin.at.y.saturating_sub(self.at.y)).saturating_add(at.y),
            };
        }
        self.at = at;
        self
    }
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
