//! Changing the simulations of a design, and what its parts are in them.

use std::collections::HashSet;

use nova_core::{Command, Id, Object, Simulation, Spice};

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
        let Some(Object::Symbol(mut symbol)) = self.object(id) else {
            return Err(EditError::Missing);
        };
        let shown = self.page.symbols.get(&id).unwrap_or(&symbol);
        let step = format!("Change the simulation of {}", shown.reference);
        symbol.spice = spice;
        self.execute(step, vec![Command::Replace(id, Object::Symbol(symbol))])
    }
}
