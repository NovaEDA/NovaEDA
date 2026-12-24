//! Changing what is written on objects.

use nova_core::{
    Command, Id, Ink, LabelKind, Object, PlacedSymbol, Renaming, Sketch, annotation_commands,
};

use super::{EditError, Editor};

impl Editor {
    /// A symbol with the reference that it has at the shown place.
    fn symbol(&self, id: Id) -> Result<PlacedSymbol, EditError> {
        let shown = self.page.symbols.get(&id);
        let symbol = shown.or_else(|| self.project.schematic.symbols.get(&id));
        symbol.cloned().ok_or(EditError::Missing)
    }

    /// Changes the reference, value and footprint of a symbol as one step,
    /// named after what is different. If blocks show its sheet, the reference
    /// is that of the shown place, and the rest is the same for all. The parts
    /// on the board that stand for the symbol there are renamed with it. With no footprint, or an empty one, the
    /// symbol has that of its library symbol.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::EmptyName`] if the reference is taken away and
    /// [`EditError::Missing`] if there is no such symbol.
    pub fn set_properties(
        &mut self,
        id: Id,
        reference: &str,
        value: &str,
        footprint: Option<String>,
    ) -> Result<(), EditError> {
        let reference = reference.trim();
        let old = self.symbol(id)?;
        // One that a file left empty may stay so while the rest is changed.
        if reference.is_empty() && !old.reference.is_empty() {
            return Err(EditError::EmptyName);
        }
        let new = PlacedSymbol {
            reference: reference.to_string(),
            value: value.to_string(),
            footprint: footprint
                .map(|name| name.trim().to_string())
                .filter(|name| !name.is_empty()),
            ..old.clone()
        };
        let name = match (
            new.reference != old.reference,
            new.value != old.value,
            new.footprint != old.footprint,
        ) {
            (true, false, false) => format!("Rename {} to {reference}", old.reference),
            (false, true, false) => format!("Change value of {}", old.reference),
            (false, false, true) => format!("Change footprint of {}", old.reference),
            _ => format!("Change properties of {}", old.reference),
        };
        let whole_id = self.whole_id(id);
        let schematic = &self.project.schematic;
        let mut commands = Vec::new();
        let mut own = schematic.symbols[&id].reference.clone();
        if reference != old.reference {
            let mut renaming = Renaming::new(schematic);
            renaming.set(whole_id, reference);
            for command in renaming.commands() {
                match command {
                    Command::Replace(_, Object::Symbol(symbol)) => own = symbol.reference,
                    command => commands.push(command),
                }
            }
        }
        let new = PlacedSymbol {
            reference: own,
            ..new
        };
        commands.push(Command::Replace(id, Object::Symbol(new)));
        for (part_id, part) in &self.project.board.parts {
            if part.symbol == Some(whole_id) {
                let mut part = part.clone();
                part.reference = reference.to_string();
                commands.push(Command::Replace(*part_id, Object::Part(part)));
            }
        }
        self.execute(name, commands)
    }

    /// Renames a symbol, as [`Editor::set_properties`] does.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Editor::set_properties`].
    pub fn set_reference(&mut self, id: Id, reference: &str) -> Result<(), EditError> {
        let symbol = self.symbol(id)?;
        self.set_properties(id, reference, &symbol.value, symbol.footprint)
    }

    /// Changes the value of a symbol.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Editor::set_properties`].
    pub fn set_value(&mut self, id: Id, value: &str) -> Result<(), EditError> {
        let symbol = self.symbol(id)?;
        self.set_properties(id, &symbol.reference, value, symbol.footprint)
    }

    /// Gives a symbol a footprint of its own, or with `None` the one of its
    /// library symbol.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Editor::set_properties`].
    pub fn set_footprint(&mut self, id: Id, footprint: Option<String>) -> Result<(), EditError> {
        let symbol = self.symbol(id)?;
        self.set_properties(id, &symbol.reference, &symbol.value, footprint)
    }

    /// Gives every selected symbol a footprint of its own.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if a symbol cannot be changed.
    pub fn set_footprints(&mut self, footprint: &str) -> Result<(), EditError> {
        let ids: Vec<Id> = self.selection.iter().copied().collect();
        self.change_each(&ids, "footprint", |symbol| {
            symbol.footprint = Some(footprint.to_string());
        })
    }

    /// Gives several symbols the same value. IDs of something else are left
    /// out.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if a symbol cannot be changed.
    pub fn set_values(
        &mut self,
        ids: impl IntoIterator<Item = Id>,
        value: &str,
    ) -> Result<(), EditError> {
        let ids: Vec<Id> = ids.into_iter().collect();
        self.change_each(&ids, "value", |symbol| symbol.value = value.to_string())
    }

    /// Changes the same thing, called `what`, of several symbols in one step.
    fn change_each(
        &mut self,
        ids: &[Id],
        what: &str,
        change: impl Fn(&mut PlacedSymbol),
    ) -> Result<(), EditError> {
        let symbols = &self.project.schematic.symbols;
        let selected = ids.iter().filter_map(|id| Some((*id, symbols.get(id)?)));
        let selected: Vec<_> = selected.collect();
        let name = match selected[..] {
            [(id, only)] => {
                let shown = self.page.symbols.get(&id).unwrap_or(only);
                format!("Change {what} of {}", shown.reference)
            }
            _ => format!("Change {what} of {} symbols", selected.len()),
        };
        let commands = selected.into_iter().map(|(id, symbol)| {
            let mut symbol = symbol.clone();
            change(&mut symbol);
            Command::Replace(id, Object::Symbol(symbol))
        });
        let commands = commands.collect();
        self.execute(name, commands)
    }

    /// Changes the name and kind of a label.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::EmptyName`] for an empty name and
    /// [`EditError::Missing`] if there is no such label.
    pub fn set_label(&mut self, id: Id, name: &str, kind: LabelKind) -> Result<(), EditError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(EditError::EmptyName);
        }
        let labels = &self.project.schematic.labels;
        let mut label = labels.get(&id).cloned().ok_or(EditError::Missing)?;
        label.name = name.to_string();
        label.kind = kind;
        let step = format!("Change label {name}");
        self.execute(step, vec![Command::Replace(id, Object::Label(label))])
    }

    /// Changes a text or a figure that is drawn on the sheet.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Missing`] if there is none with this ID.
    pub fn set_sketch(&mut self, id: Id, ink: Ink) -> Result<(), EditError> {
        let old = self.project.schematic.sketches.get(&id);
        let sheet = old.ok_or(EditError::Missing)?.sheet;
        let step = format!("Change {}", ink.shape.name());
        let sketch = Object::Sketch(Sketch { sheet, ink });
        self.execute(step, vec![Command::Replace(id, sketch)])
    }

    /// Numbers the symbols that have no number, or with `all` every symbol.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if a symbol cannot be changed.
    pub fn annotate(&mut self, all: bool) -> Result<(), EditError> {
        let commands = annotation_commands(&self.project, all);
        self.execute("Annotate", commands)
    }
}
