//! The schematic editor, without its screen: what is drawn and what the user
//! can do to it.
//!
//! [`draw`] turns a schematic into lines, circles and texts, which
//! [`to_svg`], [`to_pdf`] and the editor's canvas all show the same way.

mod draw;
mod pdf;
mod svg;
pub mod text;

pub use draw::{Anchor, Drawing, Figure, Item, Layer, draw, symbol_items};
pub use pdf::to_pdf;
pub use svg::to_svg;

/// The symbol library that a new project starts with, named `std`.
pub const DEFAULT_SYMBOLS: &str = include_str!("../symbols/std.nva_sym");
