//! The design with every sheet as often as it is used.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::reference::{FreeReferences, split_reference};
use crate::{
    Block, Build, Command, FIRST_SHEET, Fields, Id, Object, PlacedSymbol, Project, Role, Schematic,
    Sheet, Variation,
};

/// How many sheets are looked at. Sheets that are in one another several times
/// can stand for more than anyone could.
const MOST_PLACES: usize = 1000;

/// How many bytes of a title or a reference are put into other names.
const LONGEST: usize = 200;

/// How many bytes the copies of sheets take at most, about.
const MOST_BYTES: usize = 200_000_000;

/// The start of a text that is put into many names. Few are ever cut.
pub(crate) fn short(text: &str) -> &str {
    &text[..text.floor_char_boundary(LONGEST)]
}

/// Where a sheet is in the design.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    /// The blocks that lead to it, the outermost first. Empty for a sheet that
    /// no block shows.
    pub path: Vec<Id>,
    /// The sheet.
    pub sheet: Id,
}

impl Place {
    /// The ID of the sheet there, by which it is found in a [`Whole`].
    pub fn id(&self) -> Id {
        id_in(&self.path, self.sheet)
    }
}

/// A further unit of a part as it is shown at a place.
#[derive(Debug, Clone, PartialEq)]
pub struct ShownUnit {
    /// The ID that its symbol has in the whole design.
    pub symbol: Id,
    /// The part as the unit shows it: with all that is said about it, but with
    /// the unit and where that is.
    pub part: PlacedSymbol,
}

/// The ID that something on a sheet has in the whole design, if these blocks
/// lead to the sheet. It is always the same for them.
///
/// # Examples
///
/// ```
/// use nova_core::{Id, id_in};
///
/// let (block, symbol) = (Id::from_u128(1), Id::from_u128(2));
/// assert_eq!(id_in(&[], symbol), symbol);
/// assert_ne!(id_in(&[block], symbol), symbol);
/// ```
pub fn id_in(path: &[Id], id: Id) -> Id {
    if path.is_empty() {
        return id;
    }
    let bytes = path.iter().chain([&id]).flat_map(|id| id.as_bytes());
    crate::model::hashed_id(bytes.copied())
}

/// A schematic in which each sheet is there once for every time it is used,
/// with [IDs](id_in) and references of its own. Nets, lists of parts and the
/// board are about this one. The texts and figures of sheets that blocks show
/// are left out, as they are only to look at.
#[derive(Debug)]
pub struct Whole<'a> {
    /// All of it. Its sheets are called after the blocks that lead to them,
    /// such as `Left/Filter`.
    pub schematic: Cow<'a, Schematic>,
    /// Where its sheets are, in the same order.
    pub places: Vec<Place>,
    /// Blocks, by their IDs in the whole design, whose sheet is one that they
    /// are on themselves, over however many blocks. They show nothing.
    pub endless: Vec<Id>,
    /// Whether there would be too many sheets. Some are then missing.
    pub is_cut: bool,
    /// The IDs of the schematic itself.
    origins: HashMap<Id, Id>,
    /// The sheet of each block.
    shown: HashMap<Id, Id>,
}

impl Whole<'_> {
    /// The ID that something has on the schematic itself.
    pub fn origin(&self, id: Id) -> Id {
        self.origins.get(&id).copied().unwrap_or(id)
    }

    /// Where a sheet of the whole design is.
    pub fn place_of(&self, sheet: Id) -> Option<&Place> {
        let sheets = self.schematic.sheets.iter();
        let mut both = sheets.zip(&self.places);
        both.find(|(known, _)| known.id == sheet)
            .map(|(_, place)| place)
    }

    /// The sheet that a block shows, both of the whole design.
    pub(crate) fn shown_by(&self, block: Id) -> Option<Id> {
        self.shown.get(&block).copied()
    }
}

/// Where the sheets of a schematic are, with what each is called there. Sheets
/// that no block shows come in their order, and after each those its blocks
/// lead to, from top to bottom.
///
/// # Examples
///
/// ```
/// use nova_core::{Schematic, places};
///
/// let places = places(&Schematic::default());
/// assert_eq!(places[0].1, "Main");
/// ```
pub fn places(schematic: &Schematic) -> Vec<(Place, String)> {
    walk(schematic).places
}

/// What going through all sheets finds.
#[derive(Default)]
struct Walk {
    places: Vec<(Place, String)>,
    /// The block and its sheet, each in the whole design.
    shown: HashMap<Id, Id>,
    endless: Vec<Id>,
    is_cut: bool,
}

