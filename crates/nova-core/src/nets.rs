//! Which pins and wires of the schematic are joined together.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::bus::{Buses, Scope, is_bus_name};
use crate::reference::natural_cmp;
use crate::whole::{Whole, short, whole};
use crate::{
    Groups, Id, Label, LabelKind, Libraries, Pin, PinKind, Point, Project, Schematic, Shape,
    SymbolInfo, Wire,
};

/// A pin of a symbol on the schematic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetPin {
    /// The symbol that has the pin.
    pub symbol: Id,
    /// The number of the pin.
    pub number: String,
}

/// A pin with where its end is, if that is known, and its electrical type.
pub(crate) struct PlacedPin {
    pub(crate) pin: NetPin,
    pub(crate) sheet: Id,
    pub(crate) at: Option<Point>,
    pub(crate) kind: PinKind,
}

/// Pins, wires and labels that are connected to one another.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Net {
    /// The name of one of its labels, or else one made from its first pin, such
    /// as `N_R1_2`. Empty for a net with neither. No other net has the name.
    /// Labels for all sheets come before the others, and ports after them. Of
    /// the same kind, the one in fewer blocks counts, then the first by name.
    ///
    /// The name of a net that is only labeled on a further sheet begins with
    /// that of the sheet, as in `Power/OUT`. If another net has the name too,
    /// there is a `/` before it, and from the third one on a number after it.
    pub name: String,
    /// The pins, by the reference of their symbol and then by number.
    pub pins: Vec<NetPin>,
    /// The wires, by ID.
    pub wires: Vec<Id>,
    /// The labels, by ID.
    pub labels: Vec<Id>,
}

/// Works out the nets of the [whole design](whole()), with the IDs that things
/// have there. Every pin of every symbol, every wire and every label for one
/// net is in exactly one of them; a pin that nothing touches has one of its
/// own.
///
/// - An end of a wire or of a pin, and a label, join every wire they lie on,
///   at the ends of the wire or in its middle.
/// - Pins and labels at the same point are joined.
/// - Labels of the same name are joined if they are on one sheet, and on any
///   sheets if both are [for all of them](LabelKind::is_global).
/// - What is at a pin of a block is joined to the ports of its name on the
///   sheet that the block shows.
/// - A wire that ends on a bus is joined to the net of the bus that its label
///   names, but not to other wires that end there. If a bus has several names, their nets are joined by name, or else
///   by their place.
/// - Wires that only cross are not joined, nor is what is on different sheets.
///
/// Pins are placed as by [`PlacedSymbol::place`](crate::PlacedSymbol::place).
/// Where that gives no place they join nothing. A symbol that no library has
/// brings no pins.
///
/// Nets with pins come first, in the order of their first pin; the others
/// follow in the order of their first wire, then of their first label.
///
/// # Examples
///
/// ```
/// use nova_core::{FIRST_SHEET, Id, Point, Project, Wire, nets};
///
/// let mut project = Project::default();
/// for (number, x) in [(1, 0), (2, 5)] {
///     let (from, to) = (Point { x, y: 0 }, Point { x: x + 5, y: 0 });
///     let wire = Wire { sheet: FIRST_SHEET, from, to };
///     project.schematic.wires.insert(Id::from_u128(number), wire);
/// }
/// // The two wires meet end to end.
/// assert_eq!(nets(&project).len(), 1);
/// ```
pub fn nets(project: &Project) -> Vec<Net> {
    nets_of(&whole(&project.schematic), &project.libraries)
}

