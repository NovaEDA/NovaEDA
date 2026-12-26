//! Changing what is written on objects.

use nova_core::{
    Command, Id, Ink, LabelKind, Object, PlacedSymbol, Renaming, Sketch, annotation_commands,
};

use super::variants::put_value;
use super::{EditError, Editor};

impl Editor {
    /// A symbol, or that of a further unit, with the reference that it has at
    /// the shown place and the value that it has in the shown variant.
    fn symbol(&self, id: Id) -> Result<PlacedSymbol, EditError> {
        let symbol = self.symbol_of(id).ok_or(EditError::Missing)?;
        if let Some(shown) = self.part(id) {
            return Ok(shown.clone());
        }
        let symbol = &self.project.schematic.symbols[&symbol];
        Ok(PlacedSymbol {
            value: symbol.value_in(self.variant()).to_string(),
            ..symbol.clone()
        })
    }

    /// Changes the reference, value and footprint of a symbol as one step,
    /// named after what is different. The ID can be that of a further unit too,
    /// as in all of these. If blocks show its sheet, the reference
    /// is that of the shown place, and the rest is the same for all. The parts
    /// on the board that stand for the symbol there are renamed with it. With no
    /// footprint, or an empty one, the symbol has that of its library symbol. If
    /// a variant is shown, only the value in that one is changed.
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
        let footprint = footprint.map(|name| name.trim().to_string());
        let footprint = footprint.filter(|name| !name.is_empty());
        let name = match (
            reference != old.reference,
            value != old.value,
            footprint != old.footprint,
        ) {
            (true, false, false) => format!("Rename {} to {reference}", old.reference),
            (false, true, false) => {
                let step = format!("Change value of {}", old.reference);
                self.step_in_variant(step)
            }
            (false, false, true) => format!("Change footprint of {}", old.reference),
            _ => format!("Change properties of {}", old.reference),
        };
        let whole_id = self.whole_symbol(id);
        let id = self.symbol_of(id).ok_or(EditError::Missing)?;
        let schematic = &self.project.schematic;
        let mut commands = Vec::new();
        let mut new = schematic.symbols[&id].clone();
        new.footprint = footprint;
        put_value(&mut new, self.variant(), value);
        if reference != old.reference {
            let mut renaming = Renaming::new(schematic);
            renaming.set(whole_id, reference);
            for command in renaming.commands() {
                match command {
                    Command::Replace(_, Object::Symbol(symbol)) => new.reference = symbol.reference,
                    command => commands.push(command),
                }
            }
        }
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

    /// Gives several symbols the same value, in the variant that is shown. IDs
    /// of something else are left out.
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
        let variant = self.variant.clone();
        self.change_each(&ids, "value", |symbol| {
            put_value(symbol, variant.as_deref(), value);
        })
    }

    /// Changes the same thing, called `what`, of several symbols in one step.
    pub(super) fn change_each(
        &mut self,
        ids: &[Id],
        what: &str,
        change: impl Fn(&mut PlacedSymbol),
    ) -> Result<(), EditError> {
        let symbols = &self.project.schematic.symbols;
        let selected = self.symbols_of(ids.iter().copied()).into_iter();
        let selected: Vec<_> = selected.map(|id| (id, &symbols[&id])).collect();
        let name = match selected[..] {
            [(_, only)] => {
                let shown = ids.iter().find_map(|id| self.part(*id)).unwrap_or(only);
                format!("Change {what} of {}", shown.reference)
            }
            _ => format!("Change {what} of {} symbols", selected.len()),
        };
        let name = match what {
            "footprint" => name,
            _ => self.step_in_variant(name),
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

    /// Puts a net into a class of the board, which is made if it is not there
    /// yet, or with `None` into none. A pattern of a class can still have it.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::EmptyName`] if the name of the class is empty.
    pub fn set_net_class(&mut self, net: &str, class: Option<&str>) -> Result<(), EditError> {
        let class = class.map(str::trim);
        if class == Some("") {
            return Err(EditError::EmptyName);
        }
        let mut rules = self.project.board.rules.clone();
        rules.set_class(net, class);
        let step = match class {
            Some(class) => format!("Put the net {net} into the class {class}"),
            None => format!("Take the net {net} out of its class"),
        };
        self.execute(step, vec![Command::SetRules(rules)])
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
