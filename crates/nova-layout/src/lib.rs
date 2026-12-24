//! The board editor, without its screen: what is drawn and what the user can
//! do to it.
//!
//! All copper is made of [`Blob`]s, and everything that is shown of [`Mark`]s.
//! A [`FootprintEditor`] holds one footprint of a library that is being drawn.

mod blob;
mod draw;
mod footprint;

pub use blob::{Blob, Gap};
pub use draw::{Figure, Film, Mark, Place, area_of, drill, footprint_marks, land};
pub use footprint::{FootprintEditor, FootprintError, FootprintTool, Piece, PieceId};
