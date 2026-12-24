//! A whole design: what an editor works on.

use crate::{Board, Footprint, Id, ModuleLibrary, Schematic, SymbolInfo, SymbolLibrary};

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

impl Libraries {
    /// Returns the symbol that `:lib` names, such as `basic/Resistor/0603`,
    /// with what it takes over from its groups. The first part of the name is a
    /// symbol library or a module.
    pub fn symbol(&self, lib: &str) -> Option<SymbolInfo> {
        let from_library = lib.split_once('/').and_then(|(name, path)| {
            let library = self.symbols.iter().find(|library| library.name == name)?;
            library.resolve(path)
        });
        from_library.or_else(|| self.modules.resolve(lib).map(|(_, symbol)| symbol))
    }

    /// Every footprint: those of the footprint files first, then those of the
    /// modules.
    pub fn all_footprints(&self) -> impl Iterator<Item = &Footprint> {
        let modules = self.modules.modules.iter();
        (self.footprints.iter()).chain(modules.map(|module| &module.footprint))
    }

    /// Returns the footprint of this name, the first one if there are several.
    pub fn footprint(&self, name: &str) -> Option<&Footprint> {
        (self.all_footprints()).find(|footprint| footprint.name == name)
    }
}
