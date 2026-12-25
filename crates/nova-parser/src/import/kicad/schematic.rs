//! Reading `.kicad_sch` schematics, with all their sheets.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use nova_core::{
    Block, BlockPin, Build, FIRST_SHEET, Id, Ink, InkShape, NoConnect, PinKind, Point, PointIndex,
    Project, Shape, Size, Variant, Variation, Wire, id_in,
};

use super::board::id_of;
use super::buses::Buses;
use super::footprints::{angle, pen, read_footprint, short_name};
use super::names::{net_name, plain_name, scoped};
use super::symbols::{Drawing, UnitDrawing, add_properties, drawing, info_of};
use super::texts::{text, text_box};
use super::{children, find, is_filled, is_yes, list, number, pair, points, sheet_curve, word};
use crate::import::build::blocks::finish_blocks;
use crate::import::build::board::Footprints;
use crate::import::build::page::{NewLabel, Page, Place, Reach, Unit};
use crate::import::build::schematic::{Drawn, NetName, Part, finish_schematic, supply_kind};
use crate::import::build::{
    Ids, Notes, PICTURE, Room, VARIANT_FOOTPRINT, clean, millidegrees, point, unused,
};
use crate::import::{ImportError, read as read_file};
use crate::parser::sexpr::{self, Node, ParseError};
use crate::utils::path::{is_absolute_link, is_valid_file_name};

/// The name of the symbol library that is made.
const LIBRARY: &str = "kicad";

/// How many sheets are read. Sheets that use each other several times can
/// stand for more than anyone could look at.
const MOST_SHEETS: usize = 1000;

/// What something draws on a sheet that is there only for the reader.
fn drawn(node: &Node, name: &str, items: &[Node]) -> Result<Vec<Ink>, ParseError> {
    let mut inks = Vec::new();
    match name {
        "text" => {
            // None is upside down.
            let text = text(node, items, angle(items)? % 180_000)?;
            inks.extend(text.map(|text| Ink {
                shape: InkShape::Text(text),
                width: 0,
            }));
        }
        "text_box" => inks = text_box(node, items, true)?,
        "table" => {
            let cells = find(items, "cells").unwrap_or_default();
            for (node, items) in children(cells, "table_cell") {
                inks.extend(text_box(node, items, true)?);
            }
        }
        _ => {
            if let Some(curve) = sheet_curve(node, name, items)? {
                let width = pen(items)?.max(0);
                curve.add_ink(width, is_filled("", items), &mut inks);
                for ink in &mut inks {
                    ink.width = width;
                }
            }
        }
    }
    Ok(inks)
}

/// Reads the schematic whose first sheet is `file` into the project. Returns
/// the symbols by their path, such as `/<sheet>/<symbol>`, with their IDs in the
/// whole design.
pub(super) fn read(
    file: &Path,
    project: &mut Project,
    footprints: &mut Footprints,
    notes: &mut Notes,
) -> Result<HashMap<String, Id>, ImportError> {
    let folder = file.parent().filter(|folder| *folder != Path::new(""));
    let folder = folder.unwrap_or(Path::new("."));
    let fail = |why: &'static str| ImportError::new(file, why);
    let before = notes.clone();
    let mut reader = Reader::new(folder, Way::Blocks, &mut *footprints, &mut *notes);
    reader.blocks(file)?;
    if reader.way == Way::Blocks {
        reader.finish_notes();
        let mut ids = reader.ids;
        let (parts, pages) = (reader.parts, reader.pages);
        let (room, notes) = (&mut reader.room, reader.notes);
        finish_blocks(project, LIBRARY, parts, pages, &mut ids, room, notes).map_err(fail)?;
        project.schematic.variants = named(reader.variants);
        return Ok(reader.symbols);
    }

    *notes = before;
    notes.say(
        "each use of a sheet has become a sheet of its own, as the uses have different units of \
         a part",
    );
    let mut reader = Reader::new(folder, Way::Apart, footprints, notes);
    reader.sheet(file, "", "")?;
    reader.finish_notes();
    let mut ids = reader.ids;
    let drawn = Drawn {
        parts: reader.parts,
        pages: reader.pages,
        same_nets: reader.same_nets,
    };
    let (room, notes) = (&mut reader.room, reader.notes);
    finish_schematic(project, LIBRARY, drawn, &mut ids, room, notes).map_err(fail)?;
    project.schematic.variants = named(reader.variants);
    Ok(reader.symbols)
}

fn named(names: Vec<String>) -> Vec<Variant> {
    let variants = names.into_iter().map(|name| Variant {
        name,
        about: String::new(),
    });
    variants.collect()
}

