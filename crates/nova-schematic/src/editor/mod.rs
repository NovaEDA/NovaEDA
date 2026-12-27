//! A design being edited.

mod add;
mod artwork;
mod blocks;
mod buses;
mod clipboard;
mod group;
mod leads;
mod parts;
mod pieces;
mod properties;
mod sheets;
mod simulations;
mod transform;
mod units;
mod variants;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use nova_core::{
    Alike, Command, CommandError, Footprint, History, Id, Module, Object, Place, PlacedSymbol,
    Point, Project, Schematic, ShownUnit, Size, SymbolLibrary, nets, number_copies, whole,
};

use crate::draw::{draw_page, parts_of};
use crate::pick::Index;
use crate::{Drawing, Highlight, Tool};

pub(crate) use add::path;
pub use blocks::PinStep;
pub(crate) use blocks::rectangle;
use clipboard::Clipboard;
pub use group::SheetKind;
pub use leads::{LeadEnd, Leads, Led};
pub use parts::PartTexts;
pub use pieces::{Excerpt, Joined, Joining};
pub use simulations::SIMULATIONS_STEP;
pub use units::PartUnit;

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
    /// Another sheet has the name.
    #[error("another sheet is called {0:?}")]
    SheetName(String),
    /// The first sheet was to be deleted.
    #[error("the first sheet cannot be deleted")]
    FirstSheet,
    /// The sheet of a block was to be deleted.
    #[error("the block {0:?} shows this sheet")]
    InBlock(String),
    /// A block was to show a sheet that it is on itself.
    #[error("a sheet cannot be inside itself")]
    Endless,
    /// Another block on the sheet has the name.
    #[error("another block is called {0:?}")]
    BlockName(String),
    /// Another variant has the name.
    #[error("another variant is called {0:?}")]
    VariantName(String),
    /// Another simulation has the name.
    #[error("another simulation is called {0:?}")]
    SimulationName(String),
    /// Another column of the bill of materials shows the same.
    #[error("there are two columns for {0:?}")]
    ColumnName(String),
    /// What is known about a part cannot be called so.
    #[error("a property cannot be called {0:?}")]
    FieldName(String),
    /// The part has no unit of the name.
    #[error("the part has no unit {0:?}")]
    UnknownUnit(String),
    /// The unit is on a sheet already.
    #[error("unit {0} is on a sheet already")]
    UnitPlaced(String),
    /// Paper cannot have the size.
    #[error("the sides of the paper must be between 50 mm and 5 m")]
    PaperSize,
    /// The object to change is not there.
    #[error("there is no such object")]
    Missing,
    /// A change could not be applied.
    #[error(transparent)]
    Command(#[from] CommandError),
}

