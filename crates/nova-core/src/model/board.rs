//! The printed circuit board: its outline, parts and tracks.

use std::collections::BTreeMap;

use uuid::Uuid;

use crate::Area;
use crate::units::Point;

/// A side of the board, written like `:side top`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    /// The front.
    Top,
    /// The back.
    Bottom,
}

impl Side {
    /// The other side.
    pub fn other(self) -> Self {
        match self {
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
        }
    }
}

/// A layer of copper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Layer {
    /// The one on the front.
    Top,
    /// One inside of the board, counted from `1` below the front.
    Inner(u8),
    /// The one on the back.
    Bottom,
}

impl From<Side> for Layer {
    fn from(side: Side) -> Self {
        match side {
            Side::Top => Layer::Top,
            Side::Bottom => Layer::Bottom,
        }
    }
}

/// The contents of one `.nva_pcb` file. An ID is used by one object only.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Board {
    /// The rectangle the board is cut to.
    pub outline: Option<Area>,
    /// The parts placed on the board.
    pub parts: BTreeMap<Uuid, Part>,
    /// The copper connections.
    pub tracks: BTreeMap<Uuid, Track>,
}

/// A part placed on the board.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// ID of the schematic symbol this part stands for.
    pub symbol: Option<Uuid>,
    /// Name of the footprint.
    pub footprint: Option<String>,
    /// Reference designator, such as `R1`.
    pub reference: String,
    /// Position of the footprint's origin.
    pub at: Point,
    /// Rotation in millidegrees, below `360_000`.
    pub turn: u32,
    /// The side the part is mounted on.
    pub side: Side,
}

/// A straight piece of copper.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    /// One end.
    pub from: Point,
    /// The other end.
    pub to: Point,
    /// Width in nanometers, more than zero.
    pub width: i64,
    /// The layer it is on.
    pub side: Side,
}