/// The folders of footprint libraries that belong to the project, by name.
fn footprint_folders(folder: &Path) -> HashMap<String, PathBuf> {
    let mut found = HashMap::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|name| name == "pretty")
            && let Some(name) = path.file_stem()
        {
            found.insert(name.to_string_lossy().into_owned(), path);
        }
    }
    // The table can give them other names.
    let table = std::fs::read_to_string(folder.join("fp-lib-table")).unwrap_or_default();
    if let Ok(root) = sexpr::parse(&table)
        && let Some((_, items)) = list(&root)
    {
        for (_, rest) in children(items, "lib") {
            let text = |name| find(rest, name).and_then(|rest| word(rest.first()?));
            if let (Some(name), Some(uri)) = (text("name"), text("uri"))
                && let Some(path) = uri.strip_prefix("${KIPRJMOD}/")
                && !is_absolute_link(path)
            {
                found.insert(name.to_string(), folder.join(path));
            }
        }
    }
    found
}

/// How sheets that are in others are taken over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Each file is a sheet, which a block shows for each use.
    Blocks,
    /// Each use is a sheet of its own.
    Apart,
}

/// One use of a sheet.
#[derive(Debug, Clone, Default)]
struct Use {
    /// The KiCad IDs of the sheets that lead to it, each after a `/`.
    path: String,
    /// The blocks that lead to it.
    blocks: Vec<Id>,
}

/// A file with a sheet.
struct SheetFile {
    file: PathBuf,
    text: String,
    /// The sheets in it: the ID in KiCad, the index of the file, and the block.
    inner: Vec<(String, usize, Id, Block)>,
    uses: Vec<Use>,
}

/// A part with several units.
struct KnownPart {
    part: usize,
    units: HashSet<u32>,
    /// The page where it is, and which use of that.
    place: (usize, usize),
    /// Whether that page is used several times.
    is_shared: bool,
}

/// What a file says about one use of a symbol.
#[derive(Debug, Default, PartialEq)]
struct Placed {
    reference: Option<String>,
    unit: Option<u32>,
    value: Option<String>,
    footprint: Option<String>,
    /// What is different in variants, by their names.
    variants: BTreeMap<String, Variation>,
}

struct Reader<'r> {
    /// The folder of the design, without `..` and links.
    folder: PathBuf,
    /// The folders with footprints of the project, by library.
    libraries: HashMap<String, PathBuf>,
    footprints: &'r mut Footprints,
    notes: &'r mut Notes,
    ids: Ids,
    /// The ID of the first sheet, with which newer files begin every path.
    root: Option<String>,
    placed: HashMap<String, Placed>,
    parts: Vec<Part>,
    /// The ID of each part in the whole design, for each use of its sheet.
    placed_ids: Vec<Vec<Id>>,
    /// The parts with several units, by reference and symbol.
    units: HashMap<(String, String), KnownPart>,
    pages: Vec<Page>,
    same_nets: Vec<[NetName; 2]>,
    symbols: HashMap<String, Id>,
    /// The files of the sheet that is read and of those it is in.
    open: Vec<PathBuf>,
    /// The files of all sheets so far.
    read: HashSet<PathBuf>,
    room: Room,
    /// The names of the variants, as they were found.
    variants: Vec<String>,
    /// Whether the sheet that is read is in one that is not fitted.
    is_left_out: bool,
    /// How many marks say that a net is supplied.
    flags: usize,
    /// How often something ends on a wire without being joined to it.
    touching: usize,
    /// [`Way::Apart`] if the uses of a sheet turn out to be too different.
    way: Way,
}

