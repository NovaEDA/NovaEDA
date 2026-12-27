//! Putting another design into the one that is edited, and taking a part of it
//! out as a design of its own.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use nova_core::reference::{FreeReferences, natural_cmp, split_reference};
use nova_core::{
    Block, Build, Bundle, BundleNames, Command, FIRST_SHEET, Id, Object, Place, Point, Project,
    Renaming, Schematic, Sheet, Size, Variant, id_in, snap, whole,
};

use super::blocks::fit_pins;
use super::clipboard::{free_name, top_left};
use super::{EditError, Editor, GRID, map_points, object_of};

/// How another design is put into the one that is edited.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Joining {
    /// What it is called here, such as `Supply`.
    pub name: String,
    /// Where its top left goes on the shown sheet.
    pub at: Point,
    /// Whether its first sheet becomes a sheet of its own, which a block on the
    /// shown one leads to. If not, what is on it goes on the shown sheet.
    pub as_block: bool,
}

/// What puts another design into the one that is edited.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Joined {
    /// What does it.
    pub commands: Vec<Command>,
    /// What is new on the shown sheet.
    pub added: Vec<Id>,
    /// The symbols of the other design, and which ones they are in this one.
    /// Both are the IDs that they have in the whole design.
    pub symbols: HashMap<Id, Id>,
}

/// A part of a design that can stand alone.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Excerpt {
    /// What is on its sheets.
    pub schematic: Schematic,
    /// The symbols of the design that are in it, and which ones they are
    /// there. Both are the IDs that they have in the whole design.
    pub symbols: HashMap<Id, Id>,
}

impl Editor {
    /// Finds out what puts the sheets of another design into this one. Nothing
    /// is changed yet, so that what is on its board can come in the same step.
    ///
    /// Everything gets an ID of its own, and new sheets get new files, for
    /// which `is_taken` says whether there is one already, given by its path in
    /// the project. A reference that is in use here gets the next free number.
    /// What is said about the whole of the other design, such as its title and
    /// its simulations, is left out, but for the variants that its parts are
    /// different in.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::EmptyName`] if it is to be a block without a name,
    /// and [`EditError::Endless`] if a sheet of it is inside itself.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Project, Schematic};
    /// use nova_schematic::{Editor, Joining};
    ///
    /// let editor = Editor::new(Project::default());
    /// let joined = editor.joined(&Schematic::default(), &Joining::default(), |_| false);
    /// assert!(joined.unwrap().commands.is_empty());
    /// ```
    pub fn joined(
        &self,
        other: &Schematic,
        how: &Joining,
        is_taken: impl Fn(&str) -> bool,
    ) -> Result<Joined, EditError> {
        if other.ids().next().is_none() {
            return Ok(Joined::default());
        }
        let name = how.name.trim();
        if how.as_block && name.is_empty() {
            return Err(EditError::EmptyName);
        }
        let other = self.renumbered(other)?;
        let mut sheets = NewSheets::new(&self.project.schematic, is_taken);
        for (number, sheet) in other.sheets.iter().enumerate() {
            match number {
                0 if how.as_block => sheets.add(sheet, name),
                0 => drop(sheets.of.insert(sheet.id, self.place.sheet)),
                _ => sheets.add(sheet, sheet.title()),
            }
        }

        let new: HashMap<Id, Id> = other.ids().map(|id| (id, Id::new_v4())).collect();
        let mut commands = Vec::new();
        if sheets.all.len() > self.project.schematic.sheets.len() {
            commands.push(Command::SetSheets(sheets.all.clone()));
        }
        commands.extend(self.with_variants(&other));
        let mut added = Vec::new();
        let mut path = self.place.path.clone();
        if how.as_block {
            let block = self.block_for(&other, how, &sheets);
            let id = Id::new_v4();
            commands.push(Command::Add(id, Object::Block(block)));
            added.push(id);
            path.push(id);
        }
        let moved = self.moved(&other, how);
        let mut names = BundleNames::new(&self.project.schematic.groups);
        for id in other.ids() {
            let (Some(mut object), new_id) = (object_of(&other, id), new[&id]) else {
                continue;
            };
            let sheet = object.sheet().unwrap_or(FIRST_SHEET);
            rename(&mut object, &new, &mut sheets);
            object.set_sheet(sheets.of.get(&sheet).copied().unwrap_or(sheet));
            if sheet == FIRST_SHEET && !how.as_block {
                object = map_points(object, &moved);
                if let Object::Block(block) = &mut object {
                    block.name = self.next_block_name(&block.name, &commands);
                }
                added.push(new_id);
            }
            commands.push(Command::Add(new_id, object));
        }
        for group in other.groups.values() {
            let is_inside = group.sheet != FIRST_SHEET || how.as_block;
            // All on the shown sheet is one group, and one cannot be in another.
            if is_inside {
                let sheet = sheets.of.get(&group.sheet).copied();
                let members = group.members.iter().filter_map(|id| new.get(id).copied());
                let group = Bundle {
                    sheet: sheet.unwrap_or(group.sheet),
                    name: names.take(&group.name),
                    members: members.collect(),
                };
                commands.push(Command::Add(Id::new_v4(), Object::Group(group)));
            }
        }
        if !how.as_block && added.len() > 1 {
            let group = Bundle {
                sheet: self.place.sheet,
                name: names.take(if name.is_empty() {
                    BundleNames::FIRST
                } else {
                    name
                }),
                members: added.iter().copied().collect(),
            };
            commands.push(Command::Add(Id::new_v4(), Object::Group(group)));
        }
        Ok(Joined {
            commands: self.numbered(commands)?,
            added,
            symbols: places_of(&other, &path, &new),
        })
    }

