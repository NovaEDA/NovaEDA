//! Reading `.kicad_sch` schematics, with all their sheets.

mod paper;
mod sheets;
mod symbols;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use nova_core::{
    FIRST_SHEET, Heading, Id, Ink, InkShape, NoConnect, Point, PointIndex, Project, Shape, Variant,
    Wire,
};

use self::sheets::{Inner, inner_sheet};
use self::symbols::{KnownPart, Placed};
use super::board::id_of;
use super::buses::Buses;
use super::footprints::{angle, pen};
use super::groups::Found;
use super::names::net_name;
use super::texts::{text, text_box};
use super::{children, find, is_filled, list, pair, points, sheet_curve, word};
use crate::import::ImportError;
use crate::import::build::blocks::finish_blocks;
use crate::import::build::board::Footprints;
use crate::import::build::page::{Page, Reach};
use crate::import::build::schematic::{Drawn, NetName, Part, finish_schematic};
use crate::import::build::{Ids, Notes, PICTURE, Room, point};
use crate::parser::sexpr::{self, Node, ParseError};
use crate::utils::path::is_absolute_link;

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
        let (parts, pages, groups) = (reader.parts, reader.pages, reader.groups);
        let (room, notes) = (&mut reader.room, reader.notes);
        finish_blocks(project, LIBRARY, parts, pages, &mut ids, room, notes).map_err(fail)?;
        let schematic = &mut project.schematic;
        schematic.groups = groups.finish(&mut ids, |id| schematic.sheet_of(id));
        schematic.variants = named(reader.variants);
        schematic.heading = reader.heading;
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
    finish_schematic(project, LIBRARY, drawn, &mut ids, &mut reader.room).map_err(fail)?;
    let (schematic, groups) = (&mut project.schematic, reader.groups);
    schematic.groups = groups.finish(&mut ids, |id| schematic.sheet_of(id));
    schematic.variants = named(reader.variants);
    schematic.heading = reader.heading;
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

struct Reader<'r> {
    /// The folder of the design, without `..` and links.
    folder: PathBuf,
    /// The folders with footprints of the project, by library.
    libraries: HashMap<String, PathBuf>,
    footprints: &'r mut Footprints,
    notes: &'r mut Notes,
    ids: Ids,
    groups: Found,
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
    /// What the title block of the first sheet says.
    heading: Heading,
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
            groups: Found::default(),
            root: None,
            placed: HashMap::new(),
            parts: Vec::new(),
            placed_ids: Vec::new(),
            units: HashMap::new(),
            pages: Vec::new(),
            variants: Vec::new(),
            heading: Heading::default(),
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

    /// What is in the list of a sheet file. The first one tells about all.
    fn items_of<'a, 'b>(&mut self, root: &'b Node<'a>) -> Result<&'b [Node<'a>], ParseError> {
        let Some(("kicad_sch", items)) = list(root) else {
            return Err(root.error("this is not a KiCad schematic"));
        };
        if self.root.is_none() {
            self.root = Some(id_of(items).unwrap_or_default().to_string());
            self.heading = paper::heading_of(items);
            self.read_placed(items);
        }
        Ok(items)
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
        page.frame = paper::frame_of(items);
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
            let (before, labels) = (self.ids.given().len(), page.labels.len());
            match name {
                "group" => self.groups.read(items),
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
            self.groups.note(items, &self.ids.given()[before..]);
            // A power symbol becomes a label too. The pins of a sheet have none.
            if let Some(label) = page.labels.get_mut(labels).filter(|_| name != "sheet") {
                label.id = id_of(items).and_then(|id| Id::parse_str(id).ok());
            }
        }
        self.add_entries(&mut page, entries);
        self.look_for_touching(&page, &junctions);
        page.join_at(&junctions, &mut self.ids);
        (buses.finish(&mut self.same_nets, &mut self.room)).map_err(|why| root.error(why))?;
        self.pages.push(page);
        Ok(inner)
    }

    /// Adds what leads from a bus to a wire, or to another bus.
    fn add_entries(&mut self, page: &mut Page, entries: Vec<(Option<&str>, Wire)>) {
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