impl<'r> Reader<'r> {
    fn new(folder: &Path, way: Way, footprints: &'r mut Footprints, notes: &'r mut Notes) -> Self {
        Reader {
            folder: std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf()),
            libraries: footprint_folders(folder),
            footprints,
            notes,
            ids: Ids::default(),
            root: None,
            placed: HashMap::new(),
            parts: Vec::new(),
            placed_ids: Vec::new(),
            units: HashMap::new(),
            pages: Vec::new(),
            variants: Vec::new(),
            is_left_out: false,
            same_nets: Vec::new(),
            symbols: HashMap::new(),
            open: Vec::new(),
            read: HashSet::new(),
            room: Room::default(),
            flags: 0,
            touching: 0,
            way,
        }
    }

    fn finish_notes(&mut self) {
        if self.touching > 0 {
            self.notes.say(format!(
                "joined what only touches a wire in {} places, where KiCad has no junction",
                self.touching
            ));
        }
    }

    /// Reads each sheet once, with blocks for the sheets in it. If that cannot
    /// be, it stops and changes the way.
    fn blocks(&mut self, file: &Path) -> Result<(), ImportError> {
        let mut files = self.files(file)?;
        let order = self.find_uses(&mut files)?;
        let mut numbers = vec![0; files.len()];
        for (number, index) in order.iter().enumerate() {
            numbers[*index] = number;
        }
        for index in order {
            let SheetFile {
                file,
                text,
                inner,
                uses,
            } = &mut files[index];
            let name = file.file_stem().unwrap_or_default().to_string_lossy();
            let page = Page {
                name: match index {
                    0 => String::new(),
                    _ => clean(&name),
                },
                blocks: (inner.drain(..))
                    .map(|(_, shown, id, block)| (id, numbers[shown], block))
                    .collect(),
                ..Page::default()
            };
            let text = std::mem::take(text);
            (self.page(&text, uses, "", page)).map_err(|error| ImportError::new(&*file, error))?;
            if self.way == Way::Apart {
                break;
            }
        }
        Ok(())
    }

    /// Reads the files of all sheets, each once, and which are in each.
    fn files(&mut self, first: &Path) -> Result<Vec<SheetFile>, ImportError> {
        let mut known: HashMap<PathBuf, usize> = HashMap::new();
        let mut waiting = vec![first.to_path_buf()];
        let same = |file: &Path| std::fs::canonicalize(file).unwrap_or_else(|_| file.into());
        known.insert(same(first), 0);
        let mut files: Vec<SheetFile> = Vec::new();
        while files.len() < waiting.len() {
            let file = waiting[files.len()].clone();
            let fail = |error: ParseError| ImportError::new(&file, error);
            self.look_where(&same(&file), &file);
            let text = read_file(&file)?;
            let mut inner = Vec::new();
            let folder = file.parent().unwrap_or(Path::new(""));
            for (sheet, block) in self.blocks_in(&text).map_err(fail)? {
                let other = folder.join(sheet.file);
                let count = waiting.len();
                let index = *known.entry(same(&other)).or_insert(count);
                if index == count {
                    waiting.push(other);
                }
                let id = self.ids.take(Some(&sheet.id));
                inner.push((sheet.id, index, id, block));
            }
            if waiting.len() > MOST_SHEETS {
                let message = format!("more than {MOST_SHEETS} sheets");
                return Err(ImportError::new(&file, message));
            }
            files.push(SheetFile {
                file,
                text,
                inner,
                uses: Vec::new(),
            });
        }
        Ok(files)
    }

    /// The sheets that are in a sheet, and what they are drawn as.
    fn blocks_in(&mut self, text: &str) -> Result<Vec<(Inner, Block)>, ParseError> {
        let root = sexpr::parse(text)?;
        let items = self.items_of(&root)?;
        let buses = Buses::new(items, true);
        let mut names = HashSet::new();
        let mut found = Vec::new();
        for (node, items) in children(items, "sheet") {
            let sheet = inner_sheet(node, items, "", &mut names)?;
            (self.room.take_texts([sheet.scope.as_str(), &sheet.id]))
                .map_err(|why| node.error(why))?;
            let mut pins = Vec::new();
            for (node, items) in children(items, "pin") {
                let name = net_name(node, items)?;
                let name = buses.plain(&name, &mut self.room);
                let at = point(pair(node, items, "at")?);
                let name = name.map_err(|why| node.error(why))?;
                pins.extend(name.map(|name| BlockPin { name, at }));
            }
            let projects = find(items, "instances").unwrap_or_default();
            let paths = children(projects, "project");
            let own = paths.flat_map(|(_, rest)| children(rest, "path")).next();
            let own = own.map(|(_, rest)| rest).unwrap_or_default();
            let variants = self.variations(own).map_err(|why| node.error(why))?;
            // A block without a size could not be seen.
            let least = |length: i64| length.max(100_000);
            let size = point(pair(node, items, "size")?);
            let block = Block {
                sheet: FIRST_SHEET,
                file: String::new(),
                name: sheet.scope.clone(),
                at: point(pair(node, items, "at")?),
                size: Size {
                    width: least(size.x),
                    height: least(size.y),
                },
                pins,
                references: Default::default(),
                build: Build {
                    is_left_out: sheet.is_left_out,
                    variants,
                },
            };
            found.push((sheet, block));
        }
        Ok(found)
    }

    /// Finds the uses of each sheet. Returns the sheets in the order in which
    /// they come.
    fn find_uses(&mut self, files: &mut [SheetFile]) -> Result<Vec<usize>, ImportError> {
        let mut order = Vec::new();
        let mut waiting = vec![(0, Use::default())];
        let mut open: Vec<usize> = Vec::new();
        let mut count = 0;
        while let Some((index, place)) = waiting.pop() {
            open.truncate(place.blocks.len());
            let fail = |message: &str| ImportError::new(&files[index].file, message);
            if open.contains(&index) {
                return Err(fail("this sheet is inside itself"));
            }
            if count == MOST_SHEETS {
                return Err(fail(&format!("more than {MOST_SHEETS} sheets")));
            }
            count += 1;
            open.push(index);
            for (id_text, shown, id, _) in files[index].inner.iter().rev() {
                let length = place.path.len() + id_text.len() + 16 * (place.blocks.len() + 1);
                self.room.take(1, length).map_err(fail)?;
                let inner = Use {
                    path: format!("{}/{id_text}", place.path),
                    blocks: place.blocks.iter().copied().chain([*id]).collect(),
                };
                waiting.push((*shown, inner));
            }
            if files[index].uses.is_empty() {
                order.push(index);
            }
            files[index].uses.push(place);
        }
        Ok(order)
    }

    /// What is in the list of a sheet file. The first one tells about all.
    fn items_of<'a, 'b>(&mut self, root: &'b Node<'a>) -> Result<&'b [Node<'a>], ParseError> {
        let Some(("kicad_sch", items)) = list(root) else {
            return Err(root.error("this is not a KiCad schematic"));
        };
        if self.root.is_none() {
            self.root = Some(id_of(items).unwrap_or_default().to_string());
            self.read_placed(items);
        }
        Ok(items)
    }

    /// Reads one use of a sheet and the sheets in it. `path` is made of the
    /// IDs of the sheets it is in, and `scope` of their names.
    fn sheet(&mut self, file: &Path, path: &str, scope: &str) -> Result<(), ImportError> {
        let fail = |message: String| ImportError::new(file, message);
        let same = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
        if self.open.contains(&same) {
            return Err(fail("this sheet is inside itself".into()));
        }
        if self.pages.len() == MOST_SHEETS {
            return Err(fail(format!("more than {MOST_SHEETS} sheets")));
        }
        self.look_where(&same, file);
        let text = read_file(file)?;
        if !self.read.insert(same.clone()) {
            // It is there once more, with everything on it.
            (self.room.take(1, text.len())).map_err(|why| ImportError::new(file, why))?;
        }
        self.open.push(same);
        let own = Use {
            path: path.to_string(),
            blocks: Vec::new(),
        };
        let page = Page {
            name: scope.to_string(),
            ..Page::default()
        };
        let inner = self
            .page(&text, &[own], scope, page)
            .map_err(|error| ImportError::new(file, error))?;
        drop(text);
        let folder = file.parent().unwrap_or(Path::new(""));
        for sheet in inner {
            let path = format!("{path}/{}", sheet.id);
            let before = self.is_left_out;
            self.is_left_out |= sheet.is_left_out;
            self.sheet(&folder.join(sheet.file), &path, &sheet.scope)?;
            self.is_left_out = before;
        }
        self.open.pop();
        Ok(())
    }

    /// Reads what is on a sheet, which is used this often. In front of its names
    /// is `scope`. Returns the sheets in it, unless they are blocks of `page`.
    fn page(
        &mut self,
        text: &str,
        uses: &[Use],
        scope: &str,
        mut page: Page,
    ) -> Result<Vec<Inner>, ParseError> {
        let root = sexpr::parse(text)?;
        let items = self.items_of(&root)?;
        let is_blocks = self.way == Way::Blocks;
        let library = find(items, "lib_symbols").unwrap_or_default();
        let library: HashMap<&str, &[Node]> = children(library, "symbol")
            .filter_map(|(_, rest)| Some((word(rest.first()?)?, rest)))
            .collect();

        let mut junctions = Vec::new();
        let mut buses = Buses::new(items, is_blocks);
        let mut entries: Vec<(Option<&str>, Wire)> = Vec::new();
        let mut inner = Vec::new();
        let mut names = HashSet::new();
        for node in items {
            let Some((name, items)) = list(node) else {
                continue;
            };
            match name {
                "symbol" => self.symbol(node, items, &library, uses, scope, &mut page)?,
                "wire" | "bus" => {
                    let ends: Vec<Point> = (points(node, items)?.into_iter()).map(point).collect();
                    for ends in ends.windows(2).filter(|ends| ends[0] != ends[1]) {
                        let wire = Wire {
                            sheet: FIRST_SHEET,
                            from: ends[0],
                            to: ends[1],
                        };
                        if name == "bus" && is_blocks {
                            page.buses.push((self.ids.take(id_of(items)), wire));
                        } else if name == "bus" {
                            buses.add(wire);
                        } else {
                            page.wires.push((self.ids.take(id_of(items)), wire));
                        }
                    }
                }
                "bus_entry" if is_blocks => {
                    let (at, size) = (pair(node, items, "at")?, pair(node, items, "size")?);
                    let entry = Wire {
                        sheet: FIRST_SHEET,
                        from: point(at),
                        to: point((at.0 + size.0, at.1 + size.1)),
                    };
                    if entry.from != entry.to {
                        entries.push((id_of(items), entry));
                    }
                }
                "junction" => junctions.push(point(pair(node, items, "at")?)),
                "no_connect" => {
                    let at = point(pair(node, items, "at")?);
                    let id = self.ids.take(id_of(items));
                    page.no_connects.push((
                        id,
                        NoConnect {
                            sheet: FIRST_SHEET,
                            at,
                        },
                    ));
                }
                "label" | "global_label" | "hierarchical_label" => {
                    let text = net_name(node, items)?;
                    let reach = match name {
                        "global_label" => Reach::Global,
                        "label" => Reach::Local,
                        _ if is_blocks => Reach::Port,
                        _ => Reach::Link,
                    };
                    let at = point(pair(node, items, "at")?);
                    (buses.label_or_bus(&text, scope, reach, at, &mut page, &mut self.room))
                        .map_err(|why| node.error(why))?;
                }
                "sheet" if is_blocks => {}
                "sheet" => {
                    let path = uses.first().map_or("", |own| &own.path);
                    (self.room.take(1, path.len() + scope.len())).map_err(|why| node.error(why))?;
                    let sheet = inner_sheet(node, items, scope, &mut names)?;
                    for (node, items) in children(items, "pin") {
                        let text = net_name(node, items)?;
                        let at = point(pair(node, items, "at")?);
                        let scope = &sheet.scope;
                        (buses.label_or_bus(
                            &text,
                            scope,
                            Reach::Link,
                            at,
                            &mut page,
                            &mut self.room,
                        ))
                        .map_err(|why| node.error(why))?;
                    }
                    inner.push(sheet);
                }
                "image" => self.notes.left_out(PICTURE),
                _ => {
                    let inks = drawn(node, name, items)?;
                    (self.room.take_inks(&inks, size_of::<Id>())).map_err(|why| node.error(why))?;
                    page.draw(inks, id_of(items), &mut self.ids);
                }
            }
        }
        // Entries lead from a bus to a wire, or to another bus.
        let ends = |end: fn(&Wire) -> Point| {
            let ends = entries.iter().enumerate();
            let ends = PointIndex::new(ends.map(|(index, (_, entry))| (end(entry), index)));
            let on_bus = page.buses.iter().flat_map(|(_, bus)| ends.on(bus));
            on_bus.map(|(_, index)| index).collect::<HashSet<_>>()
        };
        let (from, to) = (ends(|entry| entry.from), ends(|entry| entry.to));
        for (index, (id, entry)) in entries.into_iter().enumerate() {
            let id = self.ids.take(id);
            match from.contains(&index) && to.contains(&index) {
                true => page.buses.push((id, entry)),
                false => page.wires.push((id, entry)),
            }
        }
        self.look_for_touching(&page, &junctions);
        page.join_at(&junctions, &mut self.ids);
        (buses.finish(&mut self.same_nets, &mut self.room)).map_err(|why| root.error(why))?;
        self.pages.push(page);
        Ok(inner)
    }

    /// Reads what KiCad 6 keeps for all sheets in the first one.
    fn read_placed(&mut self, items: &[Node]) {
        let list = find(items, "symbol_instances").unwrap_or_default();
        for (_, rest) in children(list, "path") {
            let text = |name| {
                find(rest, name)
                    .and_then(|rest| word(rest.first()?))
                    .map(str::to_string)
            };
            if let Some(path) = rest.first().and_then(word) {
                let placed = Placed {
                    reference: text("reference"),
                    unit: text("unit").and_then(|unit| unit.parse().ok()),
                    value: text("value"),
                    footprint: text("footprint"),
                    variants: BTreeMap::new(),
                };
                self.placed.insert(path.to_string(), placed);
            }
        }
    }

    /// Reads what is different in variants of the design.
    fn variations(&mut self, items: &[Node]) -> Result<BTreeMap<String, Variation>, &'static str> {
        let mut found = BTreeMap::new();
        for (_, rest) in children(items, "variant") {
            let text = |items: &[Node], name| {
                let text = find(items, name).and_then(|rest| word(rest.first()?));
                text.map(clean)
            };
            let Some(name) = text(rest, "name").filter(|name| !name.is_empty()) else {
                continue;
            };
            let mut variation = Variation {
                is_fitted: find(rest, "dnp").map(|_| !is_yes(rest, "dnp")),
                ..Variation::default()
            };
            for (_, field) in children(rest, "field") {
                match text(field, "name").as_deref() {
                    Some("Value") => variation.value = text(field, "value"),
                    Some("Footprint") => self.notes.left_out(VARIANT_FOOTPRINT),
                    _ => {}
                }
            }
            let value = variation.value.as_deref().unwrap_or_default();
            self.room.take_texts([name.as_str(), value])?;
            if !self.variants.contains(&name) {
                self.variants.push(name.clone());
            }
            if !variation.is_empty() {
                found.insert(name, variation);
            }
        }
        Ok(found)
    }

    /// What the file says about each of these uses of a symbol. A sheet that is
    /// used several times has its symbols once, with a reference for each use.
    fn instances(
        &mut self,
        items: &[Node],
        uses: &[Use],
        id: &str,
    ) -> Result<Vec<Placed>, &'static str> {
        let projects = find(items, "instances").unwrap_or_default();
        let mut own: HashMap<&str, &[Node]> = HashMap::new();
        for (_, rest) in children(projects, "project").flat_map(|(_, rest)| children(rest, "path"))
        {
            if let Some(path) = rest.first().and_then(word) {
                own.entry(path).or_insert(rest);
            }
        }
        let root = self.root.clone().unwrap_or_default();
        let mut found = Vec::with_capacity(uses.len());
        for Use { path, .. } in uses {
            // The path of the symbol is made of those of its sheets.
            self.room.take(1, root.len() + path.len())?;
            let own = own.get(format!("/{root}{path}").as_str()).copied();
            let old = self.placed.get(&format!("{path}/{id}"));
            let text = |name| {
                own.and_then(|rest| word(find(rest, name)?.first()?))
                    .map(str::to_string)
            };
            let placed = Placed {
                reference: text("reference").or_else(|| old?.reference.clone()),
                unit: text("unit")
                    .and_then(|unit| unit.parse().ok())
                    .or_else(|| old?.unit),
                value: old.and_then(|old| old.value.clone()),
                footprint: old.and_then(|old| old.footprint.clone()),
                variants: self.variations(own.unwrap_or_default())?,
            };
            let texts = [&placed.reference, &placed.value, &placed.footprint];
            let texts = texts.into_iter().flatten().map(String::as_str);
            self.room.take_texts(texts)?;
            found.push(placed);
        }
        Ok(found)
    }

    fn symbol(
        &mut self,
        node: &Node,
        items: &[Node],
        library: &HashMap<&str, &[Node]>,
        uses: &[Use],
        scope: &str,
        page: &mut Page,
    ) -> Result<(), ParseError> {
        let text = |name| find(items, name).and_then(|rest| word(rest.first()?));
        let lib_id = text("lib_id").ok_or_else(|| node.error("a symbol needs `lib_id`"))?;
        // A symbol that was changed only here has a name of its own.
        let key = text("lib_name").unwrap_or(lib_id);
        let known = library.get(key).copied();
        let place = place(node, items)?;

        let mut properties = Vec::new();
        add_properties(&mut properties, known.unwrap_or_default());
        // The start of a reference is that of the library, not `R12`.
        let prefix = properties.iter().find(|(name, _)| *name == "Reference");
        let prefix = prefix.map(|(_, prefix)| *prefix);
        add_properties(&mut properties, items);
        let texts = properties.iter().flat_map(|(name, value)| [*name, *value]);
        (self.room.take_texts(texts)).map_err(|why| node.error(why))?;
        let property = |wanted: &str| {
            let found = properties.iter().find(|(name, _)| *name == wanted);
            found.map(|(_, value)| clean(value))
        };

        let id_text = id_of(items).unwrap_or_default();
        let instances = self.instances(items, uses, id_text);
        let instances = instances.map_err(|why| node.error(why))?;
        let references: Vec<String> = (instances.iter())
            .map(|instance| {
                let own = instance.reference.as_deref().map(clean);
                own.or_else(|| property("Reference")).unwrap_or_default()
            })
            .collect();
        let is_same = |other: &Placed| {
            let first = &instances[0];
            (other.unit, &other.value, &other.footprint, &other.variants)
                == (first.unit, &first.value, &first.footprint, &first.variants)
        };
        if !instances.iter().all(is_same) {
            // One symbol cannot stand for all of them.
            self.way = Way::Apart;
            return Ok(());
        }
        let Some(instance) = instances.into_iter().next() else {
            return Ok(());
        };
        let reference = references[0].clone();
        let number_of = |name| text(name).and_then(|text| text.parse::<u32>().ok());
        let unit = instance.unit.or_else(|| number_of("unit")).unwrap_or(1);
        let style = number_of("body_style").or_else(|| number_of("convert"));
        let build = Build {
            is_left_out: self.is_left_out || is_yes(items, "dnp"),
            variants: instance.variants,
        };
        let value = instance.value.or_else(|| property("Value"));
        let value = clean(&value.unwrap_or_default());

        let short = |name: &str| match name.split_once(':') {
            Some((_, short)) => short.to_string(),
            None => name.to_string(),
        };
        let drawing = match known {
            Some(rest) => drawing(&short(key), rest, style.unwrap_or(1), &mut self.room)?,
            None => Drawing {
                common: UnitDrawing::default(),
                units: Vec::new(),
            },
        };
        let has_units = drawing.units.len() > 1;
        let own = drawing
            .units
            .into_iter()
            .find(|(number, _)| *number == unit);
        let own = own.map(|(_, own)| own).unwrap_or_default();
        let mut shapes = drawing.common.shapes;
        shapes.extend(own.shapes);

        let power = known.and_then(|rest| find(rest, "power"));
        if power.is_some() || reference.starts_with('#') {
            // It is no part. Its supply pins name the net they are on.
            let is_local = power.is_some_and(|rest| rest.first().and_then(word) == Some("local"));
            let supply = plain_name(&value);
            let kind = supply_kind(&supply);
            for shape in &shapes {
                let (Some(_), Shape::Pin(pin)) = (power, shape) else {
                    continue;
                };
                (self.room.take(1, scope.len() + supply.len())).map_err(|why| node.error(why))?;
                let (name, reach) = match pin.kind {
                    PinKind::PowerIn if supply.is_empty() => continue,
                    PinKind::PowerIn if is_local => (scoped(scope, &supply), Reach::Local),
                    PinKind::PowerIn => (supply.clone(), Reach::Global),
                    // A flag that only says that the net is supplied. It
                    // becomes a power label with the name of the net.
                    PinKind::PowerOut => {
                        self.flags += 1;
                        (format!("PWR_FLAG_{}", self.flags), Reach::Link)
                    }
                    _ => continue,
                };
                page.labels.push(NewLabel {
                    name,
                    kind,
                    at: place.point(pin.at),
                    reach,
                });
            }
            return Ok(());
        }
        let supplies = drawing.common.supplies.into_iter().chain(own.supplies);
        page.labels.extend(supplies.map(|(at, name)| NewLabel {
            kind: supply_kind(&name),
            name,
            at: place.point(at),
            reach: Reach::Global,
        }));

        // The units of one part have one reference.
        let is_numbered = |name: &String| !name.is_empty() && !name.ends_with('?');
        let names: Vec<(usize, (String, String))> = match has_units && is_numbered(&reference) {
            true => (references.iter().enumerate())
                .filter(|(_, name)| is_numbered(name))
                .map(|(copy, name)| (copy, (name.clone(), key.to_string())))
                .collect(),
            false => Vec::new(),
        };
        let texts = names.iter().flat_map(|(_, (a, b))| [a.as_str(), b]);
        (self.room.take_texts(texts)).map_err(|why| node.error(why))?;
        let others: Vec<_> = (names.iter())
            .map(|(copy, name)| (*copy, self.units.get(name)))
            .collect();
        let page_number = self.pages.len();
        let is_shared = uses.len() > 1
            || (others.iter()).any(|(_, other)| other.is_some_and(|other| other.is_shared));
        if is_shared {
            // The other units must be on this sheet too, for each use.
            let first = others.first().and_then(|(_, other)| *other);
            let fits = others.iter().all(|(copy, other)| match (first, other) {
                (Some(first), Some(other)) => {
                    other.part == first.part && other.place == (page_number, *copy)
                }
                (first, other) => first.is_none() && other.is_none(),
            });
            if !fits {
                self.way = Way::Apart;
                return Ok(());
            }
        }
        let place_name = names.first().map(|(_, name)| name.clone());
        if let Some(known) = place_name.and_then(|name| self.units.get_mut(&name))
            && known.units.insert(unit)
        {
            let part = known.part;
            for (copy, own) in uses.iter().enumerate() {
                let id = self.placed_ids[part].get(copy).copied();
                let id = id.unwrap_or(self.parts[part].id);
                self.symbols.insert(format!("{}/{id_text}", own.path), id);
            }
            page.units.push(Unit {
                part,
                shapes,
                place,
            });
            return Ok(());
        }

        let id = self.ids.take(Some(id_text));
        let placed_ids: Vec<Id> = uses.iter().map(|own| id_in(&own.blocks, id)).collect();
        for (own, id) in uses.iter().zip(&placed_ids) {
            self.symbols.insert(format!("{}/{id_text}", own.path), *id);
        }
        self.placed_ids.push(placed_ids);
        let copies = uses.iter().zip(&references).skip(1);
        let copies = copies.filter(|(_, name)| **name != reference);
        let copies = copies.map(|(own, name)| (own.blocks.clone(), name.clone()));
        let copies = copies.collect();
        let footprint = instance.footprint.or_else(|| property("Footprint"));
        let footprint = footprint.filter(|name| !name.is_empty() && name != "~");
        let info = known.is_some().then(|| {
            let mut info = info_of(&properties);
            info.fields.retain(|field| field.name != "kicad-footprint");
            info.name = clean(&short(key));
            let prefix = prefix.map(|prefix| prefix.trim_end_matches('?'));
            info.prefix = prefix.filter(|text| !text.is_empty()).map(clean);
            info
        });
        if info.is_none() {
            self.notes
                .say(format!("the schematic does not have the symbol {key}"));
        }
        let footprint = footprint.map(|name| self.footprint(&name)).transpose();
        let footprint = footprint.map_err(|why| node.error(why))?;
        self.parts.push(Part {
            id,
            group: match lib_id.split_once(':') {
                Some((library, _)) => clean(library),
                None => String::new(),
            },
            info,
            reference,
            value,
            footprint,
            copies,
            build,
        });
        let part = self.parts.len() - 1;
        for (copy, name) in names {
            let known = KnownPart {
                part,
                units: HashSet::from([unit]),
                place: (page_number, copy),
                is_shared,
            };
            self.units.insert(name, known);
        }
        page.units.push(Unit {
            part,
            shapes,
            place,
        });
        Ok(())
    }

    /// The Nova name of a footprint. If the board does not have it, it is
    /// taken from the libraries of the project.
    fn footprint(&mut self, full_name: &str) -> Result<String, &'static str> {
        if let Some(name) = self.footprints.name_of(full_name) {
            return Ok(name.to_string());
        }
        let file = full_name.split_once(':').and_then(|(library, name)| {
            // A name from the file must not lead anywhere else.
            let is_plain = is_valid_file_name(name);
            let folder = self.libraries.get(library).filter(|_| is_plain)?;
            Some(folder.join(format!("{name}.kicad_mod")))
        });
        let text = file.and_then(|file| {
            self.look_where(&std::fs::canonicalize(&file).ok()?, &file);
            std::fs::read_to_string(&file).ok()
        });
        let name = short_name(full_name);
        let Some(text) = text else {
            return Ok(name);
        };
        // A file is read again for each name that its library has.
        let room = &mut self.footprints.room;
        room.take(1, text.len())?;
        Ok(match read_footprint(&text, name.clone(), room) {
            Ok(footprint) => self.footprints.add(full_name, footprint),
            Err(_) => name,
        })
    }

    /// Tells the user about a file that is not in the folder of the design.
    /// Designs share files, but it should not happen unseen. `same` is the
    /// file without `..` and links.
    fn look_where(&mut self, same: &Path, file: &Path) {
        if !same.starts_with(&self.folder) {
            let file = file.display();
            self.notes.say(format!(
                "read {file}, which is outside the folder of the design"
            ));
        }
    }

    /// In KiCad a wire or pin that ends on the middle of a wire is joined to
    /// it only by a junction. In Nova it always is.
    fn look_for_touching(&mut self, page: &Page, junctions: &[Point]) {
        let pins = page.units.iter().flat_map(|unit| {
            (unit.shapes.iter()).filter_map(|shape| match shape {
                Shape::Pin(pin) => Some(unit.place.point(pin.at)),
                _ => None,
            })
        });
        let wire_ends = (page.wires.iter()).flat_map(|(_, wire)| [wire.from, wire.to]);
        let mut ends: HashSet<Point> = wire_ends.chain(pins).collect();
        for junction in junctions {
            ends.remove(junction);
        }
        let ends = PointIndex::new(ends.into_iter().map(|end| (end, ())));
        for (_, wire) in &page.wires {
            let inside = (ends.on(wire)).filter(|(end, _)| *end != wire.from && *end != wire.to);
            self.touching += inside.count();
        }
    }
}

