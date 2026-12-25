//! The desktop editor of Nova.
//!
//! What the editor does to a design is in
//! [`nova_schematic::Editor`]; this crate is the window around it: the files,
//! the menus and panels, and the sheet on which the schematic is drawn.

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
mod panels;
mod plots;
mod popup;
mod ruler;
mod scene;
mod settings;
mod simulation;
mod spice;
mod symbol;

pub use app::{Export, NovaApp};
pub use document::{Document, Lost, Recent, config_folder};
pub use language::Texts;
