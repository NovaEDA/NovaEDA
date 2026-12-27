//! Which pins and wires of the schematic are joined together.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::bus::{Buses, Scope, is_bus_name};
use crate::reference::natural_cmp;
use crate::whole::{Whole, short, whole};
use crate::{
    Groups, Id, Label, LabelKind, Libraries, PinKind, PlacedUnit, Point, Project, Schematic,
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
    /// The symbol or the further unit that shows it, if one does.
    pub(crate) shown_by: Option<Id>,
    pub(crate) sheet: Id,
    pub(crate) at: Option<Point>,
    pub(crate) kind: PinKind,
}

impl PlacedPin {
    /// What to select to see the pin.
    pub(crate) fn object(&self) -> Id {
        self.shown_by.unwrap_or(self.pin.symbol)
    }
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
///   names, but not to other wires that end there. If a bus has several names,
///   their nets are joined by name, or else by their place.
/// - Wires that only cross are not joined, nor is what is on different sheets.
///
/// Pins are placed as by [`PlacedSymbol::place`](crate::PlacedSymbol::place).
/// Where that gives no place they join nothing, and neither do those of a unit
/// that is on no sheet. A symbol that no library has brings no pins.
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
    let things = Things::of(whole, libraries);
    // Without lines, buses are where pins of blocks touch something.
    let has_buses = !(schematic.buses.is_empty() && schematic.blocks.is_empty());
    let buses = match has_buses {
        true => Buses::of(whole),
        false => Buses::default(),
    };
    let mut joined = Joined::by_place(&things);
    joined.by_name(&things);
    joined.by_bus(&things, &buses);
    joined.into_nets(things, whole)
}

/// A pin of a block.
struct Door<'w> {
    /// The sheet that it is on.
    sheet: Id,
    at: Point,
    /// The sheet that the block shows.
    shown: Id,
    name: &'w str,
}

/// All that nets are made of. The wires are numbered first, then the labels,
/// then the pins of symbols and those of blocks.
struct Things<'w> {
    schematic: &'w Schematic,
    wires: Vec<Wire>,
    /// The labels that are for one net.
    labels: Vec<(&'w Id, &'w Label)>,
    pins: Vec<PlacedPin>,
    doors: Vec<Door<'w>>,
}

impl<'w> Things<'w> {
    fn of(whole: &'w Whole, libraries: &Libraries) -> Self {
        let schematic = &*whole.schematic;
        let labels = schematic.labels.iter();
        let blocks = schematic.blocks.iter();
        let doors = blocks
            .filter_map(|(id, block)| Some((block, whole.shown_by(*id)?)))
            .flat_map(|(block, shown)| {
                block.pins.iter().map(move |pin| Door {
                    sheet: block.sheet,
                    at: pin.at,
                    shown,
                    name: &pin.name,
                })
            });
        Things {
            schematic,
            wires: schematic.wires.values().copied().collect(),
            labels: labels
                .filter(|(_, label)| !is_bus_name(&label.name))
                .collect(),
            pins: placed_pins(schematic, libraries),
            doors: doors.filter(|door| !is_bus_name(door.name)).collect(),
        }
    }

    fn first_label(&self) -> usize {
        self.wires.len()
    }

    fn first_pin(&self) -> usize {
        self.first_label() + self.labels.len()
    }

    fn first_door(&self) -> usize {
        self.first_pin() + self.pins.len()
    }

    fn count(&self) -> usize {
        self.first_door() + self.doors.len()
    }

    /// Where each thing but wires joins others: its sheet, the place and its
    /// number.
    fn ends(&self) -> impl Iterator<Item = (Id, Point, usize)> {
        let labels = (self.labels.iter()).map(|(_, label)| (label.sheet, Some(label.at)));
        let pins = self.pins.iter().map(|pin| (pin.sheet, pin.at));
        let doors = self.doors.iter().map(|door| (door.sheet, Some(door.at)));
        let all = labels.chain(pins).chain(doors).zip(self.first_label()..);
        all.filter_map(|((sheet, at), number)| Some((sheet, at?, number)))
    }
}

