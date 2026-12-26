//! The electrical rules of a schematic.

use std::collections::{HashMap, HashSet};

use crate::bus::Buses;
use crate::check::{check_schematic, finding, keep_one_each};
use crate::nets::{PlacedPin, placed_pins};
use crate::reference::natural_cmp;
use crate::whole::{Whole, whole};
use crate::{
    Finding, FindingKind, Id, Label, LabelKind, Libraries, Net, PinKind, Point, Project, Schematic,
    nets_of,
};

/// The mistakes with which a netlist would not say what the circuit is: a
/// symbol or a unit that no library has, a unit that is placed twice, an
/// unsupported turn, and a reference used twice or without a number. Check this
/// before writing a netlist.
pub fn netlist_errors(project: &Project) -> Vec<Finding> {
    let mut findings = erc(project);
    findings.retain(|finding| {
        matches!(
            finding.kind,
            FindingKind::MissingLibrarySymbol
                | FindingKind::MissingSymbol
                | FindingKind::UnknownUnit
                | FindingKind::UnitPlacedTwice
                | FindingKind::UnsupportedTurn
                | FindingKind::DuplicateReference
                | FindingKind::UnnumberedReference
        )
    });
    findings
}

/// Finds what is wrong with the schematic: everything [`check_design`] reports
/// about it, references without a number, and what the nets show:
///
/// - a pin that nothing is connected to and that has no no-connect mark,
/// - a mark on a connected pin, or on no pin,
/// - a label that connects fewer than two pins, or two names for one net,
/// - a label for one sheet that is called like one for all sheets,
/// - outputs of different parts driving one net,
/// - a power input on a net that no power output and no power symbol supplies,
/// - buses without a name, and names that do not go with the bus they are on,
/// - pins of blocks without a port, and the other way round.
///
/// What is wrong on a sheet that is used several times is reported for each
/// time, with IDs of the [whole design](whole()), or once if it is the same.
///
/// The order is the same every time.
///
/// [`check_design`]: crate::check_design
///
/// # Examples
///
/// ```
/// use nova_core::{Project, erc};
///
/// assert!(erc(&Project::default()).is_empty());
/// ```
pub fn erc(project: &Project) -> Vec<Finding> {
    erc_of(&whole(&project.schematic), &project.libraries)
}

/// The same for a design that was put together already.
pub(crate) fn erc_of(whole: &Whole, libraries: &Libraries) -> Vec<Finding> {
    let mut findings = Vec::new();
    check_schematic(whole, libraries, &mut findings);

    let schematic = &*whole.schematic;
    let mut symbols: Vec<_> = schematic.symbols.iter().collect();
    symbols.sort_by(|(_, a), (_, b)| natural_cmp(&a.reference, &b.reference));
    for (id, symbol) in symbols {
        if symbol.reference.is_empty() || symbol.reference.ends_with('?') {
            let kind = FindingKind::UnnumberedReference;
            findings.push(finding(kind, *id, &symbol.reference, "has no number"));
        }
    }

    let pins: HashMap<(Id, String), PlacedPin> = (placed_pins(schematic, libraries).into_iter())
        .map(|placed| ((placed.pin.symbol, placed.pin.number.clone()), placed))
        .collect();
    let marks: HashSet<(Id, Point)> = (schematic.no_connects.values())
        .map(|mark| (mark.sheet, mark.at))
        .collect();
    // The points of the marks that are on a pin.
    let mut used = HashSet::new();

    let nets = nets_of(whole, libraries);
    for net in &nets {
        let found: Vec<&PlacedPin> = (net.pins.iter())
            .map(|pin| &pins[&(pin.symbol, pin.number.clone())])
            .collect();
        let name_of = |placed: &PlacedPin| {
            let reference = &schematic.symbols[&placed.pin.symbol].reference;
            format!("{reference}.{}", placed.pin.number)
        };
        // Pins at one point share a mark, which is then reported once.
        let mut marked = Vec::new();
        for placed in &found {
            if let Some(at) = placed.at
                && marks.contains(&(placed.sheet, at))
                && used.insert((placed.sheet, at))
            {
                marked.push(*placed);
            }
        }

        if found.len() > 1 || !net.labels.is_empty() {
            for placed in &marked {
                let symbol = &schematic.symbols[&placed.pin.symbol];
                let number = &placed.pin.number;
                let message = format!("pin {number} is marked as not connected, but is connected");
                let kind = FindingKind::NoConnectConnected;
                findings.push(finding(kind, placed.object(), &symbol.reference, message));
            }
        } else if let [placed] = found[..]
            && marked.is_empty()
            && placed.shown_by.is_some()
            && placed.kind != PinKind::Unconnected
        {
            let symbol = &schematic.symbols[&placed.pin.symbol];
            let message = format!("pin {} is not connected", placed.pin.number);
            let kind = FindingKind::PinNotConnected;
            findings.push(finding(kind, placed.object(), &symbol.reference, message));
        }

        check_labels(schematic, net, &found, &name_of, &mut findings);
        check_drive(schematic, net, &found, &name_of, &mut findings);
    }

    for (id, mark) in &schematic.no_connects {
        if !used.contains(&(mark.sheet, mark.at)) {
            let kind = FindingKind::StrayNoConnect;
            let message = "a no-connect mark is on no pin";
            findings.push(finding(kind, *id, "", message));
        }
    }
    check_reach(schematic, &nets, &mut findings);
    check_buses(whole, &mut findings);
    check_ports(whole, &mut findings);
    keep_one_each(whole, &mut findings);
    findings
}

