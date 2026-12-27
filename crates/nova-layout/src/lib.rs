//! The board editor, without its screen: what is drawn and what the user can
//! do to it.
//!
//! All copper is made of [`Blob`]s, and everything that is shown of [`Mark`]s.
//! A [`FootprintEditor`] holds one footprint of a library that is being drawn.

mod board;
mod check;
mod copper;
mod draw;
pub mod fab;
mod footprint;
mod join;
mod letters;
mod look;
pub mod packages;
mod shape;
mod step;
mod update;

pub use board::{
    ArrayError, BoardEditor, BoardItem, BoardKind, BoardMark, BoardTool, Dragged, DrawnAs,
    Explained, FanOut, Fanned, LengthGoal, NetRow, PadId, PairRoute, Preview, Route, RouteMode,
    Scene, Standing, Step, Trails, Tuning, Twin, copy_layout, films_of, object_of, twins,
};
pub use check::{Fault, Rule, drc, drc_exception, review_drc, review_faults};
pub use copper::{
    Air, Bore, By, Copper, Demand, Fill, Filler, Layers, Links, Metal, NetLength, Owner, fill,
    net_lengths,
};
pub use draw::{Figure, Film, Mark, Place, area_of, drill, footprint_marks, land, track_mark};
pub use footprint::{FootprintEditor, FootprintError, FootprintTool, Piece, PieceId};
pub use join::{JoinError, board_of, check_layers, join_board};
pub use letters::{letters, letters_on};
pub use look::{Bulk, Cover, Look, Wall};
pub use shape::{Blob, Gap, Island};
pub use step::{StepBoard, StepOptions, board_step};
pub use update::{BoardUpdate, Change, UpdateOptions, caption_of, update_board};
