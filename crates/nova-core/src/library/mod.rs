//! The parts a design can use: symbols, footprints and modules of both.

mod footprint;
mod module;
mod symbol;

pub use footprint::{Area, Footprint, Ink, Land, LandKind, LandShape, Size};
pub use module::{Module, ModuleLibrary};
pub use symbol::{
    Direction, Entry, Field, Group, Link, LinkKind, Order, Pin, PinKind, PlaceError, Shape,
    SymbolInfo, SymbolLibrary,
};
