//! The schematic: placed symbols and the wires between them.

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
    /// Position of the symbol's origin.
    pub at: Point,
    /// Rotation in millidegrees, below `360_000`, counter-clockwise on the
    /// screen.
    pub turn: u32,
}

/// A straight connection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wire {
    /// One end.
    pub from: Point,
    /// The other end.
    pub to: Point,
}
