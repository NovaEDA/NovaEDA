//! The design: a project with its schematic and board.

mod board;
mod project;
mod schematic;

pub use board::{Board, Part, Side, Track};
pub use project::{Libraries, Project};
pub use schematic::{Label, LabelKind, NoConnect, PlacedSymbol, Schematic, Wire};