/// A design with what editing it needs: the sheet that is shown, the
/// selection on it, the clipboard, the tool in hand and the history of named
/// steps.
///
/// A sheet that blocks show is at several places in the design. What is on it
/// has one [`Id`] here, but [another one](Editor::whole_id) for each place in
/// nets, on the board and in what a check finds.
#[derive(Debug)]
pub struct Editor {
    project: Project,
    history: History,
    /// The sheet that is shown, and the blocks that lead to it.
    place: Place,
    /// All of them with their titles.
    places: Vec<(Place, String)>,
    /// The name of the variant that is shown and changed, or `None` for the
    /// design itself.
    variant: Option<String>,
    /// What is on the shown sheet, as the variant has it.
    pub(crate) page: Schematic,
    /// What the further units on it are drawn as.
    pub(crate) units: BTreeMap<Id, ShownUnit>,
    selection: BTreeSet<Id>,
    /// The kinds of things that are not picked.
    passed_over: BTreeSet<SheetKind>,
    clipboard: Clipboard,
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
        let place = Place::default();
        let (page, units) = (
            project.schematic.page_at(&place),
            project.schematic.units_at(&place),
        );
        let places = nova_core::places(&project.schematic);
        let drawing = draw_page(&project, &page, &units, &places, &place);
        let parts = parts_of(&page, &units);
        let index = Index::new(&project.libraries, &page, parts, &drawing);
        Editor {
            place,
            places,
            project,
            history,
            variant: None,
            page,
            units,
            selection: BTreeSet::new(),
            passed_over: BTreeSet::new(),
            clipboard: Clipboard::default(),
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

    /// The shown sheet as it is drawn now.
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

    /// Selects these objects and no others. IDs of nothing, and of what is on
    /// another sheet than the shown one, are left out. [`Editor::show`] goes
    /// to their sheet.
    pub fn select(&mut self, ids: impl IntoIterator<Item = Id>) {
        self.selection = ids.into_iter().filter(|id| self.is_shown(*id)).collect();
        self.pivot = None;
    }

    /// Whether an object is on the sheet that is shown.
    fn is_shown(&self, id: Id) -> bool {
        let sheet = self.object(id).and_then(|object| object.sheet());
        sheet == Some(self.place.sheet)
    }

    /// Selects everything on the shown sheet that can be picked.
    pub fn select_all(&mut self) {
        let ids: Vec<Id> = self.page.ids().filter(|id| self.is_picked(*id)).collect();
        self.select(ids);
    }

    /// Selects everything on the shown sheet that has the same value, footprint
    /// or net as something that is selected.
    pub fn select_alike(&mut self, how: Alike) {
        let schematic = &self.project.schematic;
        let mut alike = self.selection.clone();
        if how == Alike::Net {
            let ids = self.page.ids().map(|id| (self.whole_id(id), id));
            let own: HashMap<Id, Id> = ids.collect();
            for net in nets(&self.project) {
                let lines = net.wires.iter().chain(&net.labels);
                let lines = lines.filter_map(|id| own.get(id).copied());
                if lines.clone().any(|id| self.selection.contains(&id)) {
                    alike.extend(lines);
                }
            }
            return self.select(alike);
        }
        let of = |symbol: &PlacedSymbol| match how {
            Alike::Footprint => symbol.footprint.clone(),
            _ => {
                let value = symbol.value_in(self.variant());
                Some(value.to_string()).filter(|value| !value.is_empty())
            }
        };
        let selected = self.symbols_of(self.selection.iter().copied());
        let selected = selected.iter();
        let selected = selected.filter_map(|id| of(schematic.symbols.get(id)?));
        let meant: BTreeSet<String> = selected.collect();
        let same = self.parts().filter(|(id, _)| {
            let symbol = self.symbol_of(*id);
            let symbol = symbol.and_then(|id| schematic.symbols.get(&id));
            (symbol.and_then(of)).is_some_and(|it| meant.contains(&it))
        });
        alike.extend(same.map(|(id, _)| id));
        self.select(alike);
    }

    /// A copy of the object on the schematic with this ID. A symbol has the
    /// reference that is its own, which [`Editor::page`] shows for the place.
    pub fn object(&self, id: Id) -> Option<Object> {
        object_of(&self.project.schematic, id)
    }

    fn selected(&self) -> Vec<(Id, Object)> {
        (self.selection.iter())
            .filter_map(|&id| Some((id, self.object(id)?)))
            .collect()
    }

    /// Draws the design again and forgets what is no longer there.
    fn changed(&mut self) {
        self.revision += 1;
        self.draw();
        let mut selection = std::mem::take(&mut self.selection);
        selection.retain(|id| self.is_shown(*id));
        self.selection = selection;
        self.pivot = None;
        self.follow_highlight();
        self.follow_tool();
    }

    /// Draws the shown sheet, or if that place is gone, the same sheet at
    /// another one, the one it was in, or the first one.
    fn draw(&mut self) {
        let schematic = &self.project.schematic;
        self.places = nova_core::places(schematic);
        let mut places = self.places.iter().map(|(place, _)| place);
        if !places.any(|place| *place == self.place) {
            let places = self.places.iter().map(|(place, _)| place);
            let same = places.clone().find(|place| place.sheet == self.place.sheet);
            let around = places.filter(|place| self.place.path.starts_with(&place.path));
            let around = around.max_by_key(|place| place.path.len());
            let found = same.or(around).cloned();
            self.place = found.unwrap_or_default();
        }
        let variants = &schematic.variants;
        self.variant = (self.variant.take())
            .filter(|name| variants.iter().any(|variant| variant.name == *name));
        let built = schematic.in_variant(self.variant.as_deref());
        self.page = built.page_at(&self.place);
        self.units = built.units_at(&self.place);
        let (page, units) = (&self.page, &self.units);
        self.drawing = draw_page(&self.project, page, units, &self.places, &self.place);
        let parts = parts_of(page, units);
        self.index = Index::new(&self.project.libraries, page, parts, &self.drawing);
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

    /// Makes one step that adds or moves something, in which the symbols of a
    /// sheet that is used several times are numbered for each time.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Endless`] if a sheet would be inside itself, and
    /// [`EditError::Command`] if one of the commands does not fit.
    fn execute_numbered(
        &mut self,
        name: impl Into<String>,
        commands: Vec<Command>,
    ) -> Result<(), EditError> {
        self.execute(name, self.numbered(commands)?)
    }

    /// Some commands with those that number the symbols of a sheet that is used
    /// several times, as [`Editor::execute_numbered`] does.
    fn numbered(&self, mut commands: Vec<Command>) -> Result<Vec<Command>, EditError> {
        let before = &self.project.schematic;
        let has_block = commands.iter().any(|command| {
            matches!(
                command,
                Command::Add(_, Object::Block(_)) | Command::Replace(_, Object::Block(_))
            )
        });
        if has_block || !before.blocks.is_empty() {
            let mut after = Project {
                schematic: before.clone(),
                ..Project::default()
            };
            for command in &commands {
                command.apply(&mut after)?;
            }
            let endless = |schematic: &Schematic| whole(schematic).endless.len();
            if has_block && endless(&after.schematic) > endless(before) {
                return Err(EditError::Endless);
            }
            commands.extend(number_copies(&after, before));
        }
        Ok(commands)
    }

    /// Such as `Move R1` or `Delete 3 objects`.
    fn step_name(&self, verb: &str) -> String {
        match self.selected().as_slice() {
            [(id, Object::Symbol(_) | Object::Unit(_))] => {
                let called = self.part(*id).map(|part| self.called(part));
                format!("{verb} {}", called.unwrap_or_default())
            }
            [(_, Object::Block(block))] => format!("{verb} block {}", self.block_title(block)),
            [(_, Object::Bus(_))] => format!("{verb} bus"),
            [(_, Object::Wire(_))] => format!("{verb} wire"),
            [(_, Object::Label(label))] => format!("{verb} label {}", label.name),
            [(_, Object::NoConnect(_))] => format!("{verb} no-connect mark"),
            [(_, Object::Sketch(sketch))] => format!("{verb} {}", sketch.ink.shape.name()),
            selected => format!("{verb} {} objects", selected.len()),
        }
    }

    /// The references of all parts, with those that only blocks know.
    fn references(&self) -> Vec<String> {
        let whole = whole(&self.project.schematic);
        let symbols = whole.schematic.symbols.values();
        symbols.map(|symbol| symbol.reference.clone()).collect()
    }

    /// Takes back the last step. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        // What takes back a step just taken always applies.
        self.travel(|history, project| history.undo(project))
            .unwrap_or(false)
    }

    /// Takes a step that was taken back. Returns whether there was one.
    pub fn redo(&mut self) -> bool {
        self.travel(|history, project| history.redo(project))
            .unwrap_or(false)
    }

    /// Goes to where `position` steps were taken, back or forth.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if a step cannot be applied.
    pub fn go_to(&mut self, position: usize) -> Result<(), EditError> {
        self.travel(|history, project| history.go_to(project, position))?;
        Ok(())
    }

    /// Goes through the history, and to a sheet on which that changes
    /// something, if it changes nothing on the shown one.
    fn travel<T>(
        &mut self,
        go: impl FnOnce(&mut History, &mut Project) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        let mut before = self.project.schematic.clone();
        let result = go(&mut self.history, &mut self.project);
        let schematic = &self.project.schematic;
        // These are on no sheet, though the file of the first one has them.
        before.exceptions.clone_from(&schematic.exceptions);
        before.levels.clone_from(&schematic.levels);
        let changed = schematic.sheets_changed(&before);
        if !changed.contains(&self.place.sheet) {
            let places = nova_core::places(schematic);
            let mut places = places.into_iter().map(|(place, _)| place);
            if let Some(place) = places.find(|place| changed.contains(&place.sheet)) {
                self.leave_sheet();
                self.place = place;
            }
        }
        self.changed();
        result
    }
}

/// A copy of the object of a schematic with this ID.
pub(crate) fn object_of(schematic: &Schematic, id: Id) -> Option<Object> {
    (schematic.symbols.get(&id).cloned().map(Object::Symbol))
        .or_else(|| schematic.units.get(&id).cloned().map(Object::Unit))
        .or_else(|| schematic.wires.get(&id).copied().map(Object::Wire))
        .or_else(|| schematic.buses.get(&id).copied().map(Object::Bus))
        .or_else(|| schematic.labels.get(&id).cloned().map(Object::Label))
        .or_else(|| (schematic.no_connects.get(&id).copied()).map(Object::NoConnect))
        .or_else(|| schematic.blocks.get(&id).cloned().map(Object::Block))
        .or_else(|| schematic.sketches.get(&id).cloned().map(Object::Sketch))
}

/// The object with its points moved.
fn map_points(mut object: Object, point: &dyn Fn(Point) -> Point) -> Object {
    match &mut object {
        Object::Symbol(symbol) => symbol.at = point(symbol.at),
        Object::Unit(unit) => unit.at = point(unit.at),
        Object::Wire(wire) | Object::Bus(wire) => {
            wire.from = point(wire.from);
            wire.to = point(wire.to);
        }
        Object::Block(block) => {
            // Its corners can change places.
            let (one, two) = (point(block.at), point(block.end()));
            let least = |a: i64, b: i64| (a.min(b), a.max(b).saturating_sub(a.min(b)));
            let ((x, width), (y, height)) = (least(one.x, two.x), least(one.y, two.y));
            block.at = Point { x, y };
            block.size = Size { width, height };
            for pin in &mut block.pins {
                pin.at = point(pin.at);
            }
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
        Object::Unit(unit) => vec![unit.at],
        Object::Wire(wire) | Object::Bus(wire) => vec![wire.from, wire.to],
        Object::Block(block) => vec![block.at, block.end()],
        Object::Label(label) => vec![label.at],
        Object::NoConnect(mark) => vec![mark.at],
        Object::Sketch(sketch) => sketch.ink.shape.points(),
        _ => Vec::new(),
    }
}