/// Works out the nets of a design that was made whole already, as [`nets`].
pub fn nets_of(whole: &Whole, libraries: &Libraries) -> Vec<Net> {
    let schematic = &*whole.schematic;
    let wires: Vec<Wire> = schematic.wires.values().copied().collect();
    let labels: Vec<(&Id, &Label)> = (schematic.labels.iter())
        .filter(|(_, label)| !is_bus_name(&label.name))
        .collect();
    // The pins of blocks, with their sheet and the one that the block shows.
    let doors: Vec<(Id, Point, Id, &str)> = (schematic.blocks.iter())
        .filter_map(|(id, block)| Some((block, whole.shown_by(*id)?)))
        .flat_map(|(block, shown)| {
            let pins = block.pins.iter();
            pins.map(move |pin| (block.sheet, pin.at, shown, pin.name.as_str()))
        })
        .filter(|(.., name)| !is_bus_name(name))
        .collect();
    let pins = placed_pins(schematic, libraries);
    // The wires are numbered first, then the labels, then the pins of symbols
    // and those of blocks.
    let first_pin = wires.len() + labels.len();
    let first_door = first_pin + pins.len();
    let mut groups = Groups::new(first_door + doors.len());
    // What is on each sheet: its wires, its buses, and the ends of all else.
    type OnSheet = (Vec<(usize, Wire)>, Vec<Wire>, Vec<(Point, usize)>);
    let mut sheets: BTreeMap<Id, OnSheet> = BTreeMap::new();
    for (number, wire) in wires.iter().enumerate() {
        let (wires, ..) = sheets.entry(wire.sheet).or_default();
        wires.push((number, *wire));
    }
    for bus in schematic.buses.values() {
        let (_, buses, _) = sheets.entry(bus.sheet).or_default();
        buses.push(*bus);
    }
    for (number, (_, label)) in labels.iter().enumerate() {
        let (.., ends) = sheets.entry(label.sheet).or_default();
        ends.push((label.at, wires.len() + number));
    }
    for (number, placed) in pins.iter().enumerate() {
        if let Some(at) = placed.at {
            let (.., ends) = sheets.entry(placed.sheet).or_default();
            ends.push((at, first_pin + number));
        }
    }
    for (number, (sheet, at, ..)) in doors.iter().enumerate() {
        let (.., ends) = sheets.entry(*sheet).or_default();
        ends.push((*at, first_door + number));
    }
    for (wires, buses, ends) in sheets.into_values() {
        groups.join_beside(&wires, &buses, ends);
    }

    // The first thing of each name.
    let mut named: HashMap<(Scope, &str), usize> = HashMap::new();
    for (number, (_, label)) in labels.iter().enumerate() {
        let item = wires.len() + number;
        for scope in Scope::of(label) {
            let first = *named.entry((scope, &label.name)).or_insert(item);
            groups.join(first, item);
        }
    }
    for (number, (_, _, shown, name)) in doors.iter().enumerate() {
        let item = first_door + number;
        let first = *named.entry((Scope::Port(*shown), name)).or_insert(item);
        groups.join(first, item);
    }
    // Without lines, buses are where pins of blocks touch something.
    let has_buses = !(schematic.buses.is_empty() && schematic.blocks.is_empty());
    let buses = match has_buses {
        true => Buses::of(whole),
        false => Buses::default(),
    };
    let own_labels: HashMap<Id, usize> = match buses.buses.is_empty() {
        true => HashMap::new(),
        false => (labels.iter().enumerate())
            .map(|(number, (id, _))| (**id, number))
            .collect(),
    };
    // Names for all sheets that nets have from a bus.
    let mut from_bus: Vec<(usize, &str)> = Vec::new();
    for bus in &buses.buses {
        // Each net of a name of the bus, in all places where the name counts.
        let mut item_of = |scopes: &[Scope], name| {
            let mut first = None;
            for scope in scopes {
                let item = *(named.entry((*scope, name))).or_insert_with(|| groups.add());
                if *scope == Scope::All {
                    from_bus.push((item, name));
                }
                match first {
                    None => first = Some(item),
                    Some(first) => groups.join(first, item),
                }
            }
            first
        };
        for name in bus.names.iter().filter(|name| name.scopes.len() > 1) {
            for member in name.members.iter() {
                item_of(&name.scopes, member);
            }
        }
        let mut joined = Vec::new();
        if let Some(first) = bus.names.first() {
            for same in bus.pairs() {
                for (own, others) in same.nets {
                    let other = item_of(&same.other.scopes, others);
                    joined.push((item_of(&first.scopes, own), other));
                }
            }
        }
        let known: Vec<(&str, &[Scope])> = (bus.names.iter())
            .flat_map(|name| {
                let members = name.members.iter();
                members.map(|member| (member.as_str(), name.scopes.as_slice()))
            })
            .collect();
        let known: HashMap<&str, &[Scope]> = known.into_iter().rev().collect();
        for (_, on_wire) in &bus.wires {
            for label in on_wire.iter().filter_map(|id| own_labels.get(id)) {
                if let Some(scopes) = known.get(labels[*label].1.name.as_str()) {
                    let name = labels[*label].1.name.as_str();
                    joined.push((Some(wires.len() + label), item_of(scopes, name)));
                }
            }
        }
        for (a, b) in joined {
            if let (Some(a), Some(b)) = (a, b) {
                groups.join(a, b);
            }
        }
    }

    let mut nets: Vec<Net> = Vec::new();
    let mut numbers: HashMap<usize, usize> = HashMap::new();
    let mut net_of = |item: usize, nets: &mut Vec<Net>| {
        let number = *numbers.entry(groups.of(item)).or_insert(nets.len());
        if number == nets.len() {
            nets.push(Net::default());
        }
        number
    };
    // The pins are in the order they are listed in, so this orders the nets.
    for (number, placed) in pins.into_iter().enumerate() {
        let net = net_of(first_pin + number, &mut nets);
        nets[net].pins.push(placed.pin);
    }
    for (item, id) in schematic.wires.keys().enumerate() {
        let net = net_of(item, &mut nets);
        nets[net].wires.push(*id);
    }
    let places: HashMap<Id, (usize, usize)> = (whole.places.iter().zip(&schematic.sheets))
        .enumerate()
        .map(|(number, (place, sheet))| (sheet.id, (place.path.len(), number)))
        .collect();
    // The best label of each net: how good it is, and which.
    let mut best: Vec<Option<(LabelRank<'_>, usize)>> = vec![None; nets.len()];
    for (number, (id, label)) in labels.iter().enumerate() {
        let net = net_of(wires.len() + number, &mut nets);
        best.resize(nets.len(), None);
        nets[net].labels.push(**id);
        let rank = LabelRank::of(label, places.get(&label.sheet).copied());
        if best[net].is_none_or(|(known, _)| rank < known) {
            best[net] = Some((rank, number));
        }
    }
    let mut found: Vec<Option<&Label>> = Vec::with_capacity(nets.len());
    for (net, best) in nets.iter_mut().zip(best) {
        let label = best.map(|(_, number)| labels[number].1);
        if let Some(label) = label.filter(|label| label.kind.is_global()) {
            net.name.clone_from(&label.name);
        }
        found.push(label);
    }
    for (item, name) in from_bus {
        if let Some(net) = numbers.get(&groups.of(item))
            && nets[*net].name.is_empty()
        {
            nets[*net].name = name.to_string();
        }
    }
    name_others(schematic, &found, &mut nets);
    nets
}

/// Which label gives its name to a net: the least one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct LabelRank<'a> {
    /// Those for all sheets, then signals, then ports.
    kind: u8,
    /// The number of blocks it is in, and of its sheet.
    place: (usize, usize),
    name: &'a str,
}

