//! Copying what is selected.

use nova_core::reference::{next_reference, split_reference};
use nova_core::{Command, Id, Object, Point};

use super::{EditError, Editor, GRID, map_points};

impl Editor {
    /// Copies what is selected. Returns whether anything was.
    pub fn copy(&mut self) -> bool {
        let objects: Vec<Object> = (self.selected().into_iter())
            .map(|(_, object)| object)
            .collect();
        if objects.is_empty() {
            return false;
        }
        self.clipboard = objects;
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
        let commands = (self.selection.iter().copied())
            .map(Command::Remove)
            .collect();
        self.commit(name, commands)
    }

    /// Puts the copied objects down with their top left at `at`, and selects
    /// them. A reference that is in use gets the next free number.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if an object cannot be added.
    pub fn paste(&mut self, at: Point) -> Result<(), EditError> {
        let corner = top_left(&self.clipboard);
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
        let objects = self.selected().into_iter().map(|(_, object)| object);
        let by = Point {
            x: 2 * GRID,
            y: 2 * GRID,
        };
        self.add_copies("Duplicate", objects.collect(), by)
    }

    fn add_copies(&mut self, verb: &str, objects: Vec<Object>, by: Point) -> Result<(), EditError> {
        if objects.is_empty() {
            return Ok(());
        }
        let moved = |point: Point| Point {
            x: point.x.saturating_add(by.x),
            y: point.y.saturating_add(by.y),
        };
        let mut used: Vec<String> = self.references().map(str::to_string).collect();
        let mut ids = Vec::with_capacity(objects.len());
        let commands: Vec<Command> = (objects.into_iter())
            .map(|object| {
                let mut object = map_points(object, &moved);
                if let Object::Symbol(symbol) = &mut object {
                    if used.contains(&symbol.reference) {
                        let old = &symbol.reference;
                        let prefix = split_reference(old)
                            .map_or(old.trim_end_matches('?'), |(prefix, _)| prefix);
                        let next = next_reference(prefix, used.iter().map(String::as_str));
                        symbol.reference = next;
                    }
                    used.push(symbol.reference.clone());
                }
                let id = Id::new_v4();
                ids.push(id);
                Command::Add(id, object)
            })
            .collect();
        let name = match commands.len() {
            1 => format!("{verb} 1 object"),
            count => format!("{verb} {count} objects"),
        };
        self.commit(name, commands)?;
        self.select(ids);
        Ok(())
    }
}

/// The least `x` and `y` of the objects.
fn top_left(objects: &[Object]) -> Point {
    let points = objects.iter().flat_map(|object| match object {
        Object::Symbol(symbol) => vec![symbol.at],
        Object::Wire(wire) => vec![wire.from, wire.to],
        Object::Label(label) => vec![label.at],
        Object::NoConnect(mark) => vec![mark.at],
        _ => Vec::new(),
    });
    points
        .reduce(|a, b| Point {
            x: a.x.min(b.x),
            y: a.y.min(b.y),
        })
        .unwrap_or_default()
}