/// The blocks of each sheet, from top to bottom.
type Blocks<'a> = HashMap<Id, Vec<(Id, &'a Block)>>;

fn walk(schematic: &Schematic) -> Walk {
    let mut found = Walk::default();
    let mut blocks: Blocks = HashMap::new();
    for (id, block) in &schematic.blocks {
        blocks.entry(block.sheet).or_default().push((*id, block));
    }
    for blocks in blocks.values_mut() {
        blocks.sort_by_key(|(id, block)| (block.at.y, block.at.x, *id));
    }
    let sheets: HashMap<&str, &Sheet> = (schematic.sheets.iter().skip(1).rev())
        .map(|sheet| (sheet.file.as_str(), sheet))
        .collect();
    let in_blocks: HashSet<Id> = (schematic.blocks.values())
        .filter_map(|block| Some(sheets.get(block.file.as_str())?.id))
        .collect();
    let mut seen: HashSet<Id> = HashSet::new();
    // At last those that only show each other.
    for is_last in [false, true] {
        for (number, sheet) in schematic.sheets.iter().enumerate() {
            let is_root = number == 0 || is_last || !in_blocks.contains(&sheet.id);
            if is_root && !seen.contains(&sheet.id) {
                let place = Place {
                    path: Vec::new(),
                    sheet: sheet.id,
                };
                let title = short(sheet.title()).to_string();
                enter(
                    place,
                    title,
                    &mut vec![sheet.id],
                    &blocks,
                    &sheets,
                    &mut seen,
                    &mut found,
                );
            }
        }
    }
    found
}

/// Goes to a sheet and to all that its blocks show. `open` are the sheets that
/// it is in, with itself.
fn enter(
    place: Place,
    title: String,
    open: &mut Vec<Id>,
    blocks: &Blocks,
    sheets: &HashMap<&str, &Sheet>,
    seen: &mut HashSet<Id>,
    found: &mut Walk,
) {
    if found.places.len() == MOST_PLACES {
        found.is_cut = true;
        return;
    }
    seen.insert(place.sheet);
    let path = place.path.clone();
    let own = blocks.get(&place.sheet);
    let is_first = place.sheet == FIRST_SHEET;
    found.places.push((place, title.clone()));
    for (id, block) in own.into_iter().flatten() {
        let block_id = id_in(&path, *id);
        let Some(sheet) = sheets.get(block.file.as_str()) else {
            continue;
        };
        if open.contains(&sheet.id) {
            found.endless.push(block_id);
            continue;
        }
        if found.is_cut {
            return;
        }
        let name = match block.name.as_str() {
            "" => sheet.title(),
            name => name,
        };
        let mut name = match is_first {
            true => short(name).to_string(),
            false => format!("{title}/{}", short(name)),
        };
        name.truncate(name.floor_char_boundary(LONGEST));
        let place = Place {
            path: path.iter().copied().chain([*id]).collect(),
            sheet: sheet.id,
        };
        found.shown.insert(block_id, place.id());
        open.push(sheet.id);
        enter(place, name, open, blocks, sheets, seen, found);
        open.pop();
    }
}