/// A sheet in a sheet.
struct Inner {
    id: String,
    file: String,
    scope: String,
    /// Whether nothing in it is fitted.
    is_left_out: bool,
}

fn inner_sheet(
    node: &Node,
    items: &[Node],
    scope: &str,
    names: &mut HashSet<String>,
) -> Result<Inner, ParseError> {
    let mut properties = Vec::new();
    add_properties(&mut properties, items);
    let property = |wanted: [&str; 2]| {
        (properties.iter())
            .find(|(name, _)| wanted.contains(name))
            .map(|(_, value)| *value)
    };
    // KiCad 6 has a space in these names.
    let file = property(["Sheetfile", "Sheet file"]);
    let file = file.ok_or_else(|| node.error("a sheet needs the name of its file"))?;
    if !file.ends_with(".kicad_sch") {
        return Err(node.error(format!("{file:?} is not the name of a KiCad schematic")));
    }
    if is_absolute_link(file) {
        let message =
            "the path of a sheet must not be absolute, but relative to the sheet it is in";
        return Err(node.error(format!("{message}: {file:?}")));
    }
    let name = property(["Sheetname", "Sheet name"]).unwrap_or_default();
    let name = unused(names, &clean(name).replace('/', "_"));
    Ok(Inner {
        id: id_of(items).unwrap_or_default().to_string(),
        file: file.to_string(),
        scope: scoped(scope, &name),
        is_left_out: is_yes(items, "dnp"),
    })
}

/// How a symbol is placed. KiCad turns it first and then mirrors it on the
/// sheet; Nova mirrors it left to right first and then turns it.
fn place(node: &Node, items: &[Node]) -> Result<Place, ParseError> {
    let at = point(pair(node, items, "at")?);
    let angle = match find(items, "at") {
        Some([_, _, angle, ..]) => millidegrees(number(angle)?),
        _ => 0,
    };
    if angle % 90_000 != 0 {
        return Err(node.error("a symbol must be turned by quarter turns"));
    }
    let mirror = find(items, "mirror").and_then(|rest| word(rest.first()?));
    let (turn, flip) = match mirror {
        Some("x") => (540_000 - angle, true),
        Some("y") => (360_000 - angle, true),
        // Both together are half a turn.
        Some("xy") => (180_000 + angle, false),
        _ => (angle, false),
    };
    Ok(Place {
        at,
        turn: turn % 360_000,
        flip,
    })
}
