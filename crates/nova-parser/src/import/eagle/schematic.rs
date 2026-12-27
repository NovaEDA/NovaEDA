//! Reading `.sch` schematics.
//!
//! EAGLE writes for each net which pins are on it. Nova finds that from the
//! drawing, so labels are added where the drawing alone does not show it.

use std::collections::{HashMap, HashSet};

use nova_core::{
    Build, FIRST_SHEET, Groups, Id, Ink, InkShape, LabelKind, Point, Project, Shape, SymbolUnit,
    Variant, Variation, Wire, nets,
};

use super::library::{Device, Gate, Libraries, Role, about};
use super::{
    Wrong, Xml, children, curve, drawn_text, is_filled, members, optional, place, spot, text,
    without_bars,
};
use crate::import::build::board::Footprints;
use crate::import::build::page::{NewLabel, Page, Place, Reach, Unit};
use crate::import::build::schematic::{Drawn, Part, finish_schematic, supply_kind, upward_point};
use crate::import::build::{FRAME, Ids, Notes, Room, clean, length, unused};

/// The name of the symbol library that is made.
const LIBRARY: &str = "eagle";

/// A pin by the names of its part, its gate and itself.
type PinName<'a> = (&'a str, &'a str, &'a str);

/// A part that is on some sheet.
struct Used<'a> {
    node: Xml<'a>,
    device: Device<'a>,
    /// Its index among the parts of the design. `None` if it is the sign of a
    /// supply.
    index: Option<usize>,
    /// The page of its first gate.
    page: usize,
    /// The gates that are placed, and on which page.
    placed: HashMap<&'a str, usize>,
}

/// A piece of a net on one sheet that hangs together.
struct Piece {
    page: usize,
    /// The ends of its wires, or its pins if it has none.
    spots: Vec<Point>,
    /// Where signs of a supply are attached.
    supplies: Vec<Point>,
    /// Where the file has labels, on one of the spots.
    labels: Vec<Point>,
}

pub(super) fn read(
    node: Xml,
    project: &mut Project,
    footprints: &mut Footprints,
    notes: &mut Notes,
) -> Result<(), Wrong> {
    let mut reader = Reader {
        libraries: Libraries::new(node),
        nodes: members(node, "parts", "part")
            .filter_map(|part| Some((part.attribute("name")?, part)))
            .collect(),
        footprints,
        notes,
        ids: Ids::default(),
        used: HashMap::new(),
        order: Vec::new(),
        parts: Vec::new(),
        pins: HashMap::new(),
        on_net: HashMap::new(),
        pieces: Vec::new(),
        piece_index: HashMap::new(),
        names: Names::default(),
        titles: HashSet::new(),
        pages: Vec::new(),
        room: Room::default(),
    };
    for sheet in members(node, "sheets", "sheet") {
        reader.sheet(sheet)?;
    }
    (reader.name_nets()).map_err(|why| Wrong::new(node, why))?;
    reader.connect_supplies()?;
    (reader.finish(project)).map_err(|why| Wrong::new(node, why))?;
    let mut names = HashSet::new();
    let variants = members(node, "variantdefs", "variantdef")
        .filter_map(|variant| Some(clean(variant.attribute("name")?)))
        .filter(|name| !name.is_empty() && names.insert(name.clone()))
        .map(|name| Variant {
            name,
            about: String::new(),
        });
    project.schematic.variants = variants.collect();
    Ok(())
}