/// Which things are joined.
struct Joined<'w> {
    groups: Groups,
    /// The first thing of each name.
    named: HashMap<(Scope, &'w str), usize>,
    /// Names for all sheets that nets have from a bus.
    from_bus: Vec<(usize, &'w str)>,
}

impl<'w> Joined<'w> {
    /// Joins what touches.
    fn by_place(things: &Things) -> Self {
        // What is on each sheet: its wires, its buses, and the ends of all
        // else.
        type OnSheet = (Vec<(usize, Wire)>, Vec<Wire>, Vec<(Point, usize)>);
        let mut sheets: BTreeMap<Id, OnSheet> = BTreeMap::new();
        for (number, wire) in things.wires.iter().enumerate() {
            let (wires, ..) = sheets.entry(wire.sheet).or_default();
            wires.push((number, *wire));
        }
        for bus in things.schematic.buses.values() {
            let (_, buses, _) = sheets.entry(bus.sheet).or_default();
            buses.push(*bus);
        }
        for (sheet, at, number) in things.ends() {
            let (.., ends) = sheets.entry(sheet).or_default();
            ends.push((at, number));
        }
        let mut groups = Groups::new(things.count());
        for (wires, buses, ends) in sheets.into_values() {
            groups.join_beside(&wires, &buses, ends);
        }
        Joined {
            groups,
            named: HashMap::new(),
            from_bus: Vec::new(),
        }
    }

    /// Joins labels and pins of blocks that have the same name where that
    /// counts.
    fn by_name(&mut self, things: &Things<'w>) {
        let labels = (things.labels.iter()).zip(things.first_label()..);
        let labels = labels.flat_map(|((_, label), item)| {
            let scopes = Scope::of(label).into_iter();
            scopes.map(move |scope| (scope, label.name.as_str(), item))
        });
        let doors = (things.doors.iter()).zip(things.first_door()..);
        let doors = doors.map(|(door, item)| (Scope::Port(door.shown), door.name, item));
        for (scope, name, item) in labels.chain(doors) {
            let first = *self.named.entry((scope, name)).or_insert(item);
            self.groups.join(first, item);
        }
    }

    /// The net of a name in all places where it counts, which are then joined.
    fn item_of(&mut self, scopes: &[Scope], name: &'w str) -> Option<usize> {
        let mut first = None;
        for scope in scopes {
            let new = || self.groups.add();
            let item = *self.named.entry((*scope, name)).or_insert_with(new);
            if *scope == Scope::All {
                self.from_bus.push((item, name));
            }
            match first {
                None => first = Some(item),
                Some(first) => self.groups.join(first, item),
            }
        }
        first
    }

    /// Joins the nets of buses.
    fn by_bus(&mut self, things: &Things<'w>, buses: &'w Buses) {
        if buses.buses.is_empty() {
            return;
        }
        let label_of: HashMap<Id, usize> = (things.labels.iter().enumerate())
            .map(|(number, (id, _))| (**id, number))
            .collect();
        for bus in &buses.buses {
            for name in bus.names.iter().filter(|name| name.scopes.len() > 1) {
                for member in name.members.iter() {
                    self.item_of(&name.scopes, member);
                }
            }
            let mut same = Vec::new();
            if let Some(first) = bus.names.first() {
                for pair in bus.pairs() {
                    for (own, others) in pair.nets {
                        let other = self.item_of(&pair.other.scopes, others);
                        same.push((self.item_of(&first.scopes, own), other));
                    }
                }
            }
            // The first name that has a net tells where it counts.
            let known = (bus.names.iter()).flat_map(|name| {
                let members = name.members.iter();
                members.map(|member| (member.as_str(), name.scopes.as_slice()))
            });
            let known: Vec<(&str, &[Scope])> = known.collect();
            let known: HashMap<&str, &[Scope]> = known.into_iter().rev().collect();
            for (_, on_wire) in &bus.wires {
                for number in on_wire.iter().filter_map(|id| label_of.get(id)) {
                    let name = things.labels[*number].1.name.as_str();
                    if let Some(scopes) = known.get(name) {
                        let item = things.first_label() + number;
                        same.push((Some(item), self.item_of(scopes, name)));
                    }
                }
            }
            for (a, b) in same {
                if let (Some(a), Some(b)) = (a, b) {
                    self.groups.join(a, b);
                }
            }
        }
    }

    /// Makes nets of what is joined.
    fn into_nets(mut self, things: Things, whole: &Whole) -> Vec<Net> {
        let schematic = things.schematic;
        let (first_label, first_pin) = (things.first_label(), things.first_pin());
        let mut nets: Vec<Net> = Vec::new();
        let mut numbers: HashMap<usize, usize> = HashMap::new();
        let mut net_of = |item: usize, nets: &mut Vec<Net>| {
            let number = *(numbers.entry(self.groups.of(item))).or_insert(nets.len());
            if number == nets.len() {
                nets.push(Net::default());
            }
            number
        };
        // The pins are in the order they are listed in, so this orders the
        // nets.
        for (placed, item) in things.pins.into_iter().zip(first_pin..) {
            let net = net_of(item, &mut nets);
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
        let mut best: Vec<Option<(LabelRank, &Label)>> = vec![None; nets.len()];
        for ((id, label), item) in things.labels.iter().zip(first_label..) {
            let net = net_of(item, &mut nets);
            best.resize(nets.len(), None);
            nets[net].labels.push(**id);
            let rank = LabelRank::of(label, places.get(&label.sheet).copied());
            if best[net].is_none_or(|(known, _)| rank < known) {
                best[net] = Some((rank, label));
            }
        }
        let best: Vec<Option<&Label>> = (best.into_iter())
            .map(|best| best.map(|(_, label)| label))
            .collect();
        for (net, label) in nets.iter_mut().zip(&best) {
            if let Some(label) = label.filter(|label| label.kind.is_global()) {
                net.name.clone_from(&label.name);
            }
        }
        for (item, name) in self.from_bus {
            if let Some(net) = numbers.get(&self.groups.of(item))
                && nets[*net].name.is_empty()
            {
                nets[*net].name = name.to_string();
            }
        }
        name_others(schematic, &best, &mut nets);
        nets
    }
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
    let units = units_by_symbol(schematic);
    let mut pins = Vec::new();
    for (id, symbol) in symbols {
        let Some(lib) = &symbol.lib else {
            continue;
        };
        let info = known.entry(lib).or_insert_with(|| libraries.symbol(lib));
        let Some(info) = info else {
            continue;
        };
        let here = symbol.unit.as_deref();
        let here = info.has_unit(here).then(|| info.unit_name(here));
        let further = units.get(id).map_or(&[][..], Vec::as_slice);
        let info = info.swapped(&symbol.swaps);
        let mut own: Vec<_> = info.pins_by_unit().collect();
        own.sort_by(|(_, a), (_, b)| natural_cmp(&a.number, &b.number));
        for (unit, pin) in own {
            // A unit that is placed twice counts where it is first.
            let apart = || {
                further
                    .iter()
                    .find(|(_, placed)| unit == Some(&placed.unit))
            };
            let (shown_by, sheet, at) = if here == Some(unit) {
                (Some(*id), symbol.sheet, symbol.place(pin.at))
            } else if let Some((id, placed)) = apart() {
                (Some(*id), placed.sheet, placed.place(pin.at))
            } else {
                (None, symbol.sheet, None)
            };
            pins.push(PlacedPin {
                pin: NetPin {
                    symbol: *id,
                    number: pin.number.clone(),
                },
                shown_by,
                sheet,
                at,
                kind: pin.kind,
            });
        }
    }
    pins
}

/// The further units of each symbol, by ID.
pub(crate) fn units_by_symbol(schematic: &Schematic) -> HashMap<Id, Vec<(Id, &PlacedUnit)>> {
    let mut units: HashMap<Id, Vec<(Id, &PlacedUnit)>> = HashMap::new();
    for (id, unit) in &schematic.units {
        units.entry(unit.symbol).or_default().push((*id, unit));
    }
    units
}
