//! Copper and holes that are too near to each other.

use std::collections::BTreeMap;

use nova_core::{Point, Quantity};

use super::{Check, Fault, Rule, is_less, less};
use crate::copper::{Demand, is_same_net};
use crate::{Layers, Owner};

/// The narrowest place between two things.
struct Narrow {
    width: f64,
    at: Point,
    layers: Layers,
    wanted: Demand,
}

/// Whether a gap is less than what is wanted. Copper that touches is that in
/// any case.
fn is_near(gap: f64, wanted: &Demand) -> bool {
    gap <= 0.0 || is_less(gap, wanted.least)
}

/// The narrowest place between any two things that are too near. A drawing can
/// be made of many pieces of copper.
type Narrows = BTreeMap<(Owner, Owner), Narrow>;

fn keep_narrowest(all: &mut Narrows, between: (Owner, Owner), found: Narrow) {
    let known = all.get(&between);
    if known.is_none_or(|known| found.width < known.width) {
        all.insert(between, found);
    }
}

/// Copper that touches others or is too near to them, and copper that is too
/// near to a hole.
pub(super) fn clearance(check: &Check) -> Vec<Fault> {
    let metal = check.metal;
    let mut narrows = Narrows::new();
    for (number, one) in metal.copper.iter().enumerate() {
        for other in metal.copper_near(&one.blob.area(), metal.most_clearance()) {
            let two = &metal.copper[other];
            let layers = one.layers.common(two.layers);
            if other <= number || layers.is_empty() || check.belong_together(one, two) {
                continue;
            }
            let cases = [number, other].map(|number| metal.copper_case(number));
            let wanted = check.between(Quantity::Clearance, cases[0], cases[1], layers);
            let gap = one.blob.gap(&two.blob);
            if is_near(gap.width, &wanted) {
                let found = Narrow {
                    width: gap.width,
                    at: gap.at,
                    layers,
                    wanted,
                };
                keep_narrowest(&mut narrows, (one.owner, two.owner), found);
            }
        }
    }
    let mut faults: Vec<Fault> = (narrows.iter())
        .map(|((one, two), narrow)| {
            let names = format!("{} and {}", check.name(*one), check.name(*two));
            let (rule, message) = match narrow.width {
                ..=0.0 => (Rule::Short, format!("Touching: {names}")),
                width => {
                    let (less, by) = (less(width, narrow.wanted.least), check.by(&narrow.wanted));
                    (Rule::Clearance, format!("Too near: {names}, {less}{by}"))
                }
            };
            Fault::new(rule, message)
                .of([*one, *two])
                .at(narrow.at)
                .on(check.layer(narrow.layers))
        })
        .collect();

    let most = check.most(Quantity::HoleClearance);
    let mut near_holes = Narrows::new();
    for (own, copper) in metal.copper.iter().enumerate() {
        for number in metal.bores_near(&copper.blob.area(), most) {
            let bore = &metal.bores[number];
            let layers = copper.layers.common(bore.layers);
            let is_own = bore.is_plated && bore.net == copper.net;
            // Copper that is itself too near is enough to say.
            let is_said = narrows.contains_key(&(copper.owner, bore.owner))
                || narrows.contains_key(&(bore.owner, copper.owner));
            if layers.is_empty() || is_own || is_said || bore.owner == copper.owner {
                continue;
            }
            let (one, two) = (metal.copper_case(own), metal.bore_case(number));
            let wanted = check.between(Quantity::HoleClearance, one, two, layers);
            let gap = bore.blob.gap(&copper.blob);
            if is_near(gap.width, &wanted) {
                let found = Narrow {
                    width: gap.width,
                    at: gap.at,
                    layers,
                    wanted,
                };
                keep_narrowest(&mut near_holes, (copper.owner, bore.owner), found);
            }
        }
    }
    faults.extend(near_holes.iter().map(|((copper, bore), narrow)| {
        let names = format!("{} and {}", check.name(*copper), check.hole_name(*bore));
        let message = match narrow.width {
            ..=0.0 => format!("Touching: {names}"),
            width => {
                let (less, by) = (less(width, narrow.wanted.least), check.by(&narrow.wanted));
                format!("Too near: {names}, {less}{by}")
            }
        };
        Fault::new(Rule::HoleClearance, message)
            .of([*copper, *bore])
            .at(narrow.at)
            .on(check.layer(narrow.layers))
    }));
    faults
}