/// Makes the whole design of a schematic. Without blocks it is the same.
///
/// # Examples
///
/// ```
/// use nova_core::{Schematic, whole};
///
/// let schematic = Schematic::default();
/// assert_eq!(*whole(&schematic).schematic, schematic);
/// ```
pub fn whole(schematic: &Schematic) -> Whole<'_> {
    let Walk {
        places,
        shown,
        endless,
        mut is_cut,
    } = walk(schematic);
    if schematic.blocks.is_empty() {
        return Whole {
            schematic: Cow::Borrowed(schematic),
            places: places.into_iter().map(|(place, _)| place).collect(),
            endless,
            is_cut,
            origins: HashMap::new(),
            shown,
        };
    }
    let mut all = Schematic {
        sheets: Vec::with_capacity(places.len()),
        variants: schematic.variants.clone(),
        simulations: schematic.simulations.clone(),
        ..Schematic::default()
    };
    let mut origins = HashMap::new();
    let mut pages: HashMap<Id, Schematic> = HashMap::new();
    let mut kept = Vec::with_capacity(places.len());
    let mut room = MOST_BYTES;
    let mut places_of: HashMap<Id, Vec<Place>> = HashMap::new();
    if !schematic.units.is_empty() {
        for (place, _) in &places {
            let places = places_of.entry(place.sheet).or_default();
            places.push(place.clone());
        }
    }
    for (place, title) in places {
        let Some(sheet) = schematic.sheet(place.sheet) else {
            continue;
        };
        let page = (pages.entry(place.sheet)).or_insert_with(|| schematic.page(place.sheet));
        if !place.path.is_empty() {
            page.sketches.clear();
            page.groups.clear();
            room = room.saturating_sub(bytes_of(page));
        }
        if room == 0 {
            is_cut = true;
            break;
        }
        let id = place.id();
        let is_in_block = !place.path.is_empty();
        all.sheets.push(Sheet {
            id,
            name: match is_in_block {
                true => title,
                false => sheet.name.clone(),
            },
            file: sheet.file.clone(),
            frame: sheet.frame,
        });
        let mut page = page.clone();
        if is_in_block {
            let is_left_out = schematic.is_way_left_out(&place.path);
            for (id, symbol) in &mut page.symbols {
                symbol.build.is_left_out |= is_left_out;
                if let Some((_, reference)) = own_reference(schematic, &place.path, *id) {
                    symbol.reference.clone_from(reference);
                }
            }
            for id in page.ids() {
                origins.insert(id_in(&place.path, id), id);
            }
            page = page.with_ids(|id| id_in(&place.path, id));
        }
        name_symbols(&mut page, schematic, &place, &places_of);
        all.add_page(id, page);
        kept.push(place);
    }
    Whole {
        schematic: Cow::Owned(all),
        places: kept,
        endless,
        is_cut,
        origins,
        shown,
    }
}

/// Lets the units on the sheet of a place name the symbols of the whole design.
/// A symbol on another sheet that is used several times is the one that is in
/// the most blocks with the unit.
fn name_symbols(
    page: &mut Schematic,
    schematic: &Schematic,
    place: &Place,
    places: &HashMap<Id, Vec<Place>>,
) {
    let mut known: HashMap<Id, &[Id]> = HashMap::new();
    for unit in page.units.values_mut() {
        let Some(symbol) = schematic.symbols.get(&unit.symbol) else {
            continue;
        };
        let path = *known.entry(symbol.sheet).or_insert_with(|| {
            let places = places.get(&symbol.sheet).into_iter().flatten();
            nearest(place, places)
        });
        unit.symbol = id_in(path, unit.symbol);
    }
}

/// The blocks that lead to the one of some places that is in the most blocks
/// with `place`. The first one of those that are as near counts.
fn nearest<'a>(place: &Place, places: impl DoubleEndedIterator<Item = &'a Place>) -> &'a [Id] {
    let shared = |other: &&Place| {
        let both = place.path.iter().zip(&other.path);
        both.take_while(|(a, b)| a == b).count()
    };
    let nearest = places.rev().max_by_key(shared);
    nearest.map_or(&[], |place| place.path.as_slice())
}

/// About how much a copy of a sheet takes.
fn bytes_of(page: &Schematic) -> usize {
    // With the entries of all maps that are made of it.
    const OBJECT: usize = 300;
    let named = |fields: &Fields| {
        let fields = fields.iter();
        let sizes = fields.map(|(name, text)| OBJECT + name.len() + text.len());
        sizes.sum::<usize>()
    };
    let build = |build: &Build| {
        let variants = build.variants.iter().map(|(name, variation)| {
            // All that there is, so that nothing new is forgotten here.
            let Variation {
                is_fitted: _,
                value,
                lib,
                fields,
            } = variation;
            let texts = [value, lib].into_iter().flatten();
            OBJECT + name.len() + texts.map(String::len).sum::<usize>() + named(fields)
        });
        variants.sum::<usize>()
    };
    let symbols = page.symbols.values().map(|symbol| {
        let PlacedSymbol {
            sheet: _,
            lib,
            unit,
            reference,
            value,
            footprint,
            fields,
            at: _,
            turn: _,
            flip: _,
            build: built,
            spice,
            swaps,
        } = symbol;
        let texts = [lib, unit, footprint].into_iter().flatten();
        let texts = texts.chain([reference, value]).chain(&spice.value);
        let pins = spice.pins.iter().map(|pin| OBJECT + pin.len());
        let swapped = swaps.rows().concat().into_iter();
        let swapped = swapped.map(|pin| 2 * (OBJECT + pin.len())).sum::<usize>();
        let model = match &spice.role {
            Role::Model(name) => name.len(),
            _ => 0,
        };
        let texts = texts.map(String::len).chain(pins).sum::<usize>();
        build(built) + named(fields) + texts + model + swapped
    });
    let units = page.units.values().map(|unit| unit.unit.len());
    let labels = page.labels.values().map(|label| label.name.len());
    let texts = symbols.chain(units).chain(labels);
    let blocks = page.blocks.values().map(|block| {
        let pins = block.pins.iter().map(|pin| OBJECT + pin.name.len());
        let references = block.references.iter();
        let references = references.map(|(path, name)| OBJECT + path.len() * 16 + name.len());
        let texts = block.name.len() + block.file.len();
        build(&block.build) + texts + pins.chain(references).sum::<usize>()
    });
    page.ids().count() * OBJECT + texts.chain(blocks).sum::<usize>()
}

