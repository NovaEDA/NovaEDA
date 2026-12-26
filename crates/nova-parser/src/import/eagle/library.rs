//! Reading the libraries that EAGLE keeps in each file.

use std::collections::{HashMap, HashSet};

use nova_core::{
    Direction, Field, Fields, Footprint, Hole, Ink, InkShape, Land, LandKind, LandShape, PinKind,
    Point, Shape, Size, SymbolInfo,
};

use super::{
    Rotation, Wrong, Xml, child, children, curve, drawn_text, is_filled, members, number, optional,
    rotation, spot, text, without_bars,
};
use crate::import::build::board::{Footprints, area_of, turned};
use crate::import::build::page::Place;
use crate::import::build::schematic::upward_point;
use crate::import::build::{Room, clean, clean_number, field_name, length, unused};
use crate::import::curves::Curve;

/// The libraries of a file.
pub(super) struct Libraries<'a> {
    /// By name and, as two can have the same, the address they are from.
    all: HashMap<(&'a str, &'a str), Library<'a>>,
}

struct Library<'a> {
    packages: HashMap<&'a str, Xml<'a>>,
    symbols: HashMap<&'a str, Xml<'a>>,
    device_sets: HashMap<&'a str, Xml<'a>>,
}

/// Everything about a part except where it is.
pub(super) struct Device<'a> {
    pub(super) info: SymbolInfo,
    pub(super) value: String,
    /// What is said about the part, but not about others of this device.
    pub(super) fields: Fields,
    /// The name of its package.
    pub(super) package: Option<&'a str>,
    pub(super) gates: Vec<Gate<'a>>,
}

pub(super) struct Gate<'a> {
    pub(super) name: &'a str,
    /// What it is called in Nova. No other gate has this name.
    pub(super) unit: String,
    /// The lines of its symbol, without the pins.
    pub(super) shapes: Vec<Shape>,
    pub(super) pins: Vec<Pin<'a>>,
}

pub(super) struct Pin<'a> {
    pub(super) name: &'a str,
    pub(super) role: Role,
    /// One for each pad it leads to, all at one point.
    pub(super) numbers: Vec<String>,
    /// What all of them have. The number is empty.
    pub(super) pin: nova_core::Pin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    /// It takes power. Where nothing is attached, its name says from where.
    Power,
    /// It is the sign of a supply, not a pin of a part.
    Supply,
    Other,
}

impl Pin<'_> {
    /// The net a pin for power is on if nothing is attached. As the pins of a
    /// symbol have different names, `GND@1` and `GND@2` both mean `GND`.
    pub(super) fn supply_name(&self) -> &str {
        without_count(self.name)
    }
}

fn without_count(name: &str) -> &str {
    match name.split_once('@') {
        Some((name, _)) if !name.is_empty() => name,
        _ => name,
    }
}

impl<'a> Libraries<'a> {
    pub(super) fn new(node: Xml<'a>) -> Self {
        let by_name = |library, list, name| {
            members(library, list, name)
                .filter_map(|node| Some((node.attribute("name")?, node)))
                .collect()
        };
        let all = members(node, "libraries", "library")
            .map(|node| {
                let library = Library {
                    packages: by_name(node, "packages", "package"),
                    symbols: by_name(node, "symbols", "symbol"),
                    device_sets: by_name(node, "devicesets", "deviceset"),
                };
                let urn = node.attribute("urn").unwrap_or_default();
                ((node.attribute("name").unwrap_or_default(), urn), library)
            })
            .collect();
        Libraries { all }
    }

