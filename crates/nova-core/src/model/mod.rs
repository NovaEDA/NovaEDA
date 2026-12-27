//! The design: a project with its schematic and board.

mod board;
mod bom;
mod bundle;
mod custom;
mod dimension;
mod exception;
mod heading;
mod project;
mod rules;
mod schematic;
mod simulation;
mod swaps;
mod variant;

pub use board::{
    Barred, Board, Caption, Drawing, Hatch, Joint, Keepout, Layer, Part, Plane, Side, Track, Via,
    Zone,
};
pub use bom::{
    BUILT_IN_COLUMNS, BomColumn, BomLayout, FOOTPRINT, MAKER, PART_NUMBER, QUANTITY, REFERENCES,
    SYMBOL, VALUE, is_field_name,
};
pub use bundle::{Bundle, BundleNames, Bundles};
pub use custom::{CustomRule, Kind, Quantity, Span, Thing, Which};
pub use dimension::{Dimension, Measure};
pub use exception::{Exception, Level, Levels};
pub use heading::{Frame, Heading};
pub use project::{Libraries, Project};
pub use rules::{Limits, Making, NetClass, Rules, Sizes, Teardrops, is_name_like};
pub(crate) use schematic::hashed_id;
pub use schematic::{
    Block, BlockPin, FIRST_SHEET, Fields, Label, LabelKind, NoConnect, PlacedSymbol, PlacedUnit,
    Schematic, Sheet, Sketch, Wire,
};
pub use simulation::{Analysis, Plain, Role, Simulation, Source, Spice};
pub use swaps::Swaps;
pub use variant::{Build, Variant, Variation, variant_commands};
