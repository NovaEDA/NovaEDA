//! A design being edited.

mod add;
mod clipboard;
mod properties;
mod transform;

use std::collections::BTreeSet;

use nova_core::{
    Alike, Command, CommandError, Footprint, History, Id, Module, Object, PlacedSymbol, Point,
    Project, SymbolLibrary, nets,
};

use crate::pick::Index;
use crate::{Drawing, Highlight, Tool, draw};

pub(crate) use add::path;

/// The grid that pins, wires and labels are on, `1.27mm`.
pub const GRID: i64 = 1_270_000;

/// One full turn in millidegrees.
const FULL_TURN: u32 = 360_000;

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
    /// The net that is shown apart from the others.
    pub(crate) highlight: Option<Highlight>,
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
            highlight: None,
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

    /// Uses a symbol library in the place of the one of its name, or beside the
    /// others. The parts on the sheet are then drawn and connected as it says.
    /// This is not a step: libraries are not part of the schematic.
    pub fn set_library(&mut self, library: SymbolLibrary) {
        let libraries = &mut self.project.libraries.symbols;
        match libraries
            .iter_mut()
            .find(|known| known.name == library.name)
        {
            Some(known) => *known = library,
            None => libraries.push(library),
        }
        self.changed();
    }

    /// Uses a module in the place of the one of its name, or beside the others.
    /// This is not a step either.
    pub fn set_library_module(&mut self, module: Module) {
        let modules = &mut self.project.libraries.modules.modules;
        match modules.iter_mut().find(|known| known.name == module.name) {
            Some(known) => *known = module,
            None => modules.push(module),
        }
        self.changed();
    }

    /// Uses a footprint in the place of the one of its name, or beside the
    /// others. This is not a step either.
    pub fn set_library_footprint(&mut self, footprint: Footprint) {
        let footprints = &mut self.project.libraries.footprints;
        match footprints
            .iter_mut()
            .find(|known| known.name == footprint.name)
        {
            Some(known) => *known = footprint,
            None => footprints.push(footprint),
        }
        self.changed();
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
        let ids: Vec<Id> = self.project.schematic.ids().collect();
        self.select(ids);
    }

    /// Selects everything that has the same value, footprint or net as
    /// something that is selected.
    pub fn select_alike(&mut self, how: Alike) {
        let schematic = &self.project.schematic;
        let mut alike = self.selection.clone();
        if how == Alike::Net {
            for net in nets(&self.project) {
                let lines = net.wires.iter().chain(&net.labels);
                if lines.clone().any(|id| self.selection.contains(id)) {
                    alike.extend(lines);
                }
            }
            return self.select(alike);
        }
        let of = |symbol: &PlacedSymbol| match how {
            Alike::Footprint => symbol.footprint.clone(),
            _ => Some(symbol.value.clone()).filter(|value| !value.is_empty()),
        };
        let selected = self.selection.iter();
        let selected = selected.filter_map(|id| of(schematic.symbols.get(id)?));
        let meant: BTreeSet<String> = selected.collect();
        let symbols = schematic.symbols.iter();
        let same = symbols.filter(|(_, symbol)| of(symbol).is_some_and(|it| meant.contains(&it)));
        alike.extend(same.map(|(id, _)| id));
        self.select(alike);
    }

    /// A copy of the object on the schematic with this ID.
    pub fn object(&self, id: Id) -> Option<Object> {
        let schematic = &self.project.schematic;
        (schematic.symbols.get(&id).cloned().map(Object::Symbol))
            .or_else(|| schematic.wires.get(&id).copied().map(Object::Wire))
            .or_else(|| schematic.labels.get(&id).cloned().map(Object::Label))
            .or_else(|| (schematic.no_connects.get(&id).copied()).map(Object::NoConnect))
            .or_else(|| schematic.sketches.get(&id).cloned().map(Object::Sketch))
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
        self.follow_highlight();
    }

    /// Makes one step of commands, which can be for the board of the design
    /// too, and shows the design as it then is.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`], and changes nothing, if one of them
    /// does not fit the design.
    pub fn execute(
        &mut self,
        name: impl Into<String>,
        commands: Vec<Command>,
    ) -> Result<(), EditError> {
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
            [(_, Object::Sketch(sketch))] => format!("{verb} {}", sketch.ink.shape.name()),
            selected => format!("{verb} {} objects", selected.len()),
        }
    }

    fn references(&self) -> impl Iterator<Item = &str> {
        let symbols = self.project.schematic.symbols.values();
        symbols.map(|symbol| symbol.reference.as_str())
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
        Object::Sketch(sketch) => sketch.ink.shape = sketch.ink.shape.map(point),
        _ => {}
    }
    object
}

/// The points that an object of a schematic is given by.
fn points_of(object: &Object) -> Vec<Point> {
    match object {
        Object::Symbol(symbol) => vec![symbol.at],
        Object::Wire(wire) => vec![wire.from, wire.to],
        Object::Label(label) => vec![label.at],
        Object::NoConnect(mark) => vec![mark.at],
        Object::Sketch(sketch) => sketch.ink.shape.points(),
        _ => Vec::new(),
    }
}