struct Reader<'a, 'r> {
    libraries: Libraries<'a>,
    /// The parts that the file lists.
    nodes: HashMap<&'a str, Xml<'a>>,
    footprints: &'r mut Footprints,
    notes: &'r mut Notes,
    ids: Ids,
    used: HashMap<&'a str, Used<'a>>,
    /// The names of the used parts, as they were found.
    order: Vec<&'a str>,
    parts: Vec<Part>,
    /// Where the pins are, and on which page.
    pins: HashMap<PinName<'a>, (usize, Point)>,
    on_net: HashMap<PinName<'a>, &'a str>,
    /// The nets and their pieces, as they were found.
    pieces: Vec<(&'a str, Vec<Piece>)>,
    /// Where each net is among them.
    piece_index: HashMap<&'a str, usize>,
    names: Names,
    /// The names of the sheets.
    titles: HashSet<String>,
    pages: Vec<Page>,
    room: Room,
}

impl<'a> Reader<'a, '_> {
    fn sheet(&mut self, sheet: Xml<'a>) -> Result<(), Wrong> {
        let mut page = Page {
            name: self.name_of(sheet),
            ..Page::default()
        };
        for node in children(sheet, "plain").flat_map(|plain| plain.children()) {
            let mut inks = Vec::new();
            if node.tag_name().name() == "text" {
                inks.extend(drawn_text(node)?.map(|text| Ink {
                    shape: InkShape::Text(text),
                    width: 0,
                }));
            } else if let Some(line) = curve(node)? {
                let width = length(optional(node, "width")?.unwrap_or_default()).max(0);
                line.downward().add_ink(width, is_filled(node)?, &mut inks);
                for ink in &mut inks {
                    ink.width = width;
                }
            } else if node.is_element() {
                self.notes.left_out(FRAME);
            }
            page.draw(inks, None, &mut self.ids);
        }
        for _ in members(sheet, "moduleinsts", "moduleinst") {
            let why = "Nova does not read the modules of EAGLE yet";
            self.notes.left_out(("module", why));
        }
        self.pages.push(page);
        for node in members(sheet, "instances", "instance") {
            self.instance(node)?;
        }
        let mut junctions = Vec::new();
        for net in members(sheet, "nets", "net") {
            let name = text(net, "name")?;
            for segment in children(net, "segment") {
                for node in children(segment, "junction") {
                    junctions.push(upward_point(spot(node, "x", "y")?));
                }
                self.segment(name, segment)?;
            }
        }
        if let Some(page) = self.pages.last_mut() {
            page.join_at(&junctions, &mut self.ids);
        }
        Ok(())
    }

    /// What to call a sheet: what somebody wrote about it, or its number.
    fn name_of(&mut self, sheet: Xml) -> String {
        match (about(sheet), self.pages.len()) {
            (Some(about), _) if !about.is_empty() => unused(&mut self.titles, &about),
            (_, 0) => String::new(),
            (_, before) => unused(&mut self.titles, &format!("Sheet {}", before + 1)),
        }
    }

    /// Reads one gate of a part where it is placed.
    fn instance(&mut self, node: Xml<'a>) -> Result<(), Wrong> {
        let (name, gate_name) = (text(node, "part")?, text(node, "gate")?);
        let place = place(node)?;
        let page = self.pages.len() - 1;
        if !self.used.contains_key(name) {
            let part = self.nodes.get(name);
            let part =
                *part.ok_or_else(|| Wrong::new(node, format!("there is no part {name:?}")))?;
            let used = self.part(name, part)?;
            self.used.insert(name, used);
            self.order.push(name);
        }
        let used = self.used.get_mut(name).expect("it was just added");
        let is_first = used.placed.is_empty();
        let gate = (used.device.gates.iter()).find(|gate| gate.name == gate_name);
        let gate =
            gate.ok_or_else(|| Wrong::new(node, format!("{name:?} has no gate {gate_name:?}")))?;
        if used.placed.insert(gate.name, page).is_some() {
            return Err(Wrong::new(node, "this gate is there twice"));
        }
        for pin in &gate.pins {
            let key = (name, gate.name, pin.name);
            self.pins.insert(key, (page, place.point(pin.pin.at)));
        }
        if let Some(part) = used.index {
            let id = match is_first {
                true => self.parts[part].id,
                false => self.ids.take(None),
            };
            let unit = unit(&used.device, gate, (part, id), place, &mut self.room);
            let unit = unit.map_err(|why| Wrong::new(node, why))?;
            self.pages[page].units.push(unit);
        }
        Ok(())
    }

