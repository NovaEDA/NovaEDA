//! The symbols on a sheet.

use std::collections::{BTreeMap, HashMap, HashSet};

use nova_core::{Build, Fields, Id, PinKind, Shape, Variation, id_in};

use super::{Reader, Use, Way};
use crate::import::build::page::{NewLabel, Page, Place, Reach, Unit};
use crate::import::build::schematic::{Part, supply_kind};
use crate::import::build::units::draw_unit;
use crate::import::build::{VARIANT_FOOTPRINT, clean, field_name, millidegrees, point};
use crate::import::kicad::board::id_of;
use crate::import::kicad::footprints::{read_footprint, short_name};
use crate::import::kicad::names::{plain_name, scoped};
use crate::import::kicad::symbols::{Drawing, add_properties, drawing, info_of};
use crate::import::kicad::{children, find, is_yes, number, pair, word};
use crate::parser::sexpr::{Node, ParseError};
use crate::utils::path::is_valid_file_name;

/// A part with several units.
pub(super) struct KnownPart {
    part: usize,
    /// The names of those that are placed.
    units: HashSet<String>,
    /// The page where it is, and which use of that.
    place: (usize, usize),
    /// Whether that page is used several times.
    is_shared: bool,
}

/// What a file says about one use of a symbol.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Placed {
    reference: Option<String>,
    unit: Option<u32>,
    value: Option<String>,
    footprint: Option<String>,
    /// What is different in variants, by their names.
    variants: BTreeMap<String, Variation>,
}

/// A symbol as it is in the file.
struct Read<'n> {
    id: &'n str,
    /// The library and the name in it.
    lib_id: &'n str,
    /// What its drawing is called in this file.
    key: &'n str,
    /// That drawing, if the file has it.
    known: Option<&'n [Node<'n>]>,
    /// The properties of the library, and what the symbol says instead.
    properties: Vec<(&'n str, &'n str)>,
    /// Those of the library alone.
    of_library: Vec<(&'n str, &'n str)>,
    /// What references begin with, such as `R`, by the library.
    prefix: Option<&'n str>,
    place: Place,
}

impl<'n> Read<'n> {
    fn new(
        node: &'n Node<'n>,
        items: &'n [Node<'n>],
        library: &HashMap<&'n str, &'n [Node<'n>]>,
    ) -> Result<Self, ParseError> {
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
        let of_library = properties.clone();
        add_properties(&mut properties, items);
        Ok(Read {
            id: id_of(items).unwrap_or_default(),
            lib_id,
            key,
            known,
            properties,
            of_library,
            prefix,
            place,
        })
    }

    fn property(&self, wanted: &str) -> Option<String> {
        let found = self.properties.iter().find(|(name, _)| *name == wanted);
        found.map(|(_, value)| clean(value))
    }

    /// What is said only about this symbol, or not as in the library.
    fn own_fields(&self) -> Fields {
        let plain = |text: &str| match clean(text) {
            text if text == "~" => String::new(),
            text => text,
        };
        let of_library: HashMap<_, _> = self.of_library.iter().copied().collect();
        let own = self.properties.iter().filter_map(|(name, text)| {
            let text = plain(text);
            let of_library = of_library.get(name).map_or_default(|text| plain(text));
            let has_place = matches!(*name, "Reference" | "Value" | "Footprint");
            let is_own = text != of_library && !has_place && !name.starts_with("ki_");
            Some((field_name(name).filter(|_| is_own)?, text))
        });
        own.collect()
    }

    /// Its name without that of the library.
    fn short_key(&self) -> &'n str {
        self.key
            .split_once(':')
            .map_or(self.key, |(_, short)| short)
    }
}

/// A part that a symbol stands for, or one unit of it.
struct Found {
    /// The references, one for each use of the sheet.
    references: Vec<String>,
    value: String,
    footprint: Option<String>,
    build: Build,
    drawing: Drawing,
    /// What of that is placed.
    unit: String,
    /// The references that tell which units are of one part, each with the
    /// number of its use, and what the symbol is.
    names: Vec<(usize, (String, String))>,
}

