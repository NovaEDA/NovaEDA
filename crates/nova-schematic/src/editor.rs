//! A design being edited.

use std::collections::{BTreeSet, HashSet};

use nova_core::reference::{next_reference, split_reference};
use nova_core::{
    Command, CommandError, History, Id, Label, LabelKind, NoConnect, Object, PlacedSymbol, Point,
    Project, Wire, annotation_commands,
};

use crate::pick::Index;
use crate::{Drawing, Tool, draw};

/// The grid that pins, wires and labels are on, `1.27mm`.
pub const GRID: i64 = 1_270_000;

/// One full turn in millidegrees.
const FULL_TURN: u32 = 360_000;

/// The nearest point of the grid. A grid of zero or less leaves the point.
///
/// # Examples
///
/// ```
/// use nova_core::Point;
/// use nova_schematic::{GRID, snap};
///
/// let near = Point { x: GRID + 1, y: -1 };
/// assert_eq!(snap(near, GRID), Point { x: GRID, y: 0 });
/// ```
pub fn snap(point: Point, grid: i64) -> Point {
    if grid <= 0 {
        return point;
    }
    let round = |value: i64| {
        (value.saturating_add(grid / 2))
            .div_euclid(grid)
            .saturating_mul(grid)
    };
    Point {
        x: round(point.x),
        y: round(point.y),
    }
}

/// Why an edit was not made. The design is then unchanged.
#[derive(Debug, thiserror::Error)]
pub enum EditError {
    /// No library has the symbol.
    #[error("no symbol {0:?} in the libraries")]
    UnknownSymbol(String),
    /// A label or reference was given no name.
    #[error("the name must not be empty")]
    EmptyName,
    /// The object to change is not there.
    #[error("there is no such object")]
    Missing,
    /// A change could not be applied.
    #[error(transparent)]
    Command(#[from] CommandError),
}

/// A design with what editing it needs: the selection, the clipboard, the tool
/// in hand and the history of named steps.
#[derive(Debug)]
pub struct Editor {
    project: Project,
    history: History,
    selection: BTreeSet<Id>,
    clipboard: Vec<Object>,
    pub(crate) tool: Tool,
    drawing: Drawing,
    pub(crate) index: Index,
    /// Counts the changes of the design.
    revision: u64,
    /// What the selection turns about. It is kept while the same objects are
    /// turned again, so that four turns bring them back.
    pivot: Option<Point>,
}

impl Editor {
    /// Starts editing a design as it is saved.
    pub fn new(project: Project) -> Self {
        let mut history = History::default();
        history.mark_saved();
        let drawing = draw(&project);
        let index = Index::new(&project, &drawing);
        Editor {
            project,
            history,
            selection: BTreeSet::new(),
            clipboard: Vec::new(),
            tool: Tool::Select,
            drawing,
            index,
            revision: 0,
            pivot: None,
        }
    }

    /// The design as it is now.
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The design as it is drawn now.
    pub fn drawing(&self) -> &Drawing {
        &self.drawing
    }

    /// The steps that were taken, for undoing and redoing by name.
    pub fn history(&self) -> &History {
        &self.history
    }

    /// A number that is another one after every change of the design, so that
    /// what was worked out from it can be kept until then.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether the design differs from the one that was saved.
    pub fn is_changed(&self) -> bool {
        self.history.is_changed()
    }

    /// Records that the design as it is now was saved.
    pub fn mark_saved(&mut self) {
        self.history.mark_saved();
    }

    /// The selected objects.
    pub fn selection(&self) -> &BTreeSet<Id> {
        &self.selection
    }

    /// Selects these objects and no others. IDs of nothing are left out.
    pub fn select(&mut self, ids: impl IntoIterator<Item = Id>) {
        self.selection = ids
            .into_iter()
            .filter(|id| self.object(*id).is_some())
            .collect();
        self.pivot = None;
    }

    /// Selects everything on the sheet.
    pub fn select_all(&mut self) {
        let schematic = &self.project.schematic;
        let ids: Vec<Id> = (schematic.symbols.keys())
            .chain(schematic.wires.keys())
            .chain(schematic.labels.keys())
            .chain(schematic.no_connects.keys())
            .copied()
            .collect();
        self.select(ids);
    }

    /// A copy of the object on the schematic with this ID.
    pub fn object(&self, id: Id) -> Option<Object> {
        let schematic = &self.project.schematic;
        (schematic.symbols.get(&id).cloned().map(Object::Symbol))
            .or_else(|| schematic.wires.get(&id).copied().map(Object::Wire))
            .or_else(|| schematic.labels.get(&id).cloned().map(Object::Label))
            .or_else(|| (schematic.no_connects.get(&id).copied()).map(Object::NoConnect))
    }

