//! The parts a design can use: symbols, footprints and modules of both.

mod footprint;
mod module;
mod number;
mod symbol;

pub use footprint::{Footprint, Hole, Land, LandKind, LandShape, SOLID_ENDINGS};
pub use module::{Module, ModuleLibrary};
pub use number::{is_pin_number, next_pin_number};
pub use symbol::{
    Direction, Entry, Field, Group, Link, LinkKind, Order, Pin, PinKind, PlaceError, Shape,
    SymbolInfo, SymbolLibrary, SymbolUnit,
};
