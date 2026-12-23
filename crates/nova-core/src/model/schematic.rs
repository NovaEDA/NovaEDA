//! The schematic: placed symbols, the wires between them, and the marks that
//! say how they are connected.

use std::collections::BTreeMap;

use uuid::Uuid;

use crate::units::Point;

/// The contents of one `.nva_sch` file. An ID is used by one object only.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Schematic {
    /// The parts on the sheet.
    pub symbols: BTreeMap<Uuid, PlacedSymbol>,
    /// The connections between them.
    pub wires: BTreeMap<Uuid, Wire>,
    /// Names given to nets, which also join the nets of one name.
    pub labels: BTreeMap<Uuid, Label>,
    /// Pins that are left unconnected on purpose.
    pub no_connects: BTreeMap<Uuid, NoConnect>,
}

/// A symbol placed on a schematic.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedSymbol {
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
    /// use nova_core::{PlacedSymbol, Point};
    ///
    /// let symbol = PlacedSymbol {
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
    /// One end.
    pub from: Point,
    /// The other end.
    pub to: Point,
}

/// What a label stands for, written like `:kind power`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelKind {
    /// A signal. It is the kind of a label that names none.
    Signal,
    /// A supply rail, drawn as a power symbol.
    Power,
    /// Ground, drawn as a ground symbol.
    Ground,
}

/// A name for the net at a point. Nets with labels of one name are one net.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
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
    /// The end of the pin.
    pub at: Point,
}