/// Holes that are too near to each other for the drill.
pub(super) fn hole_gap(check: &Check) -> Vec<Fault> {
    let (metal, bores) = (check.metal, &check.metal.bores);
    let most = check.most(Quantity::HoleGap);
    let mut faults = Vec::new();
    for (number, one) in bores.iter().enumerate() {
        for other in metal.bores_near(&one.blob.area(), most) {
            let two = &bores[other];
            let layers = one.layers.common(two.layers);
            if other <= number || layers.is_empty() {
                continue;
            }
            let cases = [number, other].map(|number| metal.bore_case(number));
            let wanted = check.between(Quantity::HoleGap, cases[0], cases[1], layers);
            let gap = one.blob.gap(&two.blob);
            if !is_near(gap.width, &wanted) {
                continue;
            }
            let (first, second) = (check.hole_name(one.owner), check.hole_name(two.owner));
            let names = format!("{first} and {second}");
            let message = match gap.width {
                _ if one.blob == two.blob => format!("In the same place: {names}"),
                ..=0.0 => format!("Overlapping: {names}"),
                width => {
                    let (less, by) = (less(width, wanted.least), check.by(&wanted));
                    format!("Too near: {names}, {less}{by}")
                }
            };
            let fault = Fault::new(Rule::HoleGap, message);
            faults.push(fault.of([one.owner, two.owner]).at(gap.at));
        }
    }
    faults
}

/// The copper of zones that is too near to anything. It is made so that it is
/// not, which is not taken for granted here.
pub(super) fn zones(check: &Check) -> Vec<Fault> {
    let (metal, fills) = (check.metal, &check.scene.fills);
    let mut faults = Vec::new();
    let mut report = |zone: Owner, other: Owner, name: String, layer, (gap, at), wanted: Demand| {
        let names = format!("{} and {name}", check.name(zone));
        let (rule, message) = match gap {
            ..=0.0 => (Rule::Short, format!("Touching: {names}")),
            gap => {
                let (less, by) = (less(gap, wanted.least), check.by(&wanted));
                (Rule::Clearance, format!("Too near: {names}, {less}{by}"))
            }
        };
        let fault = Fault::new(rule, message).of([zone, other]);
        faults.push(fault.at(at).on(Some(layer)));
    };
    for (number, fill) in fills.iter().enumerate() {
        let (layer, own) = (metal.layer_number(fill.layer), Owner::Zone(fill.zone));
        let (case, on) = (
            metal.zone_case(fill.zone),
            Layers::only(check.board, fill.layer),
        );
        let Some(area) = fill.coast.area() else {
            continue;
        };
        let most = metal.most_clearance();
        for number in metal.copper_near(&area, most) {
            let copper = &metal.copper[number];
            if !copper.layers.has(layer) || is_same_net(fill.net, copper.net) {
                continue;
            }
            let two = metal.copper_case(number);
            let wanted = check.between(Quantity::Clearance, case, two, on);
            let gap = fill.coast.gap(&copper.blob, wanted.least);
            if is_near(gap, &wanted) {
                let place = (gap, copper.blob.middle());
                let name = check.name(copper.owner);
                report(own, copper.owner, name, fill.layer, place, wanted);
            }
        }
        for number in metal.bores_near(&area, check.most(Quantity::HoleClearance)) {
            let bore = &metal.bores[number];
            if !bore.layers.has(layer) || is_same_net(fill.net, bore.net) {
                continue;
            }
            let two = metal.bore_case(number);
            let wanted = check.between(Quantity::HoleClearance, case, two, on);
            let gap = fill.coast.gap(&bore.blob, wanted.least);
            if is_near(gap, &wanted) {
                let place = (gap, bore.blob.middle());
                let name = check.hole_name(bore.owner);
                report(own, bore.owner, name, fill.layer, place, wanted);
            }
        }
        let after = fills[number + 1..].iter();
        let same = after.take_while(|other| other.layer == fill.layer);
        for other in same.filter(|other| !is_same_net(fill.net, other.net)) {
            let two = metal.zone_case(other.zone);
            let wanted = check.between(Quantity::Clearance, case, two, on);
            if let Some((gap, at)) = fill.coast.narrowest(&other.coast, wanted.least)
                && is_near(gap, &wanted)
            {
                let zone = Owner::Zone(other.zone);
                let name = check.name(zone);
                report(own, zone, name, fill.layer, (gap, at), wanted);
            }
        }
    }
    faults
}