/// Finds what does not go together on buses.
fn check_buses(whole: &Whole, findings: &mut Vec<Finding>) {
    let labels = &whole.schematic.labels;
    let name = |id: &Id| labels.get(id).map_or("", |label| label.name.as_str());
    let buses = Buses::of(whole);
    for bus in &buses.buses {
        let called = match bus.names.first() {
            Some(first) => format!("the bus {}", first.name),
            None => "a bus".to_string(),
        };
        if let (None, false, Some(line)) =
            (bus.names.first(), bus.wires.is_empty(), bus.lines.first())
        {
            let kind = FindingKind::BusWithoutName;
            findings.push(finding(kind, *line, "", "a bus has no name"));
        }
        for same in bus.pairs() {
            let other = same.other;
            let counts = [bus.names[0].members.len(), other.members.len()];
            if !same.is_by_name && counts[0] != counts[1] {
                let message = format!(
                    "{called} of {} nets is also {} of {} nets",
                    counts[0], other.name, counts[1]
                );
                findings.push(finding(FindingKind::BusMismatch, other.id, "", message));
            }
        }
        let members = bus.names.iter().flat_map(|name| name.members.iter());
        let members: HashSet<&str> = members.map(String::as_str).collect();
        for (wire, on_wire) in &bus.wires {
            let message = match on_wire.first() {
                None => format!("a wire leaves {called} without a name for its net"),
                Some(_) if bus.names.is_empty() => continue,
                Some(_) if on_wire.iter().any(|id| members.contains(name(id))) => continue,
                Some(first) => format!("{} is no net of {called}", name(first)),
            };
            findings.push(finding(FindingKind::OffTheBus, *wire, "", message));
        }
    }
    if buses.is_cut {
        findings.push(Finding {
            kind: FindingKind::BusMismatch,
            ids: Vec::new(),
            message: "the buses have too many nets; some are left out".to_string(),
        });
    }
    let singles = buses.singles.iter().map(|id| (id, true));
    for (id, is_single) in singles.chain(buses.strays.iter().map(|id| (id, false))) {
        let message = match is_single {
            true => format!("label {} is on a bus, but stands for one net", name(id)),
            false => format!(
                "label {} stands for several nets, but is on no bus",
                name(id)
            ),
        };
        findings.push(finding(FindingKind::MisplacedName, *id, "", message));
    }
}

/// Finds pins of blocks and ports of their sheets without the other.
fn check_ports(whole: &Whole, findings: &mut Vec<Finding>) {
    let schematic = &*whole.schematic;
    let mut ports: HashMap<Id, Vec<(&str, Id)>> = HashMap::new();
    for (id, label) in &schematic.labels {
        if label.kind == LabelKind::Port {
            let ports = ports.entry(label.sheet).or_default();
            if !ports.iter().any(|(name, _)| *name == label.name) {
                ports.push((&label.name, *id));
            }
        }
    }
    for (id, block) in &schematic.blocks {
        let Some(shown) = whole.shown_by(*id) else {
            continue;
        };
        let ports = ports.get(&shown).map_or(&[][..], Vec::as_slice);
        let called = format!("block {}", block.name);
        let called = called.trim_end();
        for pin in &block.pins {
            if !ports.iter().any(|(name, _)| *name == pin.name) {
                let message = format!("its sheet has no port {}", pin.name);
                findings.push(finding(FindingKind::PinWithoutPort, *id, called, message));
            }
        }
        for (name, _) in ports {
            if !block.pins.iter().any(|pin| pin.name == *name) {
                let message = format!("it has no pin for the port {name}");
                findings.push(finding(FindingKind::PortWithoutPin, *id, called, message));
            }
        }
    }
    for (place, sheet) in whole.places.iter().zip(&schematic.sheets) {
        if place.path.is_empty() {
            for (name, id) in ports.get(&sheet.id).into_iter().flatten() {
                let message = format!("port {name} is on a sheet that no block shows");
                findings.push(finding(FindingKind::PortWithoutPin, *id, "", message));
            }
        }
    }
}

