//! The design: a project with its schematic and board.

mod board;
mod dimension;
mod project;
mod rules;
mod schematic;

pub use board::{
    Barred, Board, Caption, Drawing, Joint, Keepout, Layer, Part, Plane, Side, Track, Via, Zone,
};
pub use dimension::{Dimension, Measure};
pub use project::{Libraries, Project};
pub use rules::{Limits, Making, NetClass, Rules, Sizes};
pub use schematic::{
    FIRST_SHEET, Label, LabelKind, NoConnect, PlacedSymbol, Schematic, Sheet, Sketch, Wire,
};