    fn selected(&self) -> Vec<(Id, Object)> {
        (self.selection.iter())
            .filter_map(|&id| Some((id, self.object(id)?)))
            .collect()
    }

    /// Draws the design again and forgets what is no longer there.
    fn changed(&mut self) {
        self.revision += 1;
        self.drawing = draw(&self.project);
        self.index = Index::new(&self.project, &self.drawing);
        let mut selection = std::mem::take(&mut self.selection);
        selection.retain(|id| self.object(*id).is_some());
        self.selection = selection;
        self.pivot = None;
    }

    fn commit(&mut self, name: impl Into<String>, commands: Vec<Command>) -> Result<(), EditError> {
        self.history
            .execute_group(&mut self.project, name, commands)?;
        self.changed();
        Ok(())
    }

    /// Such as `Move R1` or `Delete 3 objects`.
    fn step_name(&self, verb: &str) -> String {
        match self.selected().as_slice() {
            [(_, Object::Symbol(symbol))] => format!("{verb} {}", symbol.reference),
            [(_, Object::Wire(_))] => format!("{verb} wire"),
            [(_, Object::Label(label))] => format!("{verb} label {}", label.name),
            [(_, Object::NoConnect(_))] => format!("{verb} no-connect mark"),
            selected => format!("{verb} {} objects", selected.len()),
        }
    }

    fn references(&self) -> impl Iterator<Item = &str> {
        let symbols = self.project.schematic.symbols.values();
        symbols.map(|symbol| symbol.reference.as_str())
    }

    /// Places a library symbol, numbered with the next free reference.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::UnknownSymbol`] if no library has `lib`.
    pub fn place_symbol(
        &mut self,
        lib: &str,
        at: Point,
        turn: u32,
        flip: bool,
    ) -> Result<Id, EditError> {
        let info = (self.project.libraries.symbol(lib))
            .ok_or_else(|| EditError::UnknownSymbol(lib.to_string()))?;
        let prefix = info.prefix.as_deref().unwrap_or("U");
        let reference = next_reference(prefix, self.references());
        let name = format!("Place {reference}");
        let symbol = PlacedSymbol {
            lib: Some(lib.to_string()),
            reference,
            value: info.name,
            footprint: None,
            at,
            turn: turn % FULL_TURN,
            flip,
        };
        let id = Id::new_v4();
        self.commit(name, vec![Command::Add(id, Object::Symbol(symbol))])?;
        Ok(id)
    }

    /// Draws a wire, with one corner if the points are not level or upright
    /// from one another: first across, then up or down.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if a wire cannot be added.
    pub fn add_wire(&mut self, from: Point, to: Point) -> Result<Vec<Id>, EditError> {
        let wires: Vec<(Id, Wire)> = (path(from, to).into_iter())
            .map(|wire| (Id::new_v4(), wire))
            .collect();
        let commands = (wires.iter())
            .map(|&(id, wire)| Command::Add(id, Object::Wire(wire)))
            .collect();
        self.commit("Draw wire", commands)?;
        Ok(wires.into_iter().map(|(id, _)| id).collect())
    }

