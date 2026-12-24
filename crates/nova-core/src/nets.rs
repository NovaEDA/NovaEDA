//! Which pins and wires of the schematic are joined together.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::reference::natural_cmp;
use crate::{Groups, Id, Label, Pin, PinKind, Point, Project, Shape, SymbolInfo, Wire};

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
    /// The name of its first label, where one for all sheets comes before the
    /// others, or else one made from its first pin, such as `N_R1_2`. Empty
    /// for a net with neither. No other net has the name.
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

/// Works out the nets of the schematic. Every pin of every symbol, every wire
/// and every label is in exactly one of them; a pin that nothing touches has
/// one of its own.
///
/// - An end of a wire or of a pin, and a label, join every wire they lie on,
///   at the ends of the wire or in its middle.
/// - Pins and labels at the same point are joined.
/// - Labels of the same name are joined if they are on one sheet, and on any
///   sheets if both are [for all of them](LabelKind::is_global).
/// - Wires that only cross are not, nor is what is on different sheets.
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
    let wires: Vec<Wire> = project.schematic.wires.values().copied().collect();
    let labels: Vec<(&Id, &Label)> = project.schematic.labels.iter().collect();
    let pins = placed_pins(project);
    // The wires are numbered first, then the labels, then the pins.
    let first_pin = wires.len() + labels.len();
    let mut groups = Groups::new(first_pin + pins.len());
    // What is on each sheet: its wires, and the ends of all else.
    type OnSheet = (Vec<(usize, Wire)>, Vec<(Point, usize)>);
    let mut sheets: BTreeMap<Id, OnSheet> = BTreeMap::new();
    for (number, wire) in wires.iter().enumerate() {
        let (wires, _) = sheets.entry(wire.sheet).or_default();
        wires.push((number, *wire));
    }
    for (number, (_, label)) in labels.iter().enumerate() {
        let (_, ends) = sheets.entry(label.sheet).or_default();
        ends.push((label.at, wires.len() + number));
    }
    for (number, placed) in pins.iter().enumerate() {
        if let Some(at) = placed.at {
            let (_, ends) = sheets.entry(placed.sheet).or_default();
            ends.push((at, first_pin + number));
        }
    }
    for (wires, ends) in sheets.into_values() {
        groups.join_touching(&wires, ends);
    }
    let mut named: HashMap<(Option<Id>, &str), usize> = HashMap::new();
    for (number, (_, label)) in labels.iter().enumerate() {
        let item = wires.len() + number;
        let scope = (!label.kind.is_global()).then_some(label.sheet);
        let first = *named.entry((scope, &label.name)).or_insert(item);
        groups.join(first, item);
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
    for (item, id) in project.schematic.wires.keys().enumerate() {
        let net = net_of(item, &mut nets);
        nets[net].wires.push(*id);
    }
    for (number, (id, label)) in labels.iter().enumerate() {
        let net = net_of(wires.len() + number, &mut nets);
        nets[net].labels.push(**id);
        if nets[net].name.is_empty() && label.kind.is_global() {
            nets[net].name.clone_from(&label.name);
        }
    }
    name_others(project, &mut nets);
    nets
}

/// Names the nets that have no name for all sheets.
fn name_others(project: &Project, nets: &mut [Net]) {
    let schematic = &project.schematic;
    let titles = schematic.sheets.iter().skip(1);
    let titles: HashMap<Id, &str> = titles.map(|sheet| (sheet.id, sheet.title())).collect();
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
    for net in nets.iter_mut().filter(|net| net.name.is_empty()) {
        if let Some(label) = net.labels.first().map(|id| &schematic.labels[id]) {
            let name = match titles.get(&label.sheet) {
                Some(title) => format!("{title}/{}", label.name),
                None => label.name.clone(),
            };
            name_as(net, name);
        }
    }
    for net in nets.iter_mut().filter(|net| net.name.is_empty()) {
        if let Some(pin) = net.pins.first() {
            let reference = &schematic.symbols[&pin.symbol].reference;
            let name = format!("N_{reference}_{}", pin.number);
            name_as(net, name);
        }
    }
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
                sheet: symbol.sheet,
                at: symbol.place(pin.at),
                kind: pin.kind,
            });
        }
    }
    pins
}
