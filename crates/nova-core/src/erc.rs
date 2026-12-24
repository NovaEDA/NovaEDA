//! The electrical rules of a schematic.

use std::collections::{HashMap, HashSet};

use crate::check::{check_schematic, finding};
use crate::nets::{PlacedPin, placed_pins};
use crate::reference::natural_cmp;
use crate::{Finding, FindingKind, Id, Label, LabelKind, Net, PinKind, Point, Project, nets};

/// The mistakes with which a netlist would not say what the circuit is: a
/// symbol that no library has, an unsupported turn, and a reference used twice
/// or without a number. Check this before writing a netlist.
pub fn netlist_errors(project: &Project) -> Vec<Finding> {
    let mut findings = erc(project);
    findings.retain(|finding| {
        matches!(
            finding.kind,
            FindingKind::MissingLibrarySymbol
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
/// - a power input on a net that no power output and no power symbol supplies.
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
    let mut findings = Vec::new();
    check_schematic(project, &mut findings);

    let schematic = &project.schematic;
    let mut symbols: Vec<_> = schematic.symbols.iter().collect();
    symbols.sort_by(|(_, a), (_, b)| natural_cmp(&a.reference, &b.reference));
    for (id, symbol) in symbols {
        if symbol.reference.is_empty() || symbol.reference.ends_with('?') {
            let kind = FindingKind::UnnumberedReference;
            findings.push(finding(kind, *id, &symbol.reference, "has no number"));
        }
    }

    let pins: HashMap<(Id, String), PlacedPin> = (placed_pins(project).into_iter())
        .map(|placed| ((placed.pin.symbol, placed.pin.number.clone()), placed))
        .collect();
    let marks: HashSet<(Id, Point)> = (schematic.no_connects.values())
        .map(|mark| (mark.sheet, mark.at))
        .collect();
    // The points of the marks that are on a pin.
    let mut used = HashSet::new();

    for net in nets(project) {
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
                findings.push(finding(kind, placed.pin.symbol, &symbol.reference, message));
            }
        } else if let [placed] = found[..]
            && marked.is_empty()
            && placed.kind != PinKind::Unconnected
        {
            let symbol = &schematic.symbols[&placed.pin.symbol];
            let message = format!("pin {} is not connected", placed.pin.number);
            let kind = FindingKind::PinNotConnected;
            findings.push(finding(kind, placed.pin.symbol, &symbol.reference, message));
        }

        check_labels(project, &net, &found, &name_of, &mut findings);
        check_drive(project, &net, &found, &name_of, &mut findings);
    }

    for (id, mark) in &schematic.no_connects {
        if !used.contains(&(mark.sheet, mark.at)) {
            let kind = FindingKind::StrayNoConnect;
            let message = "a no-connect mark is on no pin";
            findings.push(finding(kind, *id, "", message));
        }
    }
    check_reach(project, &mut findings);
    findings
}

/// Finds the names that a sheet has for itself while others share them.
fn check_reach(project: &Project, findings: &mut Vec<Finding>) {
    let labels = &project.schematic.labels;
    let global = labels.values().filter(|label| label.kind.is_global());
    let global: HashSet<&str> = global.map(|label| label.name.as_str()).collect();
    let nets = nets(project);
    let is_joined = |id: &Id| {
        let net = nets.iter().find(|net| net.labels.contains(id));
        net.is_some_and(|net| {
            let mut others = net.labels.iter().map(|other| &labels[other]);
            others.any(|other| other.kind.is_global() && other.name == labels[id].name)
        })
    };
    let mut told = HashSet::new();
    for (id, label) in labels {
        let name = label.name.as_str();
        if !label.kind.is_global()
            && global.contains(name)
            && !is_joined(id)
            && told.insert((label.sheet, name))
        {
            let message =
                format!("label {name} is only for its sheet, but another sheet has a global one");
            findings.push(finding(FindingKind::LocalAndGlobal, *id, "", message));
        }
    }
}

fn check_labels(
    project: &Project,
    net: &Net,
    pins: &[&PlacedPin],
    name_of: &dyn Fn(&PlacedPin) -> String,
    findings: &mut Vec<Finding>,
) {
    let labels: Vec<(Id, &Label)> = (net.labels.iter())
        .map(|id| (*id, &project.schematic.labels[id]))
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
    let mut names = vec![label.name.as_str()];
    for &(id, other) in &labels {
        if !names.contains(&other.name.as_str()) {
            names.push(&other.name);
            let message = format!("net {} is also named {}", net.name, other.name);
            findings.push(finding(FindingKind::NetNameConflict, id, "", message));
        }
    }
}

fn check_drive(
    project: &Project,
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
            ids: vec![first.pin.symbol, second.pin.symbol],
            message: format!("net {}: {a} and {b} both drive it", net.name),
        });
    }

    let supplied = pins.iter().any(|placed| placed.kind == PinKind::PowerOut)
        || (net.labels.iter()).any(|id| {
            let kind = project.schematic.labels[id].kind;
            matches!(kind, LabelKind::Power | LabelKind::Ground)
        });
    if let Some(taker) = pins.iter().find(|placed| placed.kind == PinKind::PowerIn)
        && !supplied
    {
        let name = name_of(taker);
        let message = format!(
            "net {}: {name} takes power, but nothing supplies it",
            net.name
        );
        let kind = FindingKind::PowerNotDriven;
        findings.push(finding(kind, taker.pin.symbol, "", message));
    }
}