    /// Names the net at a point.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::EmptyName`] for an empty name.
    pub fn add_label(&mut self, name: &str, kind: LabelKind, at: Point) -> Result<Id, EditError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(EditError::EmptyName);
        }
        let label = Label {
            name: name.to_string(),
            kind,
            at,
        };
        let id = Id::new_v4();
        let step = format!("Add label {name}");
        self.commit(step, vec![Command::Add(id, Object::Label(label))])?;
        Ok(id)
    }

    /// Marks a pin as not to be connected. A mark that is there is kept.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if the mark cannot be added.
    pub fn add_no_connect(&mut self, at: Point) -> Result<Id, EditError> {
        let marks = &self.project.schematic.no_connects;
        if let Some((&id, _)) = marks.iter().find(|(_, mark)| mark.at == at) {
            return Ok(id);
        }
        let id = Id::new_v4();
        let mark = Object::NoConnect(NoConnect { at });
        self.commit("Add no-connect mark", vec![Command::Add(id, mark)])?;
        Ok(id)
    }

    /// Removes what is selected.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if an object cannot be removed.
    pub fn delete_selection(&mut self) -> Result<(), EditError> {
        let name = self.step_name("Delete");
        let commands = (self.selection.iter().copied())
            .map(Command::Remove)
            .collect();
        self.commit(name, commands)
    }

    /// Moves what is selected. Wires on the pins of moved symbols and on the
    /// ends of moved wires go along, keeping level and upright, and so do
    /// labels and marks on moved pins.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if an object cannot be changed.
    pub fn move_selection(&mut self, by: Point) -> Result<(), EditError> {
        if by == Point::default() {
            return Ok(());
        }
        let moved = |point: Point| Point {
            x: point.x.saturating_add(by.x),
            y: point.y.saturating_add(by.y),
        };
        let selected = self.selected();
        let mut pins = HashSet::new();
        let mut ends = HashSet::new();
        for (id, object) in &selected {
            match object {
                Object::Symbol(_) => {
                    let ends = self.index.pins.get(id).into_iter().flatten();
                    pins.extend(ends.map(|point| (point.x, point.y)));
                }
                Object::Wire(wire) => {
                    ends.extend([wire.from, wire.to].map(|point| (point.x, point.y)));
                }
                _ => {}
            }
        }
        ends.extend(pins.iter().copied());

        let mut commands: Vec<Command> = (selected.into_iter())
            .map(|(id, object)| Command::Replace(id, map_points(object, &moved)))
            .collect();

        let schematic = &self.project.schematic;
        let unselected = |id: &&Id| !self.selection.contains(id);
        for id in schematic.wires.keys().filter(unselected) {
            let wire = schematic.wires[id];
            let goes = |point: Point| ends.contains(&(point.x, point.y));
            let (from, to) = (goes(wire.from), goes(wire.to));
            if !from && !to {
                continue;
            }
            let new = Wire {
                from: if from { moved(wire.from) } else { wire.from },
                to: if to { moved(wire.to) } else { wire.to },
            };
            let bent = new.from.x != new.to.x && new.from.y != new.to.y;
            let level = wire.from.y == wire.to.y;
            let upright = wire.from.x == wire.to.x;
            if new.from == new.to {
                commands.push(Command::Remove(*id));
            } else if bent && (level || upright) && from != to {
                // Go on from the end that stays as before, then turn.
                let (fixed, end) = if from {
                    (new.to, new.from)
                } else {
                    (new.from, new.to)
                };
                let corner = if level {
                    Point {
                        x: end.x,
                        y: fixed.y,
                    }
                } else {
                    Point {
                        x: fixed.x,
                        y: end.y,
                    }
                };
                let first = Wire {
                    from: fixed,
                    to: corner,
                };
                let second = Wire {
                    from: corner,
                    to: end,
                };
                commands.push(Command::Replace(*id, Object::Wire(first)));
                commands.push(Command::Add(Id::new_v4(), Object::Wire(second)));
            } else {
                commands.push(Command::Replace(*id, Object::Wire(new)));
            }
        }
        let on_pin = |point: Point| pins.contains(&(point.x, point.y));
        for id in schematic.labels.keys().filter(unselected) {
            let label = &schematic.labels[id];
            if on_pin(label.at) {
                let label = map_points(Object::Label(label.clone()), &moved);
                commands.push(Command::Replace(*id, label));
            }
        }
        for id in schematic.no_connects.keys().filter(unselected) {
            let mark = schematic.no_connects[id];
            if on_pin(mark.at) {
                let mark = map_points(Object::NoConnect(mark), &moved);
                commands.push(Command::Replace(*id, mark));
            }
        }

        let name = self.step_name("Move");
        self.commit(name, commands)
    }

    /// The point the selection turns about: the middle of a lone symbol, or
    /// else the grid point nearest the middle of it all.
    fn selection_pivot(&self) -> Point {
        let selected = self.selected();
        if let [(_, Object::Symbol(symbol))] = selected.as_slice() {
            return symbol.at;
        }
        let points = selected.iter().flat_map(|(_, object)| match object {
            Object::Wire(wire) => vec![wire.from, wire.to],
            Object::Symbol(symbol) => vec![symbol.at],
            Object::Label(label) => vec![label.at],
            Object::NoConnect(mark) => vec![mark.at],
            _ => Vec::new(),
        });
        let bounds = points.fold(None, |bounds, point: Point| {
            let (low, high) = bounds.unwrap_or((point, point));
            let low = Point {
                x: low.x.min(point.x),
                y: low.y.min(point.y),
            };
            let high = Point {
                x: high.x.max(point.x),
                y: high.y.max(point.y),
            };
            Some((low, high))
        });
        let (low, high) = bounds.unwrap_or_default();
        let middle = Point {
            x: low.x / 2 + high.x / 2,
            y: low.y / 2 + high.y / 2,
        };
        snap(middle, GRID)
    }

    fn transform(
        &mut self,
        verb: &str,
        point: impl Fn(Point, Point) -> Point,
        symbol: impl Fn(&mut PlacedSymbol),
    ) -> Result<(), EditError> {
        let pivot = self.pivot.unwrap_or_else(|| self.selection_pivot());
        let commands = (self.selected().into_iter())
            .map(|(id, object)| {
                let mut object = map_points(object, &|at| point(at, pivot));
                if let Object::Symbol(placed) = &mut object {
                    symbol(placed);
                }
                Command::Replace(id, object)
            })
            .collect();
        let name = self.step_name(verb);
        self.commit(name, commands)?;
        self.pivot = Some(pivot);
        Ok(())
    }

    /// Turns what is selected a quarter counter-clockwise.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if an object cannot be changed.
    pub fn rotate_selection(&mut self) -> Result<(), EditError> {
        self.transform(
            "Rotate",
            |at, pivot| Point {
                x: pivot.x.saturating_add(at.y.saturating_sub(pivot.y)),
                y: pivot.y.saturating_sub(at.x.saturating_sub(pivot.x)),
            },
            |symbol| symbol.turn = (symbol.turn + 90_000) % FULL_TURN,
        )
    }

    /// Mirrors what is selected left to right.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if an object cannot be changed.
    pub fn flip_selection(&mut self) -> Result<(), EditError> {
        self.transform(
            "Flip",
            |at, pivot| Point {
                x: pivot.x.saturating_sub(at.x.saturating_sub(pivot.x)),
                y: at.y,
            },
            // Mirroring a turned drawing is turning the mirrored one back.
            |symbol| {
                symbol.turn = (FULL_TURN - symbol.turn % FULL_TURN) % FULL_TURN;
                symbol.flip = !symbol.flip;
            },
        )
    }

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

    fn symbol(&self, id: Id) -> Result<PlacedSymbol, EditError> {
        let symbol = self.project.schematic.symbols.get(&id);
        symbol.cloned().ok_or(EditError::Missing)
    }

    /// Changes the reference, value and footprint of a symbol as one step,
    /// named after what is different. The parts on the board that stand for
    /// the symbol are renamed with it. With no footprint, or an empty one, the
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
        let mut commands = vec![Command::Replace(id, Object::Symbol(new))];
        for (part_id, part) in &self.project.board.parts {
            if part.symbol == Some(id) {
                let mut part = part.clone();
                part.reference = reference.to_string();
                commands.push(Command::Replace(*part_id, Object::Part(part)));
            }
        }
        self.commit(name, commands)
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
        self.commit(step, vec![Command::Replace(id, Object::Label(label))])
    }

    /// Numbers the symbols that have no number, or with `all` every symbol.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if a symbol cannot be changed.
    pub fn annotate(&mut self, all: bool) -> Result<(), EditError> {
        let commands = annotation_commands(&self.project, all);
        self.commit("Annotate", commands)
    }

    /// Takes back the last step. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        // What takes back a step just taken always applies.
        let done = self.history.undo(&mut self.project).unwrap_or(false);
        self.changed();
        done
    }

    /// Takes a step that was taken back. Returns whether there was one.
    pub fn redo(&mut self) -> bool {
        let done = self.history.redo(&mut self.project).unwrap_or(false);
        self.changed();
        done
    }

    /// Goes to where `position` steps were taken, back or forth.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if a step cannot be applied.
    pub fn go_to(&mut self, position: usize) -> Result<(), EditError> {
        let result = self.history.go_to(&mut self.project, position);
        self.changed();
        Ok(result?)
    }
}

/// The wires from one point to another, level and upright.
pub(crate) fn path(from: Point, to: Point) -> Vec<Wire> {
    let corner = Point { x: to.x, y: from.y };
    [(from, corner), (corner, to)]
        .into_iter()
        .filter(|(from, to)| from != to)
        .map(|(from, to)| Wire { from, to })
        .collect()
}

/// The object with its points moved.
fn map_points(mut object: Object, point: &dyn Fn(Point) -> Point) -> Object {
    match &mut object {
        Object::Symbol(symbol) => symbol.at = point(symbol.at),
        Object::Wire(wire) => {
            wire.from = point(wire.from);
            wire.to = point(wire.to);
        }
        Object::Label(label) => label.at = point(label.at),
        Object::NoConnect(mark) => mark.at = point(mark.at),
        _ => {}
    }
    object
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
