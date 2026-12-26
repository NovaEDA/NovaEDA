//! The design: a project with its schematic and board.

mod board;
mod custom;
mod dimension;
mod exception;
mod project;
mod rules;
mod schematic;
mod simulation;
mod variant;

pub use board::{
    Barred, Board, Caption, Drawing, Joint, Keepout, Layer, Part, Plane, Side, Track, Via, Zone,
};
pub use custom::{CustomRule, Kind, Quantity, Span, Thing, Which};
pub use dimension::{Dimension, Measure};
pub use exception::{Exception, Level, Levels};
pub use project::{Libraries, Project};
pub use rules::{Limits, Making, NetClass, Rules, Sizes, Teardrops, is_name_like};
pub(crate) use schematic::hashed_id;
pub use schematic::{
    Block, BlockPin, FIRST_SHEET, Label, LabelKind, NoConnect, PlacedSymbol, Schematic, Sheet,
    Sketch, Wire,
};
pub use simulation::{Analysis, Plain, Role, Simulation, Source, Spice};
pub use variant::{Build, Variant, Variation, variant_commands};
