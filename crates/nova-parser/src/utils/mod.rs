//! Helpers shared by the parsers of every Nova file type.
//!
//! | Module | Use it for |
//! |---|---|
//! | [`units`] | Converting lengths and angles between text and integers |
//! | [`path`] | Checking names and paths, and making paths relative |
//! | [`fs`] | Writing files without damaging existing ones, and locking them |
//! | [`open`] | Showing a linked document without running it |
//! | [`text`] | Writing and reading quoted strings in S-expression files |
//! | [`reference`](mod@reference) | Numbering and sorting parts such as `R1`, `R2`, `R10` |

pub mod fs;
pub mod open;
pub(crate) mod parallel;
pub mod path;
pub mod text;

pub use nova_core::{reference, units};