    /// The library that a part or an element names.
    fn of(&self, node: Xml<'a>) -> Result<&Library<'a>, Wrong> {
        Ok(self.known(node)?.1)
    }

    /// The library that a part or an element names, with the name and the
    /// address that the file gives it.
    fn known(&self, node: Xml<'a>) -> Result<(&(&'a str, &'a str), &Library<'a>), Wrong> {
        let name = text(node, "library")?;
        let urn = node.attribute("library_urn").unwrap_or_default();
        (self.all.get_key_value(&(name, urn)))
            .or_else(|| self.all.get_key_value(&(name, "")))
            .ok_or_else(|| Wrong::new(node, format!("there is no library {name:?}")))
    }

    /// The Nova name of the package that a part or an element uses. It is
    /// read where it is used first.
    pub(super) fn footprint(
        &self,
        node: Xml<'a>,
        package: &str,
        footprints: &mut Footprints,
    ) -> Result<String, Wrong> {
        let ((name, urn), library) = self.known(node)?;
        let full_name = format!("{name}:{urn}:{package}");
        if let Some(name) = footprints.name_of(&full_name) {
            return Ok(name.to_string());
        }
        let found = library.packages.get(package);
        let found = found
            .ok_or_else(|| Wrong::new(node, format!("its library has no package {package:?}")))?;
        Ok(footprints.add(&full_name, footprint(*found)?))
    }

    /// Where a package has the name of its part, if it is printed.
    pub(super) fn name_text(&self, node: Xml<'a>, package: &str) -> Result<Option<Xml<'a>>, Wrong> {
        let (_, library) = self.known(node)?;
        let texts = library
            .packages
            .get(package)
            .map(|package| children(*package, "text"));
        let mut texts = texts.into_iter().flatten();
        Ok(texts.find(|node| {
            node.attribute("layer") == Some("25") && node.text().map(str::trim) == Some(">NAME")
        }))
    }

    pub(super) fn device(&self, part: Xml<'a>, room: &mut Room) -> Result<Device<'a>, Wrong> {
        let library = self.of(part)?;
        let (set_name, name) = (text(part, "deviceset")?, text(part, "device")?);
        let missing = |what: &str, name: &str| {
            Wrong::new(part, format!("its library has no {what} {name:?}"))
        };
        let set =
            *(library.device_sets.get(set_name)).ok_or_else(|| missing("device set", set_name))?;
        let device = members(set, "devices", "device")
            .find(|device| device.attribute("name") == Some(name))
            .ok_or_else(|| missing("device", name))?;

        // The pads of each pin.
        let mut pads: HashMap<(&str, &str), Vec<String>> = HashMap::new();
        for connect in members(device, "connects", "connect") {
            let pads_of = text(connect, "pad")?;
            (room.take_texts(pads_of.split_whitespace())).map_err(|why| Wrong::new(part, why))?;
            let numbers = pads_of.split_whitespace().map(clean_number);
            let key = (text(connect, "gate")?, text(connect, "pin")?);
            pads.entry(key).or_default().extend(numbers);
        }
        let mut taken: HashSet<String> = pads.values().flatten().cloned().collect();

        let mut gates = Vec::new();
        let mut units = HashSet::new();
        for gate in members(set, "gates", "gate") {
            let (name, symbol) = (text(gate, "name")?, text(gate, "symbol")?);
            let symbol = (library.symbols.get(symbol)).ok_or_else(|| missing("symbol", symbol))?;
            (room.take(1, size_of::<Gate>()))
                .and_then(|()| room.take_texts([name]))
                .map_err(|why| Wrong::new(part, why))?;
            let mut own = Gate {
                name,
                unit: unused(&mut units, clean(name).trim()),
                shapes: Vec::new(),
                pins: Vec::new(),
            };
            for node in symbol.children() {
                if node.has_tag_name("pin") {
                    let name = text(node, "name")?;
                    (room.take_texts([name])).map_err(|why| Wrong::new(part, why))?;
                    let (role, pin) = pin(node)?;
                    let numbers = pads.remove(&(own.name, name));
                    // Without a pad the name has to do.
                    let numbers = numbers.filter(|numbers| !numbers.is_empty());
                    let numbers =
                        numbers.unwrap_or_else(|| vec![unused(&mut taken, &clean_number(name))]);
                    own.pins.push(Pin {
                        name,
                        role,
                        numbers,
                        pin,
                    });
                } else if node.attribute("layer") == Some("94") {
                    let known = own.shapes.len();
                    add_shape(node, &mut own.shapes)?;
                    (room.take_shapes(&own.shapes[known..]))
                        .map_err(|why| Wrong::new(part, why))?;
                }
            }
            gates.push(own);
        }

        let technology = part.attribute("technology").unwrap_or_default();
        let full_name = full_name(set_name, name, technology);
        let has_own_value = set.attribute("uservalue") == Some("yes");
        let value = part.attribute("value").map(clean);
        let value = value.or_else(|| (!has_own_value).then(|| full_name.clone()));

        let mut attribute = |node: Xml| {
            let name = text(node, "name")?;
            let value = clean(node.attribute("value").unwrap_or_default());
            (room.take_texts([name, &value])).map_err(|why| Wrong::new(part, why))?;
            Ok(field_name(name).map(|name| (name, value)))
        };
        let listed = members(device, "technologies", "technology")
            .filter(|node| node.attribute("name").unwrap_or_default() == technology)
            .flat_map(|node| children(node, "attribute"));
        let listed = listed.map(&mut attribute).filter_map(Result::transpose);
        let listed: Fields = listed.collect::<Result<_, Wrong>>()?;
        let own = children(part, "attribute").map(&mut attribute);
        let mut own: Fields = own
            .filter_map(Result::transpose)
            .collect::<Result<_, Wrong>>()?;
        own.retain(|name, value| listed.get(name).map_or("", String::as_str) != value);
        let fields = listed.into_iter().filter(|(_, value)| !value.is_empty());
        let fields = fields.map(|(name, value)| Field { name, value });
        let prefix = set.attribute("prefix").map(clean);
        let about = about(set);
        (room.take_texts(prefix.as_deref().into_iter().chain(about.as_deref())))
            .map_err(|why| Wrong::new(part, why))?;
        Ok(Device {
            info: SymbolInfo {
                name: full_name,
                prefix: prefix.filter(|prefix| !prefix.is_empty()),
                about,
                fields: fields.collect(),
                ..SymbolInfo::default()
            },
            value: value.unwrap_or_default(),
            fields: own,
            package: device.attribute("package").filter(|name| !name.is_empty()),
            gates,
        })
    }
}

/// The name of a device. In that of its set `*` stands for the technology and
/// `?` for the variant; without them they follow it.
fn full_name(set: &str, variant: &str, technology: &str) -> String {
    let mut name = set.to_string();
    for (mark, text) in [('*', technology), ('?', variant)] {
        if name.contains(mark) {
            name = name.replace(mark, text);
        } else {
            name.push_str(text);
        }
    }
    clean(&name)
}

/// The first paragraph of a description, which is HTML.
pub(super) fn about(node: Xml) -> Option<String> {
    let html = child(node, "description")?.text()?;
    let mut text = String::new();
    let mut rest = html;
    while let Some((before, tag)) = rest.split_once('<') {
        text.push_str(before);
        let Some((tag, after)) = tag.split_once('>') else {
            rest = "";
            break;
        };
        let name = tag.trim_matches('/').split_whitespace().next();
        let ends = (name.unwrap_or_default().to_ascii_lowercase()).as_str() == "p"
            || name.is_some_and(|name| name.eq_ignore_ascii_case("br"));
        if ends && !text.trim().is_empty() {
            rest = "";
            break;
        }
        rest = after;
    }
    text.push_str(rest);
    for (mark, character) in [
        ("&nbsp;", " "),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&amp;", "&"),
    ] {
        text = text.replace(mark, character);
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    Some(clean(&words.join(" "))).filter(|text| !text.is_empty())
}

fn pin(node: Xml) -> Result<(Role, nova_core::Pin), Wrong> {
    let direction = node.attribute("direction").unwrap_or("io");
    let (role, kind) = match direction {
        "in" => (Role::Other, PinKind::Input),
        "out" => (Role::Other, PinKind::Output),
        "io" => (Role::Other, PinKind::Bidirectional),
        "oc" => (Role::Other, PinKind::OpenDrain),
        "hiz" => (Role::Other, PinKind::TriState),
        "nc" => (Role::Other, PinKind::Unconnected),
        "pwr" => (Role::Power, PinKind::PowerIn),
        "sup" => (Role::Supply, PinKind::PowerOut),
        _ => (Role::Other, PinKind::Passive),
    };
    let length_of = match node.attribute("length").unwrap_or("long") {
        "point" => 0.0,
        "short" => 2.54,
        "middle" => 5.08,
        _ => 7.62,
    };
    let Rotation { mirror, turn } = rotation(node)?;
    if !turn.is_multiple_of(90_000) {
        return Err(Wrong::new(node, "a pin must point left, right, up or down"));
    }
    let place = Place {
        at: Point::default(),
        turn: Rotation { mirror, turn }.after_mirror(),
        flip: mirror,
    };
    let name = without_bars(without_count(text(node, "name")?));
    let pin = nova_core::Pin {
        number: String::new(),
        kind,
        name: Some(name).filter(|name| !name.is_empty()),
        at: upward_point(spot(node, "x", "y")?),
        length: length(length_of),
        toward: place.direction(Direction::Right),
    };
    Ok((role, pin))
}

fn add_shape(node: Xml, shapes: &mut Vec<Shape>) -> Result<(), Wrong> {
    if node.has_tag_name("text") {
        shapes.extend(drawn_text(node)?.map(Shape::Text));
    } else if let Some(curve) = curve(node)? {
        curve.downward().add_to_symbol(is_filled(node)?, shapes);
    }
    Ok(())
}

fn footprint(node: Xml) -> Result<Footprint, Wrong> {
    let mut footprint = Footprint {
        name: text(node, "name")?.to_string(),
        about: about(node),
        ..Footprint::default()
    };
    let mut around: Vec<Curve> = Vec::new();
    for node in node.children() {
        let layer = node.attribute("layer");
        match node.tag_name().name() {
            "smd" | "pad" => footprint.lands.push(land(node)?),
            "hole" => footprint.holes.push(hole(node)?),
            "text" if layer == Some("21") => {
                let ratio = optional(node, "ratio")?.unwrap_or(8.0) / 100.0;
                footprint.ink.extend(drawn_text(node)?.map(|text| Ink {
                    width: ((text.size as f64 * ratio) as i64).max(1),
                    shape: InkShape::Text(text),
                }));
            }
            _ if layer != Some("21") && layer != Some("39") => {}
            _ => {
                let Some(curve) = curve(node)?.map(Curve::downward) else {
                    continue;
                };
                if layer == Some("39") {
                    around.push(curve);
                } else {
                    let width = length(optional(node, "width")?.unwrap_or_default());
                    curve.add_ink(width, is_filled(node)?, &mut footprint.ink);
                }
            }
        }
    }
    footprint.keepout = area_of(&around);
    Ok(footprint)
}

/// Reads `<hole x="0" y="0" drill="3.2"/>`.
pub(super) fn hole(node: Xml) -> Result<Hole, Wrong> {
    let drill = length(number(node, "drill")?);
    if drill <= 0 {
        return Err(Wrong::new(node, "a hole must have a size"));
    }
    Ok(Hole {
        at: upward_point(spot(node, "x", "y")?),
        drill: Size {
            width: drill,
            height: drill,
        },
        turn: 0,
    })
}

fn land(node: Xml) -> Result<Land, Wrong> {
    let turn = rotation(node)?.turn;
    let mut roundness = 0.0;
    let (shape, size, drill) = if node.has_tag_name("smd") {
        let size = spot(node, "dx", "dy")?;
        roundness = optional(node, "roundness")?.unwrap_or_default();
        let shape = match roundness {
            100.0 if size.0 == size.1 => LandShape::Circle,
            100.0 => LandShape::Oval,
            _ => LandShape::Rect,
        };
        (shape, size, None)
    } else {
        let drill = number(node, "drill")?;
        // What EAGLE takes if the pad has no size of its own.
        let ring = (drill / 4.0).clamp(0.254, 0.508);
        let diameter = optional(node, "diameter")?.filter(|diameter| *diameter > 0.0);
        let diameter = diameter.unwrap_or(drill + 2.0 * ring);
        let round = (diameter, diameter);
        let (shape, size) = match node.attribute("shape") {
            Some("square") => (LandShape::Rect, round),
            Some("long") => (LandShape::Oval, (2.0 * diameter, diameter)),
            // Of a pad that is longer on one side, the round part.
            _ => (LandShape::Circle, round),
        };
        (shape, size, Some(length(drill)))
    };
    if size.0 <= 0.0 || size.1 <= 0.0 || drill.is_some_and(|drill| drill <= 0) {
        return Err(Wrong::new(node, "a pad must have a size"));
    }
    let (size, turn) = turned(size, turn);
    let size = Size {
        width: length(size.0).max(1),
        height: length(size.1).max(1),
    };
    let half = size.width.min(size.height) / 2;
    Ok(Land {
        number: clean_number(text(node, "name")?),
        kind: match drill {
            Some(_) => LandKind::Thru,
            None if node.attribute("layer") == Some("16") => LandKind::Back,
            None => LandKind::Smd,
        },
        shape,
        at: upward_point(spot(node, "x", "y")?),
        size,
        corner: match shape {
            LandShape::Rect => (half as f64 * roundness.clamp(0.0, 100.0) / 100.0) as i64,
            _ => 0,
        },
        turn,
        drill: drill.map(|drill| Size {
            width: drill,
            height: drill,
        }),
        ..Land::default()
    })
}
