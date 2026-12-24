//! Reading `.kicad_sch` schematics, with all their sheets.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use nova_core::{
    FIRST_SHEET, Id, Ink, InkShape, NoConnect, PinKind, Point, PointIndex, Project, Shape, Wire,
};

use super::board::id_of;
use super::buses::Buses;
use super::footprints::{angle, pen, read_footprint, short_name};
use super::names::{net_name, plain_name, scoped};
use super::symbols::{Drawing, UnitDrawing, add_properties, drawing, info_of};
use super::texts::{text, text_box};
use super::{children, find, is_filled, is_yes, list, number, pair, points, sheet_curve, word};
use crate::import::build::board::Footprints;
use crate::import::build::page::{NewLabel, Page, Place, Reach, Unit};
use crate::import::build::schematic::{Drawn, NetName, Part, finish_schematic, supply_kind};
use crate::import::build::{
    Ids, NOT_FITTED, Notes, PICTURE, Room, clean, millidegrees, point, unused,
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
/// the symbols by their path, such as `/<sheet>/<symbol>`.
pub(super) fn read(
    file: &Path,
    project: &mut Project,
    footprints: &mut Footprints,
    notes: &mut Notes,
) -> Result<HashMap<String, Id>, ImportError> {
    let folder = file.parent().filter(|folder| *folder != Path::new(""));
    let folder = folder.unwrap_or(Path::new("."));
    let mut reader = Reader {
        folder: std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf()),
        libraries: footprint_folders(folder),
        footprints,
        notes,
        ids: Ids::default(),
        root: None,
        placed: HashMap::new(),
        parts: Vec::new(),
        units: HashMap::new(),
        pages: Vec::new(),
        same_nets: Vec::new(),
        symbols: HashMap::new(),
        open: Vec::new(),
        read: HashSet::new(),
        room: Room::default(),
        flags: 0,
        touching: 0,
    };
    reader.sheet(file, "", "")?;
    if reader.touching > 0 {
        reader.notes.say(format!(
            "joined what only touches a wire in {} places, where KiCad has no junction",
            reader.touching
        ));
    }
    let mut ids = reader.ids;
    finish_schematic(
        project,
        LIBRARY,
        Drawn {
            parts: reader.parts,
            pages: reader.pages,
            same_nets: reader.same_nets,
        },
        &mut ids,
        &mut reader.room,
        reader.notes,
    )
    .map_err(|why| ImportError::new(file, why))?;
    Ok(reader.symbols)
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

/// What KiCad 6 says about a symbol at the end of the first sheet.
struct Placed {
    reference: Option<String>,
    unit: Option<u32>,
    value: Option<String>,
    footprint: Option<String>,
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
    /// The part and the units it has, by reference and symbol.
    units: HashMap<(String, String), (usize, HashSet<u32>)>,
    pages: Vec<Page>,
    same_nets: Vec<[NetName; 2]>,
    symbols: HashMap<String, Id>,
    /// The files of the sheet that is read and of those it is in.
    open: Vec<PathBuf>,
    /// The files of all sheets so far.
    read: HashSet<PathBuf>,
    room: Room,
    /// How many marks say that a net is supplied.
    flags: usize,
    /// How often something ends on a wire without being joined to it.
    touching: usize,
}

impl Reader<'_> {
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
        let inner = self
            .page(&text, path, scope)
            .map_err(|error| ImportError::new(file, error))?;
        drop(text);
        let folder = file.parent().unwrap_or(Path::new(""));
        for sheet in inner {
            let path = format!("{path}/{}", sheet.id);
            self.sheet(&folder.join(sheet.file), &path, &sheet.scope)?;
        }
        self.open.pop();
        Ok(())
    }

    /// Reads what is on a sheet. Returns the sheets in it.
    fn page(&mut self, text: &str, path: &str, scope: &str) -> Result<Vec<Inner>, ParseError> {
        let root = sexpr::parse(text)?;
        let Some(("kicad_sch", items)) = list(&root) else {
            return Err(root.error("this is not a KiCad schematic"));
        };
        if self.root.is_none() {
            self.root = Some(id_of(items).unwrap_or_default().to_string());
            self.read_placed(items);
        }
        let library = find(items, "lib_symbols").unwrap_or_default();
        let library: HashMap<&str, &[Node]> = children(library, "symbol")
            .filter_map(|(_, rest)| Some((word(rest.first()?)?, rest)))
            .collect();

        let mut page = Page {
            name: scope.to_string(),
            ..Page::default()
        };
        let mut junctions = Vec::new();
        let mut buses = Buses::new(items);
        let mut inner = Vec::new();
        let mut names = HashSet::new();
        for node in items {
            let Some((name, items)) = list(node) else {
                continue;
            };
            match name {
                "symbol" => self.symbol(node, items, &library, path, scope, &mut page)?,
                "wire" | "bus" => {
                    let ends: Vec<Point> = (points(node, items)?.into_iter()).map(point).collect();
                    for ends in ends.windows(2).filter(|ends| ends[0] != ends[1]) {
                        let wire = Wire {
                            sheet: FIRST_SHEET,
                            from: ends[0],
                            to: ends[1],
                        };
                        if name == "bus" {
                            buses.add(wire);
                        } else {
                            page.wires.push((self.ids.take(id_of(items)), wire));
                        }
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
                        _ => Reach::Link,
                    };
                    let at = point(pair(node, items, "at")?);
                    (buses.label_or_bus(&text, scope, reach, at, &mut page, &mut self.room))
                        .map_err(|why| node.error(why))?;
                }
                "sheet" => {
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
                };
                self.placed.insert(path.to_string(), placed);
            }
        }
    }

    /// What the file says about this use of a symbol. A sheet that is used
    /// several times has its symbols once, with a reference for each use.
    fn instance(&self, items: &[Node], path: &str, id: &str) -> Placed {
        let full_path = format!("/{}{path}", self.root.as_deref().unwrap_or_default());
        let projects = find(items, "instances").unwrap_or_default();
        let own = children(projects, "project")
            .flat_map(|(_, rest)| children(rest, "path"))
            .find(|(_, rest)| rest.first().and_then(word) == Some(&full_path));
        let old = self.placed.get(&format!("{path}/{id}"));
        let text = |name| {
            own.and_then(|(_, rest)| word(find(rest, name)?.first()?))
                .map(str::to_string)
        };
        Placed {
            reference: text("reference").or_else(|| old?.reference.clone()),
            unit: text("unit")
                .and_then(|unit| unit.parse().ok())
                .or_else(|| old?.unit),
            value: old.and_then(|old| old.value.clone()),
            footprint: old.and_then(|old| old.footprint.clone()),
        }
    }

    fn symbol(
        &mut self,
        node: &Node,
        items: &[Node],
        library: &HashMap<&str, &[Node]>,
        path: &str,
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
        // The path of the symbol is made of those of its sheets.
        let path_length = self.root.as_ref().map_or(0, String::len) + path.len();
        (self.room.take(1, path_length)).map_err(|why| node.error(why))?;
        let property = |wanted: &str| {
            let found = properties.iter().find(|(name, _)| *name == wanted);
            found.map(|(_, value)| clean(value))
        };

        let id_text = id_of(items).unwrap_or_default();
        let instance = self.instance(items, path, id_text);
        let texts = [&instance.reference, &instance.value, &instance.footprint];
        let texts = texts.into_iter().flatten().map(String::as_str);
        (self.room.take_texts(texts)).map_err(|why| node.error(why))?;
        let number_of = |name| text(name).and_then(|text| text.parse::<u32>().ok());
        let unit = instance.unit.or_else(|| number_of("unit")).unwrap_or(1);
        let style = number_of("body_style").or_else(|| number_of("convert"));
        let reference = instance.reference.or_else(|| property("Reference"));
        let reference = clean(&reference.unwrap_or_default());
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
        if is_yes(items, "dnp") {
            self.notes.say(NOT_FITTED);
        }

        // The units of one part have one reference.
        let is_numbered = !reference.is_empty() && !reference.ends_with('?');
        let place_of = (reference.clone(), key.to_string());
        if has_units
            && is_numbered
            && let Some((part, units)) = self.units.get_mut(&place_of)
            && units.insert(unit)
        {
            let part = *part;
            (self.symbols).insert(format!("{path}/{id_text}"), self.parts[part].id);
            page.units.push(Unit {
                part,
                shapes,
                place,
            });
            return Ok(());
        }

        let id = self.ids.take(Some(id_text));
        self.symbols.insert(format!("{path}/{id_text}"), id);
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
        });
        let part = self.parts.len() - 1;
        if has_units && is_numbered {
            self.units.insert(place_of, (part, HashSet::from([unit])));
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