/// Finds the names that a sheet has for itself while others share them.
fn check_reach(schematic: &Schematic, nets: &[Net], findings: &mut Vec<Finding>) {
    let labels = &schematic.labels;
    let global = labels.values().filter(|label| label.kind.is_global());
    let global: HashSet<&str> = global.map(|label| label.name.as_str()).collect();
    // The labels that are on the net of all sheets that has their name.
    let mut joined: HashSet<Id> = HashSet::new();
    for net in nets {
        let own = || net.labels.iter().map(|id| (*id, &labels[id]));
        let shared: HashSet<&str> = own()
            .filter(|(_, label)| label.kind.is_global())
            .map(|(_, label)| label.name.as_str())
            .collect();
        let known = own().filter(|(_, label)| shared.contains(label.name.as_str()));
        joined.extend(known.map(|(id, _)| id));
    }
    let mut told = HashSet::new();
    for (id, label) in labels {
        let name = label.name.as_str();
        if !label.kind.is_global()
            && global.contains(name)
            && !joined.contains(id)
            && told.insert((label.sheet, name))
        {
            let message =
                format!("label {name} is only for its sheet, but another sheet has a global one");
            findings.push(finding(FindingKind::LocalAndGlobal, *id, "", message));
        }
    }
}

fn check_labels(
    schematic: &Schematic,
    net: &Net,
    pins: &[&PlacedPin],
    name_of: &dyn Fn(&PlacedPin) -> String,
    findings: &mut Vec<Finding>,
) {
    let labels: Vec<(Id, &Label)> = (net.labels.iter())
        .map(|id| (*id, &schematic.labels[id]))
        .collect();
    let Some(&(first, label)) = labels.first() else {
        return;
    };
    if pins.len() < 2 {
        let connects = match pins.first() {
            Some(pin) => format!("connects only {}", name_of(pin)),
            None => "is on no pin".to_string(),
        };
        let message = format!("label {} {connects}", label.name);
        findings.push(finding(
            FindingKind::LabelConnectsNothing,
            first,
            "",
            message,
        ));
    }
    // Names that count in the same place. Those of sheets in one another are
    // not the same.
    let mut firsts: HashMap<Option<Id>, &str> = HashMap::new();
    let mut told = HashSet::new();
    for &(id, other) in &labels {
        let name = other.name.as_str();
        let is_first = *firsts.entry(Some(other.sheet)).or_insert(name) == name;
        let is_global = other.kind.is_global();
        let is_shared = !is_global || *firsts.entry(None).or_insert(name) == name;
        // The net can be called as here, with the sheet before it.
        let is_same = (net.name.strip_suffix(name))
            .is_some_and(|before| before.is_empty() || before.ends_with('/'));
        if (!is_first || !is_shared) && !is_same && told.insert(name) {
            let message = format!("net {} is also named {}", net.name, other.name);
            findings.push(finding(FindingKind::NetNameConflict, id, "", message));
        }
    }
}

fn check_drive(
    schematic: &Schematic,
    net: &Net,
    pins: &[&PlacedPin],
    name_of: &dyn Fn(&PlacedPin) -> String,
    findings: &mut Vec<Finding>,
) {
    let drives = |kind| matches!(kind, PinKind::Output | PinKind::PowerOut);
    let drivers: Vec<_> = pins.iter().filter(|placed| drives(placed.kind)).collect();
    // A part may drive a net through several of its own pins.
    if let Some(first) = drivers.first()
        && let Some(second) = (drivers.iter()).find(|other| other.pin.symbol != first.pin.symbol)
    {
        let (a, b) = (name_of(first), name_of(second));
        findings.push(Finding {
            kind: FindingKind::OutputConflict,
            ids: vec![first.object(), second.object()],
            message: format!("net {}: {a} and {b} both drive it", net.name),
        });
    }

    let supplied = pins.iter().any(|placed| placed.kind == PinKind::PowerOut)
        || (net.labels.iter()).any(|id| {
            let kind = schematic.labels[id].kind;
            matches!(kind, LabelKind::Power | LabelKind::Ground)
        });
    // That a unit is on no sheet is said already.
    let takes = |placed: &PlacedPin| placed.kind == PinKind::PowerIn && placed.shown_by.is_some();
    if let Some(taker) = pins.iter().find(|placed| takes(placed))
        && !supplied
    {
        let name = name_of(taker);
        let message = format!(
            "net {}: {name} takes power, but nothing supplies it",
            net.name
        );
        let kind = FindingKind::PowerNotDriven;
        findings.push(finding(kind, taker.object(), "", message));
    }
}