    fn part(&mut self, name: &'a str, node: Xml<'a>) -> Result<Used<'a>, Wrong> {
        let mut device = self.libraries.device(node, &mut self.room)?;
        let mut pins = device.gates.iter().flat_map(|gate| &gate.pins).peekable();
        // Frames and logos are parts too.
        let is_drawing = device.package.is_none() && pins.peek().is_none();
        let is_supply = device.package.is_none() && pins.all(|pin| pin.role == Role::Supply);
        if is_drawing {
            let why = "a Nova schematic has only parts and nets";
            self.notes.left_out(("frame", why));
        }
        let index = if is_drawing || is_supply {
            None
        } else {
            let footprint = match device.package {
                Some(package) => {
                    let footprints = &mut *self.footprints;
                    Some(self.libraries.footprint(node, package, footprints)?)
                }
                None => None,
            };
            let variants = children(node, "variant").filter_map(|variant| {
                let variation = Variation {
                    is_fitted: (variant.attribute("populate") == Some("no")).then_some(false),
                    value: variant.attribute("value").map(clean),
                    ..Variation::default()
                };
                let name = clean(variant.attribute("name")?);
                (!name.is_empty() && !variation.is_empty()).then_some((name, variation))
            });
            let variants = variants.collect();
            let mut info = std::mem::take(&mut device.info);
            if device.gates.len() > 1 {
                let units = device.gates.iter().map(|gate| {
                    let shapes = shapes(gate, &mut self.room)?;
                    let name = gate.unit.clone();
                    Ok(SymbolUnit { name, shapes })
                });
                let units = units.collect::<Result<_, &str>>();
                info.units = units.map_err(|why| Wrong::new(node, why))?;
            }
            self.parts.push(Part {
                id: self.ids.take(None),
                group: clean(text(node, "library")?),
                info: Some(info),
                reference: clean(name),
                value: std::mem::take(&mut device.value),
                footprint,
                fields: std::mem::take(&mut device.fields),
                copies: Vec::new(),
                build: Build {
                    is_left_out: false,
                    variants,
                },
            });
            Some(self.parts.len() - 1)
        };
        Ok(Used {
            node,
            device,
            index,
            page: self.pages.len() - 1,
            placed: HashMap::new(),
        })
    }

    /// Reads one segment of a net: wires, and the pins they lead to.
    fn segment(&mut self, net: &'a str, segment: Xml<'a>) -> Result<(), Wrong> {
        let page = self.pages.len() - 1;
        let mut wires = Vec::new();
        for node in children(segment, "wire") {
            let from = upward_point(spot(node, "x1", "y1")?);
            let to = upward_point(spot(node, "x2", "y2")?);
            if from != to {
                wires.push(Wire {
                    sheet: FIRST_SHEET,
                    from,
                    to,
                });
            }
        }
        let mut pins = Vec::new();
        for node in children(segment, "pinref") {
            let key = (text(node, "part")?, text(node, "gate")?, text(node, "pin")?);
            // The names live as long as those of the parts.
            let found = self
                .pins
                .get_key_value(&key)
                .filter(|(_, (on, _))| *on == page);
            let Some((&key, &(_, at))) = found else {
                let (part, gate, pin) = key;
                let message = format!("there is no pin {pin:?} of {part:?} {gate:?} on this sheet");
                return Err(Wrong::new(node, message));
            };
            self.on_net.insert(key, net);
            let used = &self.used[key.0];
            pins.push((at, used.index.is_none()));
        }
        let mut pieces = pieces(page, &wires, &pins);

        for node in children(segment, "label") {
            // Its text is beside the net, so it goes to the nearest end.
            let at = upward_point(spot(node, "x", "y")?);
            let nearest = (pieces.iter_mut())
                .filter_map(|piece| {
                    let spots = piece.spots.iter().copied();
                    let spot = spots.min_by_key(|spot| distance(*spot, at))?;
                    Some((distance(spot, at), spot, piece))
                })
                .min_by_key(|(distance, ..)| *distance);
            if let Some((_, spot, piece)) = nearest {
                piece.labels.push(spot);
            }
        }

        let ids = &mut self.ids;
        self.pages[page]
            .wires
            .extend(wires.into_iter().map(|wire| (ids.take(None), wire)));
        let index = *(self.piece_index.entry(net)).or_insert_with(|| {
            self.pieces.push((net, Vec::new()));
            self.pieces.len() - 1
        });
        self.pieces[index].1.append(&mut pieces);
        Ok(())
    }

    /// How far names reach: over all sheets, if there are several.
    fn reach(&self) -> Reach {
        match self.pages.len() {
            0 | 1 => Reach::Local,
            _ => Reach::Global,
        }
    }

    /// Puts labels where a net is in several pieces or has a name that
    /// somebody gave it.
    fn name_nets(&mut self) -> Result<(), &'static str> {
        let reach = self.reach();
        for (net, pieces) in std::mem::take(&mut self.pieces) {
            let name = self.names.of(net);
            // `N$12` is what EAGLE calls a net that was given no name.
            let number = net.strip_prefix("N$").unwrap_or_default();
            let is_counted = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
            let needs_name = !is_counted || pieces.len() > 1;
            for piece in pieces {
                let supply = supply_kind(&name);
                let mut labels: Vec<_> = piece.supplies.iter().map(|at| (*at, supply)).collect();
                if labels.is_empty() {
                    labels.extend(piece.labels.iter().map(|at| (*at, LabelKind::Signal)));
                }
                if labels.is_empty() && needs_name {
                    labels.extend(piece.spots.first().map(|at| (*at, LabelKind::Signal)));
                }
                self.room.take(labels.len(), name.len())?;
                let labels = labels
                    .into_iter()
                    .map(|(at, kind)| label(&name, kind, at, reach));
                self.pages[piece.page].labels.extend(labels);
            }
        }
        Ok(())
    }

    /// Connects pins for power by their name if nothing is attached to them,
    /// as EAGLE does. It does so even for a gate that is on no sheet, which is
    /// therefore put below the sheet the part is on.
    fn connect_supplies(&mut self) -> Result<(), Wrong> {
        let reach = self.reach();
        let mut below: HashMap<usize, Page> = HashMap::new();
        for &part in &self.order {
            let used = &self.used[part];
            for gate in &used.device.gates {
                let powers = (gate.pins.iter())
                    .filter(|pin| pin.role == Role::Power || used.index.is_none())
                    .filter(|pin| !self.on_net.contains_key(&(part, gate.name, pin.name)));
                let mut labels = Vec::new();
                for pin in powers {
                    let name = self.names.of(pin.supply_name());
                    (self.room.take(1, name.len())).map_err(|why| Wrong::new(used.node, why))?;
                    let found = self.pins.get(&(part, gate.name, pin.name));
                    let at = found.map_or(pin.pin.at, |(_, at)| *at);
                    labels.push(label(&name, supply_kind(&name), at, reach));
                }
                if let Some(page) = used.placed.get(gate.name) {
                    self.pages[*page].labels.extend(labels);
                    continue;
                }
                let Some(part) = used.index.filter(|_| !labels.is_empty()) else {
                    continue;
                };
                let place = Place {
                    at: Point::default(),
                    turn: 0,
                    flip: false,
                };
                let id = self.ids.take(None);
                let unit = unit(&used.device, gate, (part, id), place, &mut self.room);
                let unit = unit.map_err(|why| Wrong::new(used.node, why))?;
                let page = Page {
                    units: vec![unit],
                    labels,
                    ..Page::default()
                };
                below.entry(used.page).or_default().add_beside(page);
            }
        }
        for (page, gates) in below {
            self.pages[page].add_below(gates);
        }
        Ok(())
    }

    fn finish(mut self, project: &mut Project) -> Result<(), &'static str> {
        // What EAGLE says about each pin, by its ID and number in Nova.
        let mut wanted: HashMap<(Id, &str), OnNet> = HashMap::new();
        for (&part, used) in &self.used {
            let Some(index) = used.index else {
                continue;
            };
            for gate in &used.device.gates {
                for pin in &gate.pins {
                    let key = (part, gate.name, pin.name);
                    let net = match self.on_net.get(&key) {
                        Some(net) => OnNet::Named(net),
                        None if pin.role == Role::Power => OnNet::Named(pin.supply_name()),
                        None => OnNet::Alone(key),
                    };
                    let id = self.parts[index].id;
                    wanted.extend(
                        pin.numbers
                            .iter()
                            .map(|number| ((id, number.as_str()), net)),
                    );
                }
            }
        }
        finish_schematic(
            project,
            LIBRARY,
            Drawn {
                parts: self.parts,
                pages: self.pages,
                same_nets: Vec::new(),
            },
            &mut self.ids,
            &mut self.room,
        )?;
        let joined = (nets(project).iter())
            .filter(|net| {
                let pins = net.pins.iter();
                let nets = pins.filter_map(|pin| wanted.get(&(pin.symbol, pin.number.as_str())));
                nets.collect::<HashSet<_>>().len() > 1
            })
            .count();
        if joined > 0 {
            self.notes.say(format!(
                "{joined} nets join what only touches in EAGLE; in Nova what ends on a wire is \
                 joined to it"
            ));
        }
        Ok(())
    }
}

