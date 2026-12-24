//! The board editor, without its screen: what is drawn and what the user can
//! do to it.
//!
//! All copper is made of [`Blob`]s, and everything that is shown of [`Mark`]s.
//! A [`FootprintEditor`] holds one footprint of a library that is being drawn.

mod copper;
mod draw;
mod footprint;
mod shape;

pub use copper::{Air, Bore, Copper, Fill, Filler, Layers, Links, Metal, Owner, fill};
pub use draw::{Figure, Film, Mark, Place, area_of, drill, footprint_marks, land};
pub use footprint::{FootprintEditor, FootprintError, FootprintTool, Piece, PieceId};
pub use shape::{Blob, Gap, Island};
