//! The desktop editor of Nova.
//!
//! What the editor does to a design is in
//! [`nova_schematic::Editor`]; this crate is the windows around it: the files,
//! the menus and panels, and the surfaces on which the schematic and the board
//! are drawn.

mod app;
mod board;
mod canvas;
mod chooser;
mod details;
mod document;
mod find;
mod footprint;
mod keys;
mod language;
pub mod library;
mod panels;
mod plots;
mod popup;
mod ruler;
mod scene;
mod settings;
mod simulation;
mod spice;
mod symbol;

pub use app::{Desktop, Export, NovaApp, Window};
pub use document::{Document, Lost, Piece, Recent, config_folder};
pub use language::Texts;