/// What a pin is connected to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum OnNet<'a> {
    Named(&'a str),
    /// Nothing but itself.
    Alone(PinName<'a>),
}

/// The Nova names of nets. They stay different where EAGLE has different ones.
#[derive(Default)]
struct Names {
    known: HashMap<String, String>,
    taken: HashSet<String>,
}

impl Names {
    fn of(&mut self, net: &str) -> String {
        if let Some(name) = self.known.get(net) {
            return name.clone();
        }
        let name = unused(&mut self.taken, &without_bars(net));
        self.known.insert(net.to_string(), name.clone());
        name
    }
}

fn label(name: &str, kind: LabelKind, at: Point, reach: Reach) -> NewLabel {
    NewLabel {
        name: name.to_string(),
        kind,
        at,
        reach,
        id: None,
    }
}

/// A gate where it is placed, if there is room for it, with the number of its
/// part and the ID that it gets.
fn unit(
    device: &Device,
    gate: &Gate,
    (part, id): (usize, Id),
    place: Place,
    room: &mut Room,
) -> Result<Unit, &'static str> {
    Ok(Unit {
        part,
        id,
        name: (device.gates.len() > 1).then(|| gate.unit.clone()),
        shapes: shapes(gate, room)?,
        place,
        supplies: Vec::new(),
    })
}