impl Reader<'_> {
    /// Reads what KiCad 6 keeps for all sheets in the first one.
    pub(super) fn read_placed(&mut self, items: &[Node]) {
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
    pub(super) fn variations(
        &mut self,
        items: &[Node],
    ) -> Result<BTreeMap<String, Variation>, &'static str> {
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
                match (text(field, "name"), text(field, "value")) {
                    (Some(name), value) if name == "Value" => variation.value = value,
                    (Some(name), _) if name == "Footprint" => {
                        self.notes.left_out(VARIANT_FOOTPRINT);
                    }
                    (Some(name), Some(value)) => {
                        self.room.take_texts([name.as_str(), &value])?;
                        let name = field_name(&name);
                        variation.fields.extend(name.map(|name| (name, value)));
                    }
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

    /// Reads a symbol on a sheet with these uses.
    pub(super) fn symbol(
        &mut self,
        node: &Node,
        items: &[Node],
        library: &HashMap<&str, &[Node]>,
        uses: &[Use],
        scope: &str,
        page: &mut Page,
    ) -> Result<(), ParseError> {
        let fail = |why: &'static str| node.error(why);
        let symbol = Read::new(node, items, library)?;
        let texts = symbol.properties.iter();
        let texts = texts.flat_map(|(name, value)| [*name, *value]);
        self.room.take_texts(texts).map_err(fail)?;

        let instances = self.instances(items, uses, symbol.id).map_err(fail)?;
        let references: Vec<String> = (instances.iter())
            .map(|instance| {
                let own = instance.reference.as_deref().map(clean);
                own.or_else(|| symbol.property("Reference"))
                    .unwrap_or_default()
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
        let number_of = |name| word(find(items, name)?.first()?)?.parse::<u32>().ok();
        let unit = instance.unit.or_else(|| number_of("unit"));
        let unit = unit.unwrap_or(1).max(1);
        let style = number_of("body_style").or_else(|| number_of("convert"));
        let value = instance.value.or_else(|| symbol.property("Value"));
        let value = clean(&value.unwrap_or_default());

        let mut drawing = match symbol.known {
            Some(rest) => {
                let style = style.unwrap_or(1);
                drawing(symbol.short_key(), rest, style, &mut self.room)?
            }
            None => Drawing::default(),
        };
        let own = drawing.unit(unit);
        let mut shapes = own.shapes.clone();
        let mut supplies = own.supplies.clone();
        let unit = own.name.clone();
        let has_units = drawing.is_in_units();
        shapes.splice(0..0, drawing.common.shapes.iter().cloned());
        supplies.extend(drawing.common.supplies.iter().cloned());
        self.room.take_shapes(&shapes).map_err(fail)?;

        let is_power = symbol
            .known
            .is_some_and(|rest| find(rest, "power").is_some());
        if is_power || references[0].starts_with('#') {
            // It is no part.
            return self
                .supply(&symbol, &value, &shapes, scope, page)
                .map_err(fail);
        }
        self.room
            .take_texts(supplies.iter().map(|(_, name)| name.as_str()))
            .map_err(fail)?;

        // The units of one part have one reference.
        let is_numbered = |name: &str| !name.is_empty() && !name.ends_with('?');
        let names = match has_units && is_numbered(&references[0]) {
            true => (references.iter().enumerate())
                .filter(|(_, name)| is_numbered(name))
                .map(|(copy, name)| (copy, (name.clone(), symbol.key.to_string())))
                .collect(),
            false => Vec::new(),
        };
        let texts = names.iter().flat_map(|(_, (a, b))| [a.as_str(), b]);
        self.room.take_texts(texts).map_err(fail)?;
        let found = Found {
            references,
            value,
            footprint: instance.footprint,
            build: Build {
                is_left_out: self.is_left_out || is_yes(items, "dnp"),
                variants: instance.variants,
            },
            drawing,
            unit: unit.clone(),
            names,
        };
        let placed = self.part_of(&symbol, found, uses).map_err(fail)?;
        page.units.extend(placed.map(|(part, id)| Unit {
            part,
            id,
            name: has_units.then_some(unit),
            shapes,
            place: symbol.place,
            supplies,
        }));
        Ok(())
    }

    /// Adds the labels of a symbol that is no part. Its supply pins name the net
    /// that they are on.
    fn supply(
        &mut self,
        symbol: &Read,
        value: &str,
        shapes: &[Shape],
        scope: &str,
        page: &mut Page,
    ) -> Result<(), &'static str> {
        let Some(power) = symbol.known.and_then(|rest| find(rest, "power")) else {
            return Ok(());
        };
        let is_local = power.first().and_then(word) == Some("local");
        let supply = plain_name(value);
        let kind = supply_kind(&supply);
        for shape in shapes {
            let Shape::Pin(pin) = shape else {
                continue;
            };
            self.room.take(1, scope.len() + supply.len())?;
            let (name, reach) = match pin.kind {
                PinKind::PowerIn if supply.is_empty() => continue,
                PinKind::PowerIn if is_local => (scoped(scope, &supply), Reach::Local),
                PinKind::PowerIn => (supply.clone(), Reach::Global),
                // A flag that only says that the net is supplied. It becomes a
                // power label with the name of the net.
                PinKind::PowerOut => {
                    self.flags += 1;
                    (format!("PWR_FLAG_{}", self.flags), Reach::Link)
                }
                _ => continue,
            };
            page.labels.push(NewLabel {
                name,
                kind,
                at: symbol.place.point(pin.at),
                reach,
                id: None,
            });
        }
        Ok(())
    }

    /// The part that a symbol belongs to, which is a new one unless another
    /// unit of it was there before, and the ID that the symbol gets. Returns
    /// nothing if the uses of the sheet have different units of a part, and then
    /// changes the way.
    fn part_of(
        &mut self,
        symbol: &Read,
        found: Found,
        uses: &[Use],
    ) -> Result<Option<(usize, Id)>, &'static str> {
        let others: Vec<_> = (found.names.iter())
            .map(|(copy, name)| (*copy, self.units.get(name)))
            .collect();
        let page = self.pages.len();
        let is_shared = uses.len() > 1
            || (others.iter()).any(|(_, other)| other.is_some_and(|other| other.is_shared));
        if is_shared {
            // The other units must be on this sheet too, for each use.
            let first = others.first().and_then(|(_, other)| *other);
            let fits = others.iter().all(|(copy, other)| match (first, other) {
                (Some(first), Some(other)) => {
                    other.part == first.part && other.place == (page, *copy)
                }
                (first, other) => first.is_none() && other.is_none(),
            });
            if !fits {
                self.way = Way::Apart;
                return Ok(None);
            }
        }
        if let Some((_, name)) = found.names.first()
            && let Some(known) = self.units.get_mut(name)
            && known.units.insert(found.unit.clone())
        {
            let part = known.part;
            if let Some(info) = &mut self.parts[part].info {
                let Drawing { common, units } = found.drawing;
                let mut units = units.into_iter().map(|(_, unit)| unit);
                let own = units.find(|unit| unit.name == found.unit);
                let own = own.map_or_default(|unit| unit.shapes);
                draw_unit(info, &found.unit, common.shapes, own, &mut self.room)?;
            }
            for (copy, own) in uses.iter().enumerate() {
                let id = self.placed_ids[part].get(copy).copied();
                let id = id.unwrap_or(self.parts[part].id);
                (self.symbols).insert(format!("{}/{}", own.path, symbol.id), id);
            }
            return Ok(Some((part, self.ids.take(Some(symbol.id)))));
        }
        let part = self.parts.len();
        for (copy, name) in &found.names {
            let known = KnownPart {
                part,
                units: HashSet::from([found.unit.clone()]),
                place: (page, *copy),
                is_shared,
            };
            self.units.insert(name.clone(), known);
        }
        let id = self.add_part(symbol, found, uses)?;
        Ok(Some((part, id)))
    }

    /// Adds a new part, and returns its ID.
    fn add_part(&mut self, symbol: &Read, found: Found, uses: &[Use]) -> Result<Id, &'static str> {
        let id = self.ids.take(Some(symbol.id));
        let placed_ids: Vec<Id> = uses.iter().map(|own| id_in(&own.blocks, id)).collect();
        for (own, id) in uses.iter().zip(&placed_ids) {
            (self.symbols).insert(format!("{}/{}", own.path, symbol.id), *id);
        }
        self.placed_ids.push(placed_ids);
        let mut references = found.references.into_iter();
        let reference = references.next().unwrap_or_default();
        let copies = (uses.iter().skip(1).zip(references))
            .filter(|(_, name)| *name != reference)
            .map(|(own, name)| (own.blocks.clone(), name));
        let copies = copies.collect();
        let info = symbol.known.map(|_| {
            let mut info = info_of(&symbol.of_library);
            info.fields.retain(|field| field.name != "kicad-footprint");
            info.name = clean(symbol.short_key());
            let prefix = symbol.prefix.map(|prefix| prefix.trim_end_matches('?'));
            info.prefix = prefix.filter(|text| !text.is_empty()).map(clean);
            if found.drawing.is_in_units() {
                found.drawing.put_into(&mut info);
            }
            info
        });
        if info.is_none() {
            let message = format!("the schematic does not have the symbol {}", symbol.key);
            self.notes.say(message);
        }
        let footprint = (found.footprint).or_else(|| symbol.property("Footprint"));
        let footprint = footprint.filter(|name| !name.is_empty() && name != "~");
        let footprint = footprint.map(|name| self.footprint(&name)).transpose()?;
        self.parts.push(Part {
            id,
            group: match symbol.lib_id.split_once(':') {
                Some((library, _)) => clean(library),
                None => String::new(),
            },
            info,
            reference,
            value: found.value,
            footprint,
            fields: symbol.own_fields(),
            copies,
            build: found.build,
        });
        Ok(id)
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