    /// Another schematic, with references that are not in use in this design,
    /// neither on its sheets nor on its board. Those without a number stay.
    fn renumbered(&self, other: &Schematic) -> Result<Schematic, EditError> {
        let parts = self.project.board.parts.values();
        let mut used = self.references();
        used.extend(parts.map(|part| part.reference.clone()));
        let mut used = FreeReferences::new(used.iter().map(String::as_str));
        let whole = whole(other);
        let symbols = whole.schematic.symbols.iter();
        let mut symbols: Vec<(Id, &str)> = symbols
            .map(|(id, symbol)| (*id, symbol.reference.as_str()))
            .collect();
        symbols.sort_by(|(_, a), (_, b)| natural_cmp(a, b));
        // Those that are free are kept before any other gets a number.
        symbols
            .retain(|(_, reference)| split_reference(reference).is_some() && !used.add(reference));
        let mut renaming = Renaming::new(other);
        for (id, reference) in symbols {
            if let Some((prefix, _)) = split_reference(reference) {
                renaming.set(id, &used.take(prefix));
            }
        }
        applied(other.clone(), &renaming.commands())
    }

    /// Adds the variants that something of another schematic is different in
    /// and that this design does not have.
    fn with_variants(&self, other: &Schematic) -> Option<Command> {
        let mut variants = self.project.schematic.variants.clone();
        let missing = used_variants(other);
        let missing =
            missing.filter(|variant| !variants.iter().any(|own| own.name == variant.name));
        let missing: Vec<Variant> = missing.cloned().collect();
        let is_any = !missing.is_empty();
        variants.extend(missing);
        is_any.then_some(Command::SetVariants(variants))
    }

    /// The block that shows the first sheet of another schematic.
    fn block_for(
        &self,
        other: &Schematic,
        how: &Joining,
        sheets: &NewSheets<impl Fn(&str) -> bool>,
    ) -> Block {
        let first = sheets.of.get(&FIRST_SHEET);
        let sheet = sheets.all.iter().find(|sheet| Some(&sheet.id) == first);
        let mut block = Block {
            sheet: self.place.sheet,
            file: sheet.map(|sheet| sheet.file.clone()).unwrap_or_default(),
            name: self.next_block_name(how.name.trim(), &[]),
            at: snap(how.at, GRID),
            size: Size {
                width: 10 * GRID,
                height: 6 * GRID,
            },
            pins: Vec::new(),
            references: BTreeMap::new(),
            build: Build::default(),
        };
        fit_pins(other, &mut block, FIRST_SHEET);
        block
    }

    /// The name, or if a block on the shown sheet or one that is added has it,
    /// the same with the next free number.
    fn next_block_name(&self, name: &str, added: &[Command]) -> String {
        let new = added.iter().filter_map(|command| match command {
            Command::Add(_, Object::Block(block)) => Some(block),
            _ => None,
        });
        let blocks = self.page.blocks.values().chain(new);
        let names: Vec<String> = blocks.map(|block| block.name.to_lowercase()).collect();
        free_name(name, &names)
    }