/// The drawing of a gate with its pins, if there is room for it.
fn shapes(gate: &Gate, room: &mut Room) -> Result<Vec<Shape>, &'static str> {
    let mut shapes = gate.shapes.clone();
    for pin in &gate.pins {
        let name = pin.pin.name.as_deref().unwrap_or_default();
        room.take(pin.numbers.len(), size_of::<Shape>() + name.len())?;
        shapes.extend(pin.numbers.iter().map(|number| {
            Shape::Pin(nova_core::Pin {
                number: number.clone(),
                ..pin.pin.clone()
            })
        }));
    }
    Ok(shapes)
}

fn distance(a: Point, b: Point) -> u64 {
    a.x.abs_diff(b.x).saturating_add(a.y.abs_diff(b.y))
}

/// Divides a segment into what hangs together in Nova. Each of the pins is
/// with whether it is the sign of a supply.
fn pieces(page: usize, wires: &[Wire], pins: &[(Point, bool)]) -> Vec<Piece> {
    // The wires are numbered first, then the pins.
    let mut groups = Groups::new(wires.len() + pins.len());
    let places = pins.iter().enumerate();
    groups.join_touching(
        &wires.iter().copied().enumerate().collect::<Vec<_>>(),
        places.map(|(number, (at, _))| (*at, wires.len() + number)),
    );
    let mut pieces: Vec<Piece> = Vec::new();
    let mut numbers: HashMap<usize, usize> = HashMap::new();
    for item in 0..wires.len() + pins.len() {
        let number = *numbers.entry(groups.of(item)).or_insert(pieces.len());
        if number == pieces.len() {
            pieces.push(Piece {
                page,
                spots: Vec::new(),
                supplies: Vec::new(),
                labels: Vec::new(),
            });
        }
        let piece = &mut pieces[number];
        match item.checked_sub(wires.len()) {
            None => piece.spots.extend([wires[item].from, wires[item].to]),
            Some(pin) => {
                let (at, is_supply) = pins[pin];
                if is_supply {
                    piece.supplies.push(at);
                }
                if piece.spots.is_empty() {
                    piece.spots.push(at);
                }
            }
        }
    }
    pieces
}
