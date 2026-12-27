//! The schematic editor, without its screen: what is drawn and what the user
//! can do to it.
//!
//! [`draw()`] turns a schematic into lines, circles and texts, which
//! [`to_svg`], [`to_pdf`] and the editor's canvas all show the same way.
//!
//! An [`Editor`] holds a design being edited: what is selected, what was
//! copied, the [`Tool`] in hand and the named steps that can be undone. A
//! [`SymbolEditor`] does the same for one symbol of a library.

mod draw;
mod editor;
mod frame;
mod highlight;
mod pdf;
mod pick;
mod svg;
mod symbol;
mod tool;

pub use draw::{Anchor, Drawing, Figure, Item, Layer, draw, draw_sheets, symbol_items};
pub use editor::{
    EditError, Editor, Excerpt, GRID, Joined, Joining, LeadEnd, Leads, Led, PartTexts, PartUnit,
    PinStep, SIMULATIONS_STEP, SheetKind,
};
pub use highlight::Highlight;
pub use nova_core::paper::TooLarge;
pub use nova_core::snap;
pub use pdf::to_pdf;
pub use svg::to_svg;
pub use symbol::{FINE_GRID, PinLine, SymbolEditor, SymbolError, SymbolTool, read_pin_lines};
pub use tool::Tool;

/// The symbol library that a new project starts with, named `std`.
pub const DEFAULT_SYMBOLS: &str = include_str!("../symbols/std.nva_sym");
