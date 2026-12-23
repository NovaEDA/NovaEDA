//! The data of a Nova design and what can be done with it.
//!
//! This crate knows nothing about files or screens. `nova-parser` reads and
//! writes the files, and the editors show them.

mod library;
mod model;
pub mod reference;
pub mod units;

pub use library::{
    Area, Direction, Entry, Field, Footprint, Group, Ink, Land, LandKind, LandShape, Link,
    LinkKind, Module, ModuleLibrary, Order, Pin, PinKind, Shape, Size, SymbolInfo, SymbolLibrary,
};
pub use model::{Board, Libraries, Part, PlacedSymbol, Project, Schematic, Side, Track, Wire};
pub use units::Point;

/// The identifier of an object in a design. It stays the same when the object
/// is moved or renamed.
pub type Id = uuid::Uuid;
