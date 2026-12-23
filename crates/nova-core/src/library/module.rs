//! Modules: a symbol library together with the footprint its symbols use.

use crate::Footprint;
use crate::{SymbolInfo, SymbolLibrary};

/// The contents of one `.nva_mod` file. Module names are unique within it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModuleLibrary {
    /// The modules, in file order.
    pub modules: Vec<Module>,
}

/// One part.
#[derive(Debug, Clone, PartialEq)]
pub struct Module {
    /// Name of the part and of its footprint. It is not empty and has no `/`.
    pub name: String,
    /// The symbols, from `sym`.
    pub symbols: SymbolLibrary,
    /// The footprint, from `fp`.
    pub footprint: Footprint,
}

impl ModuleLibrary {
    /// Looks up a symbol by the name a schematic gives in `:lib`, such as
    /// `R_0603/Resistor/0603`: the module, then the path inside its symbols.
    ///
    /// Returns the module, which holds the footprint, and the symbol with what
    /// it takes over from its groups.
    pub fn resolve(&self, lib: &str) -> Option<(&Module, SymbolInfo)> {
        let (name, path) = lib.split_once('/')?;
        let module = self.modules.iter().find(|module| module.name == name)?;
        Some((module, module.symbols.resolve(path)?))
    }
}
