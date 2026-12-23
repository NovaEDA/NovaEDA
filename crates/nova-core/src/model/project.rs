//! A whole design: what an editor works on.

use crate::{Board, Footprint, Id, ModuleLibrary, Schematic, SymbolLibrary};

/// A design in memory, with the libraries it takes its parts from.
///
/// It holds no paths. `nova-parser` reads it from a project folder.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Project {
    /// Identifier of the project. It stays the same if the project is renamed.
    pub id: Id,
    /// Name of the project.
    pub name: String,
    /// The schematic.
    pub schematic: Schematic,
    /// The printed circuit board.
    pub board: Board,
    /// The parts that can be used.
    pub libraries: Libraries,
}

/// The libraries of a project. No two of one kind have the same name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Libraries {
    /// From `.nva_sym` files.
    pub symbols: Vec<SymbolLibrary>,
    /// From `.nva_fp` files.
    pub footprints: Vec<Footprint>,
    /// The modules of all `.nva_mod` files.
    pub modules: ModuleLibrary,
}
