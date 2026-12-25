//! What differs between two states of a design, and putting the changes of two
//! people together.
//!
//! Objects are told apart by their id, not by where they stand in a file. So a
//! symbol that was moved is one change, and two people who each changed a part
//! of the design get both changes.

mod diff;
mod lists;
mod merge;
mod objects;
mod on_board;

pub use diff::{Change, ChangeKind, PropertyChange, diff_boards, diff_schematics};
pub use merge::{Conflict, Merged, merge_boards, merge_schematics};
