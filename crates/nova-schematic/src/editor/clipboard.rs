//! Copying what is selected.

use std::collections::HashMap;

use nova_core::reference::{FreeReferences, split_reference};
use nova_core::{Bundle, Command, Id, Object, PlacedUnit, Point};

use super::{EditError, Editor, GRID, map_points, points_of};

/// Things that were copied.
#[derive(Debug, Clone, Default)]
pub(super) struct Clipboard {
    /// The things with the IDs that units name their symbols by.
    pieces: Vec<(Id, Object)>,
    /// Which of them went together, by the same IDs.
    groups: Vec<Bundle>,
}

impl Editor {
    /// What is selected as it can be put down again.
    fn copies(&self) -> Clipboard {
        let pieces = self.pieces();
        let selected = self.selected().into_iter().map(|(id, _)| id);
        let own: HashMap<Id, Id> = selected.zip(pieces.iter().map(|(id, _)| *id)).collect();
        Clipboard {
            groups: self.copied_groups(&own),
            pieces,
        }
    }

    /// Copies what is selected. Returns whether anything was. Units whose
    /// symbol is not selected are copied as a part of their own.
    pub fn copy(&mut self) -> bool {
        let taken = self.copies();
        if taken.pieces.is_empty() {
            return false;
        }
        self.clipboard = taken;
        true
    }

    /// Copies what is selected and removes it.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if an object cannot be removed.
    pub fn cut(&mut self) -> Result<(), EditError> {
        if !self.copy() {
            return Ok(());
        }
        let name = self.step_name("Cut");
        let commands = self.removal(&self.selection);
        self.execute_numbered(name, commands)
    }

    /// Puts the copied objects down on the shown sheet with their top left at
    /// `at`, and selects them. A reference that is in use gets the next free
    /// number, and so does the name of a block. Units that were cut from a part
    /// that is still there are put down as units of it.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Endless`] if a sheet would be inside itself, and
    /// [`EditError::Command`] if an object cannot be added.
    pub fn paste(&mut self, at: Point) -> Result<(), EditError> {
        let corner = top_left(&self.clipboard.pieces);
        let by = Point {
            x: at.x.saturating_sub(corner.x),
            y: at.y.saturating_sub(corner.y),
        };
        self.add_copies("Paste", self.clipboard.clone(), by)
    }

    /// Adds a copy of what is selected beside it, and selects the copy. The
    /// clipboard stays as it was.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if an object cannot be added.
    pub fn duplicate(&mut self) -> Result<(), EditError> {
        let by = Point {
            x: 2 * GRID,
            y: 2 * GRID,
        };
        self.add_copies("Duplicate", self.copies(), by)
    }

    fn add_copies(&mut self, verb: &str, taken: Clipboard, by: Point) -> Result<(), EditError> {
        let Clipboard { pieces, groups } = taken;
        if pieces.is_empty() {
            return Ok(());
        }
        let waiting = self.waiting(&pieces);
        let new: HashMap<Id, Id> = pieces.iter().map(|(id, _)| (*id, Id::new_v4())).collect();
        let moved = |point: Point| Point {
            x: point.x.saturating_add(by.x),
            y: point.y.saturating_add(by.y),
        };
        let references = self.references();
        let mut used = FreeReferences::new(references.iter().map(String::as_str));
        let blocks = self.page.blocks.values();
        let mut names: Vec<String> = blocks.map(|block| block.name.to_lowercase()).collect();
        let mut ids = Vec::with_capacity(pieces.len());
        let mut commands: Vec<Command> = (pieces.into_iter())
            .map(|(old_id, object)| {
                let mut object = map_points(object, &moved);
                object.set_sheet(self.place.sheet);
                match &mut object {
                    Object::Symbol(symbol) if waiting.contains(&old_id) => {
                        let first = || Some(self.units_of(old_id).first()?.name.clone());
                        object = Object::Unit(PlacedUnit {
                            sheet: symbol.sheet,
                            symbol: old_id,
                            unit: symbol.unit.take().or_else(first).unwrap_or_default(),
                            at: symbol.at,
                            turn: symbol.turn,
                            flip: symbol.flip,
                        });
                    }
                    Object::Unit(unit) if !waiting.contains(&unit.symbol) => {
                        unit.symbol = new.get(&unit.symbol).copied().unwrap_or(unit.symbol);
                    }
                    Object::Symbol(symbol) if !used.add(&symbol.reference) => {
                        let old = &symbol.reference;
                        let prefix = split_reference(old)
                            .map_or(old.trim_end_matches('?'), |(prefix, _)| prefix);
                        symbol.reference = used.take(prefix);
                    }
                    Object::Block(block) => {
                        block.references.clear();
                        block.name = free_name(&block.name, &names);
                        names.push(block.name.to_lowercase());
                    }
                    _ => {}
                }
                let id = new[&old_id];
                ids.push(id);
                Command::Add(id, object)
            })
            .collect();
        let name = match commands.len() {
            1 => format!("{verb} 1 object"),
            count => format!("{verb} {count} objects"),
        };
        commands.extend(self.regrouped(groups, &new));
        self.execute_numbered(name, commands)?;
        self.select(ids);
        Ok(())
    }
}

/// The name, or if it is one of `names`, the same with the next free number.
/// Those are in small letters.
pub(super) fn free_name(name: &str, names: &[String]) -> String {
    let is_free = |name: &str| !names.contains(&name.to_lowercase());
    if name.is_empty() || is_free(name) {
        return name.to_string();
    }
    let start = name.trim_end_matches(|letter: char| letter.is_ascii_digit());
    let number: usize = name[start.len()..].parse().unwrap_or(1);
    (number.saturating_add(1)..)
        .map(|number| format!("{start}{number}"))
        .find(|name| is_free(name))
        .unwrap_or_default()
}

/// The least `x` and `y` of the objects.
pub(super) fn top_left(objects: &[(Id, Object)]) -> Point {
    let points = objects.iter().flat_map(|(_, object)| points_of(object));
    points
        .reduce(|a, b| Point {
            x: a.x.min(b.x),
            y: a.y.min(b.y),
        })
        .unwrap_or_default()
}