    /// Where the points of the first sheet of another schematic go.
    fn moved(&self, other: &Schematic, how: &Joining) -> impl Fn(Point) -> Point + use<> {
        let page = other.page(FIRST_SHEET);
        let objects = page
            .ids()
            .filter_map(|id| Some((id, object_of(&page, id)?)));
        let corner = top_left(&objects.collect::<Vec<_>>());
        let by = Point {
            x: how.at.x.saturating_sub(corner.x),
            y: how.at.y.saturating_sub(corner.y),
        };
        let by = snap(by, GRID);
        move |point| Point {
            x: point.x.saturating_add(by.x),
            y: point.y.saturating_add(by.y),
        }
    }

    /// What is selected as a schematic of its own, with the sheets that its
    /// blocks show. Units whose symbol is not selected are a part of their own
    /// there. References are those that things have at the shown place. Gives
    /// nothing if nothing is selected.
    pub fn excerpt(&self) -> Option<Excerpt> {
        let pieces = self.pieces();
        if pieces.is_empty() {
            return None;
        }
        let own = &self.project.schematic;
        let mut schematic = Schematic::default();
        let mut commands: Vec<Command> = Vec::new();
        for (id, mut object) in pieces {
            object.set_sheet(FIRST_SHEET);
            commands.push(Command::Add(id, object));
        }
        let selected: HashMap<Id, Id> = self.selection.iter().map(|id| (*id, *id)).collect();
        for mut group in self.copied_groups(&selected) {
            group.sheet = FIRST_SHEET;
            commands.push(Command::Add(Id::new_v4(), Object::Group(group)));
        }
        schematic = applied(schematic, &commands).ok()?;
        for sheet in sheets_below(own, &schematic) {
            schematic.sheets.push(sheet.clone());
            schematic.add_page(sheet.id, own.page(sheet.id));
        }
        schematic.variants.clone_from(&own.variants);
        schematic.variants = used_variants(&schematic).cloned().collect();

        // The symbols as they are at the shown place.
        let all = whole(own);
        let of_unit = self.units.values();
        let of_unit: HashMap<Id, Id> = of_unit
            .map(|unit| (all.origin(unit.symbol), unit.symbol))
            .collect();
        let same = |place: &Place, id: Id| {
            let path = [self.place.path.as_slice(), place.path.as_slice()].concat();
            let here = id_in(&path, id);
            match all.schematic.symbols.contains_key(&here) {
                true => here,
                false => of_unit.get(&id).copied().unwrap_or(here),
            }
        };
        let mut symbols = HashMap::new();
        let mut renaming = Renaming::new(&schematic);
        for (place, _) in nova_core::places(&schematic) {
            for (id, symbol) in &schematic.symbols {
                if symbol.sheet == place.sheet {
                    let (before, after) = (same(&place, *id), id_in(&place.path, *id));
                    if let Some(known) = all.schematic.symbols.get(&before) {
                        renaming.set(after, &known.reference);
                    }
                    symbols.insert(before, after);
                }
            }
        }
        let commands = renaming.commands();
        Some(Excerpt {
            schematic: applied(schematic, &commands).ok()?,
            symbols,
        })
    }
}

/// The sheets that another design brings, and those that are there.
struct NewSheets<F> {
    /// All of them in their order.
    all: Vec<Sheet>,
    /// Their titles in small letters.
    titles: Vec<String>,
    is_taken: F,
    /// What the sheets of the other design are here.
    of: HashMap<Id, Id>,
    /// Their files, and which they are here.
    files: HashMap<String, String>,
}

impl<F: Fn(&str) -> bool> NewSheets<F> {
    fn new(schematic: &Schematic, is_taken: F) -> Self {
        let all = schematic.sheets.clone();
        NewSheets {
            titles: (all.iter().map(|sheet| sheet.title().to_lowercase())).collect(),
            all,
            is_taken,
            of: HashMap::new(),
            files: HashMap::new(),
        }
    }

    /// Adds one that is called `name`, or the same with a number.
    fn add(&mut self, sheet: &Sheet, name: &str) {
        let name = free_name(name, &self.titles);
        let new = Sheet {
            frame: sheet.frame,
            ..Sheet::new(name.clone(), self.free_file(&name))
        };
        self.titles.push(name.to_lowercase());
        self.of.insert(sheet.id, new.id);
        self.files.insert(sheet.file.clone(), new.file.clone());
        self.all.push(new);
    }