impl Schematic {
    /// What is on the sheet of a place, with the references that its symbols
    /// have there. If a block that leads there is left out, they are too.
    pub fn page_at(&self, place: &Place) -> Schematic {
        let mut page = self.page(place.sheet);
        let is_left_out = self.is_way_left_out(&place.path);
        for (id, symbol) in &mut page.symbols {
            symbol.build.is_left_out |= is_left_out;
            if let Some((_, reference)) = own_reference(self, &place.path, *id) {
                symbol.reference.clone_from(reference);
            }
        }
        page
    }

    /// What the further units on the sheet of a place are drawn as, by their
    /// IDs on it. One whose symbol is gone is of a part that nothing is said
    /// about.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Place, Schematic};
    ///
    /// assert!(Schematic::default().units_at(&Place::default()).is_empty());
    /// ```
    pub fn units_at(&self, place: &Place) -> BTreeMap<Id, ShownUnit> {
        let units = self.units.iter();
        let units: Vec<_> = (units.filter(|(_, unit)| unit.sheet == place.sheet)).collect();
        // Only blocks can lead to a sheet on another way than none.
        let has_ways = !units.is_empty() && !self.blocks.is_empty();
        let places = match has_ways {
            true => places(self),
            false => Vec::new(),
        };
        let shown = units.into_iter().map(|(id, unit)| {
            let Some(symbol) = self.symbols.get(&unit.symbol) else {
                let part = PlacedSymbol::default().as_unit(unit);
                let symbol = unit.symbol;
                return (*id, ShownUnit { symbol, part });
            };
            let known = places.iter().map(|(place, _)| place);
            let path = nearest(place, known.filter(|place| place.sheet == symbol.sheet));
            let mut part = symbol.as_unit(unit);
            part.build.is_left_out |= self.is_way_left_out(path);
            if let Some((_, reference)) = own_reference(self, path, unit.symbol) {
                part.reference.clone_from(reference);
            }
            let symbol = id_in(path, unit.symbol);
            (*id, ShownUnit { symbol, part })
        });
        shown.collect()
    }

    /// Whether one of these blocks is left out.
    fn is_way_left_out(&self, path: &[Id]) -> bool {
        let mut blocks = path.iter().filter_map(|id| self.blocks.get(id));
        blocks.any(|block| block.build.is_left_out)
    }
}

/// The reference that blocks remember for a symbol, and the place of the block
/// that does in the path. The outermost one counts.
fn own_reference<'a>(
    schematic: &'a Schematic,
    path: &[Id],
    symbol: Id,
) -> Option<(usize, &'a String)> {
    path.iter().enumerate().find_map(|(at, block)| {
        let references = &schematic.blocks.get(block)?.references;
        if references.is_empty() {
            return None;
        }
        let inside: Vec<Id> = path[at + 1..].iter().copied().chain([symbol]).collect();
        Some((at, references.get(&inside)?))
    })
}

/// Changes references of the whole design where they are kept: in the symbol
/// for the first time its sheet is used, and in the outermost block for others.
#[derive(Debug)]
pub struct Renaming<'a> {
    schematic: &'a Schematic,
    /// Where each symbol is, by its ID in the whole design.
    places: HashMap<Id, (Vec<Id>, Id)>,
    /// The symbols that are called what the symbol itself says.
    owners: HashSet<Id>,
    changed: BTreeMap<Id, Object>,
}

impl<'a> Renaming<'a> {
    /// Starts with nothing changed.
    pub fn new(schematic: &'a Schematic) -> Self {
        Self::since(schematic, schematic)
    }

