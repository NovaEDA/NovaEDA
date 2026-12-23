//! Which pins and wires of the schematic are joined together.

use std::collections::{BTreeMap, HashMap};

use crate::reference::natural_cmp;
use crate::{Id, Label, Pin, PinKind, Point, Project, Shape, SymbolInfo, Wire};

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
    pub(crate) at: Option<Point>,
    pub(crate) kind: PinKind,
}

/// Pins, wires and labels that are connected to one another.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Net {
    /// The name of its first label, or else one made from its first pin, such
    /// as `N_R1_2`. Empty for a net with neither.
    pub name: String,
    /// The pins, by the reference of their symbol and then by number.
    pub pins: Vec<NetPin>,
    /// The wires, by ID.
    pub wires: Vec<Id>,
    /// The labels, by ID.
    pub labels: Vec<Id>,
}

/// Works out the nets of the schematic. Every pin of every symbol, every wire
/// and every label is in exactly one of them; a pin that nothing touches has
/// one of its own.
///
/// - An end of a wire or of a pin, and a label, join every wire they lie on,
///   at the ends of the wire or in its middle.
/// - Pins and labels at the same point are joined.
/// - Labels of the same name are joined.
/// - Wires that only cross are not.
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
/// use nova_core::{Id, Point, Project, Wire, nets};
///
/// let mut project = Project::default();
/// for (number, x) in [(1, 0), (2, 5)] {
///     let wire = Wire { from: Point { x, y: 0 }, to: Point { x: x + 5, y: 0 } };
///     project.schematic.wires.insert(Id::from_u128(number), wire);
/// }
/// // The two wires meet end to end.
/// assert_eq!(nets(&project).len(), 1);
/// ```
pub fn nets(project: &Project) -> Vec<Net> {
    let wires: Vec<(&Id, &Wire)> = project.schematic.wires.iter().collect();
    let labels: Vec<(&Id, &Label)> = project.schematic.labels.iter().collect();
    let pins = placed_pins(project);
    // The wires are numbered first, then the labels, then the pins.
    let first_pin = wires.len() + labels.len();
    let mut parents: Vec<usize> = (0..first_pin + pins.len()).collect();

    // Every point where something ends, with one of the things ending there.
    let mut ends: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    let wire_ends = (wires.iter().enumerate())
        .flat_map(|(item, (_, wire))| [(item, wire.from), (item, wire.to)]);
    let label_ends =
        (labels.iter().enumerate()).map(|(number, (_, label))| (wires.len() + number, label.at));
    let pin_ends = (pins.iter().enumerate())
        .filter_map(|(number, placed)| Some((first_pin + number, placed.at?)));
    for (item, point) in wire_ends.chain(label_ends).chain(pin_ends) {
        let first = *ends.entry((point.x, point.y)).or_insert(item);
        join(&mut parents, first, item);
    }
    let mut named: HashMap<&str, usize> = HashMap::new();
    for (number, (_, label)) in labels.iter().enumerate() {
        let item = wires.len() + number;
        let first = *named.entry(&label.name).or_insert(item);
        join(&mut parents, first, item);
    }

    // A wire also joins what ends in its middle.
    for (item, (_, wire)) in wires.iter().enumerate() {
        let (a, b) = (wire.from, wire.to);
        // The points are sorted by `x`, then `y`, so this range holds all
        // that are within the wire's bounds.
        let low = (a.x.min(b.x), a.y.min(b.y));
        let high = (a.x.max(b.x), a.y.max(b.y));
        for (&(x, y), &other) in ends.range(low..=high) {
            if is_on(Point { x, y }, wire) {
                join(&mut parents, item, other);
            }
        }
    }

    let mut nets: Vec<Net> = Vec::new();
    let mut numbers: HashMap<usize, usize> = HashMap::new();
    let mut net_of = |item: usize, nets: &mut Vec<Net>| {
        let number = *numbers
            .entry(root(&mut parents, item))
            .or_insert(nets.len());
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
    for (item, (id, _)) in wires.iter().enumerate() {
        let net = net_of(item, &mut nets);
        nets[net].wires.push(**id);
    }
    for (number, (id, label)) in labels.iter().enumerate() {
        let net = net_of(wires.len() + number, &mut nets);
        nets[net].labels.push(**id);
        if nets[net].name.is_empty() {
            nets[net].name.clone_from(&label.name);
        }
    }
    for net in &mut nets {
        if let (true, Some(pin)) = (net.name.is_empty(), net.pins.first()) {
            let reference = &project.schematic.symbols[&pin.symbol].reference;
            net.name = format!("N_{reference}_{}", pin.number);
        }
    }
    nets
}

/// The pins of the symbols on the schematic, in the order they are listed in,
/// each with what is known about it.
pub(crate) fn placed_pins(project: &Project) -> Vec<PlacedPin> {
    let mut symbols: Vec<_> = project.schematic.symbols.iter().collect();
    symbols.sort_by(|(_, a), (_, b)| natural_cmp(&a.reference, &b.reference));

    // Many parts share a symbol, which is then resolved once.
    let mut known: HashMap<&str, Option<SymbolInfo>> = HashMap::new();
    let mut pins = Vec::new();
    for (id, symbol) in symbols {
        let Some(lib) = &symbol.lib else {
            continue;
        };
        let info = known
            .entry(lib)
            .or_insert_with(|| project.libraries.symbol(lib));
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
                at: symbol.place(pin.at),
                kind: pin.kind,
            });
        }
    }
    pins
}

/// Whether `point` lies on the wire, its ends included.
pub(crate) fn is_on(point: Point, wire: &Wire) -> bool {
    let (a, b) = (wire.from, wire.to);
    let within = |value: i64, a: i64, b: i64| (a.min(b)..=a.max(b)).contains(&value);
    // Within the bounds of the wire the two products have the same sign, so
    // comparing their sizes is enough. Any two coordinates are less than 2^64
    // apart, so neither product overflows.
    let product = |a: u64, b: u64| u128::from(a) * u128::from(b);
    within(point.x, a.x, b.x)
        && within(point.y, a.y, b.y)
        && product(a.x.abs_diff(b.x), a.y.abs_diff(point.y))
            == product(a.y.abs_diff(b.y), a.x.abs_diff(point.x))
}

/// The item that stands for everything joined to `item`.
fn root(parents: &mut [usize], mut item: usize) -> usize {
    while parents[item] != item {
        parents[item] = parents[parents[item]];
        item = parents[item];
    }
    item
}

/// Joins the groups of two items.
fn join(parents: &mut [usize], a: usize, b: usize) {
    let (a, b) = (root(parents, a), root(parents, b));
    parents[b] = a;
}
