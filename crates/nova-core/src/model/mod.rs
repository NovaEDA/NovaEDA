//! The design: a project with its schematic and board.

mod board;
mod custom;
mod dimension;
mod project;
mod rules;
mod schematic;
mod variant;

pub use board::{
    Barred, Board, Caption, Drawing, Joint, Keepout, Layer, Part, Plane, Side, Track, Via, Zone,
};
pub use custom::{CustomRule, Kind, Quantity, Span, Thing, Which};
pub use dimension::{Dimension, Measure};
pub use project::{Libraries, Project};
pub use rules::{Limits, Making, NetClass, Rules, Sizes, Teardrops, is_name_like};
pub(crate) use schematic::hashed_id;
pub use schematic::{
    Block, BlockPin, FIRST_SHEET, Label, LabelKind, NoConnect, PlacedSymbol, Schematic, Sheet,
    Sketch, Wire,
};
pub use variant::{Build, Variant, Variation, variant_commands};
