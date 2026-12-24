//! Copying what is selected.

use nova_core::reference::{FreeReferences, split_reference};
use nova_core::{Command, Id, Object, Point};

use super::{EditError, Editor, GRID, map_points, points_of};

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
        self.execute(name, commands)
    }

    /// Puts the copied objects down on the shown sheet with their top left at
    /// `at`, and selects them. A reference that is in use gets the next free
    /// number, and so does the name of a block.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Endless`] if a sheet would be inside itself, and
    /// [`EditError::Command`] if an object cannot be added.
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
        let references = self.references();
        let mut used = FreeReferences::new(references.iter().map(String::as_str));
        let blocks = self.page.blocks.values();
        let mut names: Vec<String> = blocks.map(|block| block.name.to_lowercase()).collect();
        let mut ids = Vec::with_capacity(objects.len());
        let commands: Vec<Command> = (objects.into_iter())
            .map(|object| {
                let mut object = map_points(object, &moved);
                object.set_sheet(self.place.sheet);
                match &mut object {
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
                let id = Id::new_v4();
                ids.push(id);
                Command::Add(id, object)
            })
            .collect();
        let name = match commands.len() {
            1 => format!("{verb} 1 object"),
            count => format!("{verb} {count} objects"),
        };
        self.execute_numbered(name, commands)?;
        self.select(ids);
        Ok(())
    }
}

/// The name, or if it is one of `names`, the same with the next free number.
/// Those are in small letters.
fn free_name(name: &str, names: &[String]) -> String {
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
fn top_left(objects: &[Object]) -> Point {
    let points = objects.iter().flat_map(points_of);
    points
        .reduce(|a, b| Point {
            x: a.x.min(b.x),
            y: a.y.min(b.y),
        })
        .unwrap_or_default()
}
