//! Changing the simulations of a design, and what its parts are in them.

use std::collections::HashSet;

use nova_core::{Command, Id, Object, PlacedSymbol, Simulation, Spice};

use super::{EditError, Editor};

/// What a step is called that changes the simulations of a design, and nothing
/// that is drawn.
pub const SIMULATIONS_STEP: &str = "Change the simulations";

impl Editor {
    /// Gives the design these simulations, in the place of those it has.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::EmptyName`] if one has no name, and
    /// [`EditError::SimulationName`] if two have the same.
    pub fn set_simulations(&mut self, simulations: Vec<Simulation>) -> Result<(), EditError> {
        let mut names = HashSet::new();
        for Simulation { name, .. } in &simulations {
            if name.trim().is_empty() {
                return Err(EditError::EmptyName);
            }
            if !names.insert(name) {
                return Err(EditError::SimulationName(name.clone()));
            }
        }
        let command = Command::SetSimulations(simulations);
        self.execute(SIMULATIONS_STEP, vec![command])
    }

    /// Says what a symbol is in a simulation. It is that in all variants.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Missing`] if there is no such symbol.
    pub fn set_spice(&mut self, id: Id, spice: Spice) -> Result<(), EditError> {
        let symbol_id = self.symbol_of(id).ok_or(EditError::Missing)?;
        let symbol = &self.project.schematic.symbols[&symbol_id];
        let shown = self.part(id).unwrap_or(symbol);
        let step = format!("Change the simulation of {}", shown.reference);
        let symbol = PlacedSymbol {
            spice,
            ..symbol.clone()
        };
        let command = Command::Replace(symbol_id, Object::Symbol(symbol));
        self.execute(step, vec![command])
    }
}
