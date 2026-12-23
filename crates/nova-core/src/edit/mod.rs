//! Changing a design so that every change can be taken back.

mod command;
mod history;

pub use command::{Command, CommandError, Object};
pub use history::History;
