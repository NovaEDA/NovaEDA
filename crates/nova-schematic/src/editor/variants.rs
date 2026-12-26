//! Showing and changing the variants of a design.

use std::collections::HashSet;

use nova_core::{Build, Command, Id, Object, PlacedSymbol, Variant, variant_commands};

use super::{EditError, Editor};

impl Editor {
    /// The name of the variant that is shown, or `None` for the design itself.
    pub fn variant(&self) -> Option<&str> {
        self.variant.as_deref()
    }

    /// Shows the design as it is built in a variant, or with `None` as it is.
    /// Values, symbols and what is left out are then changed in that variant
    /// only. A variant that is not there is not shown.
    pub fn set_variant(&mut self, name: Option<&str>) {
        if self.variant() != name {
            self.variant = name.map(str::to_string);
            self.changed();
        }
    }

    /// Gives the design these variants. Each comes with the name of the one it
    /// is made from, if there is one. If the shown one is renamed, it is still
    /// shown.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::EmptyName`] if one has no name, and
    /// [`EditError::VariantName`] if two have the same.
    pub fn set_variants(&mut self, wanted: &[(Variant, Option<String>)]) -> Result<(), EditError> {
        let mut names = HashSet::new();
        for (Variant { name, .. }, _) in wanted {
            if name.trim().is_empty() {
                return Err(EditError::EmptyName);
            }
            if !names.insert(name) {
                return Err(EditError::VariantName(name.clone()));
            }
        }
        let commands = variant_commands(&self.project.schematic, wanted);
        if commands.is_empty() {
            return Ok(());
        }
        // A copy keeps the name of the original, or has one of its own.
        let own = wanted.iter().filter(|(_, was)| *was == self.variant);
        let own = own.max_by_key(|(variant, was)| Some(&variant.name) == was.as_ref());
        let shown = own.map(|(variant, _)| variant.name.clone());
        let shown = shown.filter(|_| self.variant.is_some());
        self.execute("Change the variants", commands)?;
        self.set_variant(shown.as_deref());
        Ok(())
    }

    /// Says whether symbols and blocks are put on the board, in the variant
    /// that is shown. IDs of something else are left out.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if one cannot be changed.
    pub fn set_fitted(
        &mut self,
        ids: impl IntoIterator<Item = Id>,
        is_fitted: bool,
    ) -> Result<(), EditError> {
        let mut names = Vec::new();
        let mut commands = Vec::new();
        let mut known = HashSet::new();
        for id in ids {
            // The units of a part are fitted or left out together.
            let symbol = self.symbol_of(id).unwrap_or(id);
            if !known.insert(symbol) {
                continue;
            }
            let (name, object) = match self.object(symbol) {
                Some(Object::Symbol(mut symbol)) => {
                    let shown = self.part(id).unwrap_or(&symbol);
                    let name = shown.reference.clone();
                    if !put_fitted(&mut symbol.build, self.variant(), is_fitted) {
                        continue;
                    }
                    (name, Object::Symbol(symbol))
                }
                Some(Object::Block(mut block)) => {
                    if !put_fitted(&mut block.build, self.variant(), is_fitted) {
                        continue;
                    }
                    let name = format!("block {}", self.block_title(&block));
                    (name, Object::Block(block))
                }
                _ => continue,
            };
            names.push(name);
            commands.push(Command::Replace(symbol, object));
        }
        let verb = if is_fitted { "Fit" } else { "Leave out" };
        let step = match &names[..] {
            [] => return Ok(()),
            [name] => format!("{verb} {name}"),
            names => format!("{verb} {} parts", names.len()),
        };
        self.execute(self.step_in_variant(step), commands)
    }

    /// Uses another symbol of the libraries for these symbols, in the variant
    /// that is shown. IDs of something else are left out.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::UnknownSymbol`] if the libraries do not have it.
    pub fn set_symbol(
        &mut self,
        ids: impl IntoIterator<Item = Id>,
        lib: &str,
    ) -> Result<(), EditError> {
        let info = (self.project.libraries.symbol(lib))
            .ok_or_else(|| EditError::UnknownSymbol(lib.to_string()))?;
        let ids: Vec<Id> = ids.into_iter().collect();
        let variant = self.variant.clone();
        self.change_each(&ids, "symbol", |symbol| {
            let Some(variant) = &variant else {
                symbol.lib = Some(lib.to_string());
                // Another part can have other units, or none.
                symbol.unit = symbol.unit.take().filter(|unit| info.has_unit(Some(unit)));
                return;
            };
            let is_other = symbol.lib.as_deref() != Some(lib);
            change(&mut symbol.build, variant, |variation| {
                variation.lib = is_other.then(|| lib.to_string());
            });
        })
    }

    /// The name of a step, with the variant it is for.
    pub(super) fn step_in_variant(&self, step: String) -> String {
        match &self.variant {
            Some(variant) => format!("{step} in {variant}"),
            None => step,
        }
    }
}

/// Changes what is different in a variant.
pub(super) fn change(
    build: &mut Build,
    variant: &str,
    change: impl FnOnce(&mut nova_core::Variation),
) {
    let mut variation = build.variants.remove(variant).unwrap_or_default();
    change(&mut variation);
    build.set(variant, variation);
}

/// Gives a symbol a value in a variant, or with `None` in the design itself.
pub(super) fn put_value(symbol: &mut PlacedSymbol, variant: Option<&str>, value: &str) {
    let Some(variant) = variant else {
        symbol.value = value.to_string();
        return;
    };
    let is_other = symbol.value != value;
    change(&mut symbol.build, variant, |variation| {
        variation.value = is_other.then(|| value.to_string());
    });
}

/// Says whether something is fitted in a variant, or with `None` in the design
/// itself. Returns whether that was not so before.
fn put_fitted(build: &mut Build, variant: Option<&str>, is_fitted: bool) -> bool {
    let before = build.clone();
    match variant {
        None => build.is_left_out = !is_fitted,
        Some(variant) => {
            let is_other = build.is_left_out == is_fitted;
            change(build, variant, |variation| {
                variation.is_fitted = is_other.then_some(is_fitted);
            });
        }
    }
    *build != before
}