impl<'a> LabelRank<'a> {
    fn of(label: &'a Label, place: Option<(usize, usize)>) -> Self {
        let (kind, place) = match label.kind {
            LabelKind::Signal => (1, place),
            LabelKind::Port => (2, place),
            LabelKind::Global | LabelKind::Power | LabelKind::Ground => (0, None),
        };
        LabelRank {
            kind,
            place: place.unwrap_or_default(),
            name: &label.name,
        }
    }
}

/// Names the nets that have no name for all sheets. `best` is the label that
/// each is called after.
fn name_others(schematic: &Schematic, best: &[Option<&Label>], nets: &mut [Net]) {
    let titles = schematic.sheets.iter().skip(1);
    let titles: HashMap<Id, &str> = titles
        .map(|sheet| (sheet.id, short(sheet.title())))
        .collect();
    let mut used: HashSet<String> = (nets.iter())
        .map(|net| net.name.clone())
        .filter(|name| !name.is_empty())
        .collect();
    // How many nets wanted a name that was taken.
    let mut wanted: HashMap<String, usize> = HashMap::new();
    let mut name_as = |net: &mut Net, name: String| {
        net.name = name.clone();
        while !used.insert(net.name.clone()) {
            let count = wanted.entry(name.clone()).or_default();
            *count += 1;
            net.name = match count {
                1 => format!("/{name}"),
                count => format!("/{name}_{count}"),
            };
        }
    };
    for (net, label) in nets.iter_mut().zip(best) {
        if let Some(label) = label.filter(|_| net.name.is_empty()) {
            let name = match titles.get(&label.sheet) {
                Some(title) => format!("{title}/{}", label.name),
                None => label.name.clone(),
            };
            name_as(net, name);
        }
    }
    for net in nets.iter_mut().filter(|net| net.name.is_empty()) {
        if let Some(pin) = net.pins.first() {
            let reference = short(&schematic.symbols[&pin.symbol].reference);
            let name = format!("N_{reference}_{}", pin.number);
            name_as(net, name);
        }
    }
}

/// The pins of the symbols on the schematic, in the order they are listed in,
/// each with what is known about it.
pub(crate) fn placed_pins(schematic: &Schematic, libraries: &Libraries) -> Vec<PlacedPin> {
    let mut symbols: Vec<_> = schematic.symbols.iter().collect();
    symbols.sort_by(|(_, a), (_, b)| natural_cmp(&a.reference, &b.reference));

    // Many parts share a symbol, which is then resolved once.
    let mut known: HashMap<&str, Option<SymbolInfo>> = HashMap::new();
    let mut pins = Vec::new();
    for (id, symbol) in symbols {
        let Some(lib) = &symbol.lib else {
            continue;
        };
        let info = known.entry(lib).or_insert_with(|| libraries.symbol(lib));
        let Some(info) = info else {
            continue;
        };
        let mut own: Vec<&Pin> = (info.shapes.iter())
            .filter_map(|shape| match shape {
                Shape::Pin(pin) => Some(pin),
                _ => None,
            })
            .collect();
        own.sort_by(|a, b| natural_cmp(&a.number, &b.number));
        for pin in own {
            pins.push(PlacedPin {
                pin: NetPin {
                    symbol: *id,
                    number: pin.number.clone(),
                },
                sheet: symbol.sheet,
                at: symbol.place(pin.at),
                kind: pin.kind,
            });
        }
    }
    pins
}