    /// The symbols keep what they are called at the places that `before` has
    /// already.
    fn since(schematic: &'a Schematic, before: &Schematic) -> Self {
        let whole = whole(schematic);
        let old: HashSet<Id> = places(before).iter().map(|(place, _)| place.id()).collect();
        let mut places = HashMap::new();
        let mut owners = HashSet::new();
        let mut owned = HashSet::new();
        let of_sheet: HashMap<Id, usize> = (whole.schematic.sheets.iter().enumerate())
            .map(|(number, sheet)| (sheet.id, number))
            .collect();
        let mut symbols: Vec<(bool, usize, Id)> = (whole.schematic.symbols.iter())
            .filter_map(|(id, symbol)| {
                let is_new = !old.contains(&symbol.sheet);
                Some((is_new, *of_sheet.get(&symbol.sheet)?, *id))
            })
            .collect();
        symbols.sort_unstable();
        for (_, place, id) in symbols {
            let origin = whole.origin(id);
            let path = &whole.places[place].path;
            let is_own = own_reference(schematic, path, origin).is_none();
            if is_own && owned.insert(origin) {
                owners.insert(id);
            }
            places.insert(id, (path.clone(), origin));
        }
        Renaming {
            schematic,
            places,
            owners,
            changed: BTreeMap::new(),
        }
    }

    /// Whether a symbol, by its ID in the whole design, is only called as the
    /// one that it is a copy of.
    pub(crate) fn is_copy(&self, id: Id) -> bool {
        self.places.get(&id).is_some_and(|(path, origin)| {
            !self.owners.contains(&id) && own_reference(self.schematic, path, *origin).is_none()
        })
    }

    /// Gives a symbol, by its ID in the whole design, another reference.
    pub fn set(&mut self, id: Id, reference: &str) {
        let Some((path, origin)) = self.places.get(&id) else {
            return;
        };
        let kept = own_reference(self.schematic, path, *origin).map(|(at, _)| at);
        let at = match kept {
            None if self.owners.contains(&id) => {
                self.change(id, |symbol| symbol.reference = reference.to_string());
                return;
            }
            at => at.unwrap_or_default(),
        };
        let Some(block) = path.get(at) else {
            return;
        };
        let changed = self.changed.entry(*block);
        let old = self.schematic.blocks.get(block);
        let (Some(old), key) = (old, path[at + 1..].iter().copied().chain([*origin])) else {
            return;
        };
        if let Object::Block(block) = changed.or_insert_with(|| Object::Block(old.clone())) {
            (block.references).insert(key.collect(), reference.to_string());
        }
    }

    /// Changes something else of a symbol, by its ID in the whole design or on
    /// the schematic itself. That is the same wherever its sheet is used.
    pub fn change(&mut self, id: Id, change: impl FnOnce(&mut PlacedSymbol)) {
        let origin = self.places.get(&id).map_or(id, |(_, origin)| *origin);
        let Some(old) = self.schematic.symbols.get(&origin) else {
            return;
        };
        let symbol = self.changed.entry(origin);
        if let Object::Symbol(symbol) = symbol.or_insert_with(|| Object::Symbol(old.clone())) {
            change(symbol);
        }
    }

    /// The commands that make the changes.
    pub fn commands(self) -> Vec<Command> {
        let changed = self.changed.into_iter();
        changed
            .map(|(id, object)| Command::Replace(id, object))
            .collect()
    }
}

/// Gives the symbols of sheets that are used several times references of their
/// own, for each time but the first. Those that have one keep it, and so do
/// those at places that the design had `before`. Returns the commands that do
/// so.
///
/// # Examples
///
/// ```
/// use nova_core::{Project, number_copies};
///
/// let project = Project::default();
/// assert!(number_copies(&project, &project.schematic).is_empty());
/// ```
pub fn number_copies(project: &Project, before: &Schematic) -> Vec<Command> {
    let schematic = &project.schematic;
    if schematic.blocks.is_empty() {
        return Vec::new();
    }
    let mut renaming = Renaming::since(schematic, before);
    let whole = whole(schematic);
    let symbols = &whole.schematic.symbols;
    let mut free = FreeReferences::new(symbols.values().map(|symbol| symbol.reference.as_str()));
    let sheets = whole.schematic.sheets.iter().enumerate();
    let places: HashMap<Id, usize> = sheets.map(|(place, sheet)| (sheet.id, place)).collect();
    let mut waiting: Vec<_> = (symbols.iter())
        .filter(|(id, _)| renaming.is_copy(**id))
        .collect();
    waiting.sort_by_key(|(id, symbol)| (places.get(&symbol.sheet), symbol.at.y, symbol.at.x, **id));
    for (id, symbol) in waiting {
        if let Some((prefix, _)) = split_reference(&symbol.reference) {
            renaming.set(*id, &free.take(prefix));
        }
    }
    renaming.commands()
}
