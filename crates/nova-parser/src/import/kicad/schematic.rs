//! Reading `.kicad_sch` schematics, with all their sheets.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use nova_core::{Id, LabelKind, NoConnect, PinKind, Point, Project, Shape, Wire};

use super::board::{id_of, read_footprint, short_name};
use super::symbols::{Drawing, UnitDrawing, add_properties, drawing, info_of, without_overbars};
use super::{children, find, is_yes, list, number, pair, points, word};
use crate::import::build::board::Footprints;
use crate::import::build::schematic::{
    NetName, NewLabel, Page, Part, Place, Reach, Unit, finish_schematic, supply_kind,
};
use crate::import::build::{
    Ids, NOT_FITTED, Notes, Room, SHEET_DRAWING, SHEET_TEXT, clean, millidegrees, point, unused,
};
use crate::import::{ImportError, read as read_file};
use crate::parser::sexpr::{self, Node, ParseError};
use crate::utils::path::{is_absolute_link, is_valid_file_name};

/// The name of the symbol library that is made.
const LIBRARY: &str = "kicad";

/// How many sheets are read. Sheets that use each other several times can
/// stand for more than anyone could look at.
const MOST_SHEETS: usize = 1000;

/// The most names that one bus stands for.
const MOST_MEMBERS: usize = 4096;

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
        reader.parts,
        reader.pages,
        reader.same_nets,
        &mut ids,
    );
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

        let mut page = Page::default();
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
                            from: ends[0],
                            to: ends[1],
                        };
                        if name == "bus" {
                            buses.wires.push(wire);
                        } else {
                            page.wires.push((self.ids.take(id_of(items)), wire));
                        }
                    }
                }
                "junction" => junctions.push(point(pair(node, items, "at")?)),
                "no_connect" => {
                    let at = point(pair(node, items, "at")?);
                    let id = self.ids.take(id_of(items));
                    page.no_connects.push((id, NoConnect { at }));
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
                "text" | "text_box" | "table" => {
                    self.notes.left_out(SHEET_TEXT);
                }
                "polyline" | "arc" | "circle" | "rectangle" | "bezier" | "image" | "rule_area" => {
                    self.notes.left_out(SHEET_DRAWING);
                }
                _ => {}
            }
        }
        self.look_for_touching(&page, &junctions);
        page.join_at(&junctions, &mut self.ids);
        buses.finish(&mut self.same_nets);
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
        let property = |wanted: &str| {
            let found = properties.iter().find(|(name, _)| *name == wanted);
            found.map(|(_, value)| clean(value))
        };

        let id_text = id_of(items).unwrap_or_default();
        let instance = self.instance(items, path, id_text);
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
            for shape in &shapes {
                let (Some(_), Shape::Pin(pin)) = (power, shape) else {
                    continue;
                };
                let name = plain_name(&value);
                let kind = supply_kind(&name);
                let (name, reach) = match pin.kind {
                    PinKind::PowerIn if name.is_empty() => continue,
                    PinKind::PowerIn if is_local => (scoped(scope, &name), Reach::Local),
                    PinKind::PowerIn => (name, Reach::Global),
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
        let footprint = footprint.map(|name| self.footprint(&name));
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
    fn footprint(&mut self, full_name: &str) -> String {
        if let Some(name) = self.footprints.name_of(full_name) {
            return name.to_string();
        }
        let file = full_name.split_once(':').and_then(|(library, name)| {
            // A name from the file must not lead anywhere else.
            let is_plain = is_valid_file_name(name);
            let folder = self.libraries.get(library).filter(|_| is_plain)?;
            Some(folder.join(format!("{name}.kicad_mod")))
        });
        let found = file.and_then(|file| {
            self.look_where(&std::fs::canonicalize(&file).ok()?, &file);
            let text = std::fs::read_to_string(&file).ok()?;
            let name = short_name(full_name);
            read_footprint(&text, name, &mut Notes::default()).ok()
        });
        match found {
            Some(footprint) => self.footprints.add(full_name, footprint),
            None => short_name(full_name),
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
        let ends: HashSet<Point> = wire_ends.chain(pins).collect();
        for (_, wire) in &page.wires {
            for &end in &ends {
                if end != wire.from
                    && end != wire.to
                    && wire.contains(end)
                    && !junctions.contains(&end)
                {
                    self.touching += 1;
                }
            }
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

/// The name of a label, a sheet pin or a net.
fn net_name(node: &Node, items: &[Node]) -> Result<String, ParseError> {
    let name = items.first().and_then(word).map(plain_name);
    name.filter(|name| !name.is_empty())
        .ok_or_else(|| node.error("a label needs a name"))
}

/// A name without the marks KiCad writes for some characters.
fn plain_name(name: &str) -> String {
    let mut name = clean(name);
    for (mark, character) in [
        ("{slash}", "/"),
        ("{backslash}", "\\"),
        ("{dblquote}", "\""),
        ("{quote}", "'"),
        ("{lt}", "<"),
        ("{gt}", ">"),
        ("{colon}", ":"),
        ("{bar}", "|"),
        ("{comma}", ","),
        ("{space}", " "),
        ("{dollar}", "$"),
        ("{tab}", " "),
        ("{return}", " "),
        ("{brace}", "{"),
    ] {
        if name.contains(mark) {
            name = name.replace(mark, character);
        }
    }
    without_overbars(&name)
}

/// The name that something of a sheet has in the whole design.
fn scoped(scope: &str, name: &str) -> String {
    match scope {
        "" => name.to_string(),
        _ => format!("{scope}/{name}"),
    }
}

/// The name, the lowest and the highest number of a bus such as `D[7..0]`.
fn numbered(name: &str) -> Option<(&str, usize, usize)> {
    let (name, range) = name.strip_suffix(']')?.split_once('[')?;
    let (from, to) = range.split_once("..")?;
    let (from, to): (usize, usize) = (from.trim().parse().ok()?, to.trim().parse().ok()?);
    Some((name, from.min(to), from.max(to)))
}

/// The buses of a sheet. They are not in the Nova design, but they can say
/// that nets of two sheets are one.
struct Buses {
    wires: Vec<Wire>,
    /// Names of buses, with where they are attached.
    names: Vec<(Point, Vec<NetName>)>,
    /// What a name in a group stands for, if it is not one net.
    aliases: HashMap<String, Vec<String>>,
}

impl Buses {
    fn new(items: &[Node]) -> Self {
        let aliases = children(items, "bus_alias")
            .filter_map(|(_, rest)| {
                let members = find(rest, "members")?.iter().filter_map(word);
                Some((
                    word(rest.first()?)?.to_string(),
                    members.map(plain_name).collect(),
                ))
            })
            .collect();
        Buses {
            wires: Vec::new(),
            names: Vec::new(),
            aliases,
        }
    }

    /// Adds a label to the page, or, if it names several nets, a bus.
    fn label_or_bus(
        &mut self,
        text: &str,
        scope: &str,
        reach: Reach,
        at: Point,
        page: &mut Page,
        room: &mut Room,
    ) -> Result<(), &'static str> {
        let full = |name: &str| match reach {
            Reach::Global => name.to_string(),
            _ => scoped(scope, name),
        };
        match self.members(text, room)? {
            Some(members) => {
                room.take(members.len(), scope.len())?;
                let members = members.iter().map(|name| (full(name), reach)).collect();
                self.names.push((at, members));
            }
            None => page.labels.push(NewLabel {
                name: full(text),
                kind: LabelKind::Signal,
                at,
                reach,
            }),
        }
        Ok(())
    }

    /// The nets that the name of a bus stands for: `D[0..7]`, or a group such
    /// as `USB{DP DM}`. `None` if it is the name of one net.
    fn members(&self, name: &str, room: &mut Room) -> Result<Option<Vec<String>>, &'static str> {
        let mut left = MOST_MEMBERS;
        self.members_in(name, &mut Vec::new(), &mut left, room)
    }

    /// `open` are the groups that `name` is in, by the name of their alias.
    /// `left` is how many names may still be looked at.
    fn members_in<'b>(
        &'b self,
        name: &str,
        open: &mut Vec<&'b str>,
        left: &mut usize,
        room: &mut Room,
    ) -> Result<Option<Vec<String>>, &'static str> {
        /// Groups in groups. KiCad has two of them at most.
        const DEEPEST: usize = 16;
        if let Some(start) = name.find('{').filter(|_| name.ends_with('}')) {
            let mut all = Vec::new();
            if open.len() == DEEPEST {
                return Ok(Some(all));
            }
            for item in name[start + 1..name.len() - 1].split_whitespace() {
                let own = [item.to_string()];
                let (alias, inside) = match self.aliases.get_key_value(item) {
                    Some((alias, inside)) => (alias.as_str(), inside.as_slice()),
                    None => ("", own.as_slice()),
                };
                if !alias.is_empty() && open.contains(&alias) {
                    // It stands for itself, which adds nothing.
                    continue;
                }
                open.push(alias);
                for item in inside {
                    if *left == 0 {
                        break;
                    }
                    *left -= 1;
                    match self.members_in(item, open, left, room)? {
                        Some(members) => all.extend(members),
                        None => {
                            room.take_texts([item.as_str()])?;
                            all.push(item.clone());
                        }
                    }
                }
                open.pop();
            }
            if start > 0 {
                let prefix = format!("{}.", &name[..start]);
                room.take(all.len(), prefix.len())?;
                all.iter_mut().for_each(|name| name.insert_str(0, &prefix));
            }
            return Ok(Some(all));
        }
        let Some((name, low, high)) = numbered(name) else {
            return Ok(None);
        };
        if high - low >= *left {
            return Ok(Some(Vec::new()));
        }
        *left -= high - low;
        room.take(high - low + 1, size_of::<String>() + name.len())?;
        Ok(Some(
            (low..=high).map(|index| format!("{name}{index}")).collect(),
        ))
    }

    /// Adds which names are one net because their buses are joined.
    fn finish(self, same_nets: &mut Vec<[NetName; 2]>) {
        // Which wires and names are one bus.
        let mut groups: Vec<usize> = (0..self.wires.len()).collect();
        let mut merge = |a: usize, b: usize| {
            let (a, b) = (groups[a], groups[b]);
            groups
                .iter_mut()
                .filter(|group| **group == b)
                .for_each(|group| *group = a);
        };
        for (index, wire) in self.wires.iter().enumerate() {
            for (other_index, other) in self.wires[..index].iter().enumerate() {
                let touches = [wire.from, wire.to].iter().any(|end| other.contains(*end))
                    || [other.from, other.to].iter().any(|end| wire.contains(*end));
                if touches {
                    merge(other_index, index);
                }
            }
        }
        let bus_of = |at: Point| {
            let index = self.wires.iter().position(|wire| wire.contains(at));
            index.map(|index| groups[index])
        };
        for (index, (at, members)) in self.names.iter().enumerate() {
            let first = self.names[..index].iter().find(|(other, _)| {
                other == at || (bus_of(*at).is_some() && bus_of(*other) == bus_of(*at))
            });
            let Some((_, first)) = first else {
                continue;
            };
            // Members are the same by name, and else by their place in the bus.
            let own = |(name, _): &NetName| {
                name.rsplit(['/', '.'])
                    .next()
                    .unwrap_or_default()
                    .to_string()
            };
            let has_names = members
                .iter()
                .all(|member| first.iter().any(|other| own(other) == own(member)));
            for (place, member) in members.iter().enumerate() {
                let other = match has_names {
                    true => first.iter().find(|other| own(other) == own(member)),
                    false => first.get(place),
                };
                if let Some(other) = other {
                    same_nets.push([other.clone(), member.clone()]);
                }
            }
        }
    }
}