    /// A file that is neither there nor that of a sheet.
    fn free_file(&self, name: &str) -> String {
        Sheet::free_file(name, |file| {
            let lower = file.to_lowercase();
            let mut sheets = self.all.iter();
            let mut files = self.files.values();
            sheets.any(|sheet| sheet.file.to_lowercase() == lower)
                || files.any(|known| known.to_lowercase() == lower)
                || (self.is_taken)(file)
        })
    }

    /// What the file of a block is here. One that the other design does not
    /// have must not be one of this design.
    fn file_of(&mut self, file: &str) -> String {
        if let Some(known) = self.files.get(file) {
            return known.clone();
        }
        let free = self.free_file(Sheet::new("", file).title());
        self.files.insert(file.to_string(), free.clone());
        free
    }
}

/// Lets something of another design name what that is called here.
fn rename(
    object: &mut Object,
    new: &HashMap<Id, Id>,
    sheets: &mut NewSheets<impl Fn(&str) -> bool>,
) {
    let new = |id: &Id| new.get(id).copied().unwrap_or(*id);
    match object {
        Object::Unit(unit) => unit.symbol = new(&unit.symbol),
        Object::Block(block) => {
            block.file = sheets.file_of(&block.file);
            let references = std::mem::take(&mut block.references).into_iter();
            block.references = references
                .map(|(path, name)| (path.iter().map(new).collect(), name))
                .collect();
        }
        _ => {}
    }
}

/// Which symbols those of a schematic are if its first sheet is where `path`
/// leads to and everything has a new ID.
fn places_of(other: &Schematic, path: &[Id], new: &HashMap<Id, Id>) -> HashMap<Id, Id> {
    let mut on_sheet: HashMap<Id, Vec<Id>> = HashMap::new();
    for (id, symbol) in &other.symbols {
        on_sheet.entry(symbol.sheet).or_default().push(*id);
    }
    let mut symbols = HashMap::new();
    for (place, _) in nova_core::places(other) {
        let root = place.path.first().and_then(|id| other.blocks.get(id));
        let root = root.map_or(place.sheet, |block| block.sheet);
        // A sheet beside the first one is one beside others here as well.
        let start = if root == FIRST_SHEET { path } else { &[] };
        let inside = place.path.iter().filter_map(|id| new.get(id));
        let inside: Vec<Id> = start.iter().chain(inside).copied().collect();
        for id in on_sheet.get(&place.sheet).into_iter().flatten() {
            symbols.insert(id_in(&place.path, *id), id_in(&inside, new[id]));
        }
    }
    symbols
}

/// The sheets of a design that the blocks of a part of it lead to.
fn sheets_below<'a>(own: &'a Schematic, part: &Schematic) -> Vec<&'a Sheet> {
    let mut files: VecDeque<&str> = part.blocks.values().map(|block| &*block.file).collect();
    let mut seen: HashSet<Id> = HashSet::new();
    let mut found = Vec::new();
    while let Some(file) = files.pop_front() {
        let sheet = own.sheets.iter().skip(1).find(|sheet| sheet.file == file);
        if let Some(sheet) = sheet.filter(|sheet| seen.insert(sheet.id)) {
            found.push(sheet);
            let blocks = own.blocks.values().filter(|block| block.sheet == sheet.id);
            files.extend(blocks.map(|block| &*block.file));
        }
    }
    // In the order that the design has them in.
    found.sort_by_key(|sheet| own.sheets.iter().position(|own| own.id == sheet.id));
    found
}

/// The variants of a schematic that something on its sheets is different in.
fn used_variants(schematic: &Schematic) -> impl Iterator<Item = &Variant> {
    let symbols = schematic.symbols.values().map(|symbol| &symbol.build);
    let builds = symbols.chain(schematic.blocks.values().map(|block| &block.build));
    let used: BTreeSet<&String> = builds.flat_map(|build| build.variants.keys()).collect();
    let variants = schematic.variants.iter();
    variants.filter(move |variant| used.contains(&variant.name))
}

/// A schematic after some commands.
fn applied(schematic: Schematic, commands: &[Command]) -> Result<Schematic, EditError> {
    let mut project = Project {
        schematic,
        ..Project::default()
    };
    for command in commands {
        command.apply(&mut project)?;
    }
    Ok(project.schematic)
}
