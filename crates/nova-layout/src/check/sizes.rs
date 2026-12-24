//! Copper and holes that are too small to be made, or not as a rule wants
//! them.

use nova_core::{InkShape, NetClass, Quantity, Sizes};

use super::{Check, Fault, Rule, is_less, is_more, less, more};
use crate::copper::Demand;
use crate::{Layers, Owner};

/// Tracks, drawings and zones that are too narrow or too wide, and vias that
/// are too small or too large.
pub(super) fn copper(check: &Check) -> Vec<Fault> {
    let (board, metal) = (check.board, check.metal);
    let mut faults = Vec::new();
    // A drawing is made of many pieces, which are all as wide.
    let mut last = None;
    for (number, copper) in metal.copper.iter().enumerate() {
        let (owner, case) = (copper.owner, metal.copper_case(number));
        if last.replace(owner) == Some(owner) {
            continue;
        }
        let (rule, quantity, size, at) = match owner {
            Owner::Track(id) => {
                let width = board.tracks[&id].width;
                (
                    Rule::Width,
                    Quantity::Width,
                    width,
                    Some(copper.blob.middle()),
                )
            }
            Owner::Drawing(id) => {
                let ink = &board.drawings[&id].ink;
                if ink.shape.is_filled() || matches!(ink.shape, InkShape::Text(_)) {
                    continue;
                }
                (Rule::Width, Quantity::Width, ink.width, None)
            }
            Owner::Via(id) => {
                let via = &board.vias[&id];
                (Rule::ViaSize, Quantity::Via, via.size, Some(via.at))
            }
            _ => continue,
        };
        let layer = match rule {
            Rule::Width => check.layer(copper.layers),
            _ => None,
        };
        let wanted = check.of(quantity, case, copper.layers);
        let fault = size_fault(check, (rule, owner), size as f64, &wanted);
        faults.extend(fault.map(|fault| Fault { at, layer, ..fault }));
    }
    // The least width of a zone is a width, but not a most.
    for (id, zone) in &board.zones {
        let layers = Layers::of(board, &zone.layers);
        let wanted = Demand {
            most: None,
            ..check.of(Quantity::Width, metal.zone_case(*id), layers)
        };
        let owner = Owner::Zone(*id);
        let fault = size_fault(check, (Rule::Width, owner), zone.width as f64, &wanted);
        faults.extend(fault.map(|fault| fault.on(zone.layers.first().copied())));
    }
    faults
}

/// What is wrong with a size, if something is.
fn size_fault(
    check: &Check,
    (rule, owner): (Rule, Owner),
    size: f64,
    wanted: &Demand,
) -> Option<Fault> {
    let name = match rule {
        Rule::Drill => check.hole_name(owner),
        _ => check.name(owner),
    };
    let [small, large] = match rule {
        Rule::Width => ["narrow", "wide"],
        _ => ["small", "large"],
    };
    let by = check.by(wanted);
    let message = if is_less(size, wanted.least) {
        format!("Too {small}: {name}, {}{by}", less(size, wanted.least))
    } else if is_more(size, wanted) {
        format!("Too {large}: {name}, {}{by}", more(size, wanted.most?))
    } else {
        return None;
    };
    Some(Fault::new(rule, message).of([owner]))
}

/// Holes that are too small or too large, or that have too little copper
/// around them.
pub(super) fn holes(check: &Check) -> Vec<Fault> {
    let metal = check.metal;
    let mut faults = Vec::new();
    for (number, bore) in metal.bores.iter().enumerate() {
        let (width, at) = (2.0 * bore.blob.radius as f64, bore.blob.middle());
        let of = |quantity| check.of(quantity, metal.bore_case(number), bore.layers);
        let wanted = of(Quantity::Drill);
        let fault = size_fault(check, (Rule::Drill, bore.owner), width, &wanted);
        faults.extend(fault.map(|fault| fault.at(at)));
        if !bore.is_plated {
            continue;
        }
        let copper = metal.copper_near(&bore.blob.area(), 0).into_iter();
        let mut copper = copper.map(|number| &metal.copper[number]);
        let Some(around) = copper.find(|copper| copper.owner == bore.owner) else {
            continue;
        };
        let (ring, wanted) = (around.blob.margin(&bore.blob), of(Quantity::Ring));
        if is_less(ring, wanted.least) {
            let name = check.hole_name(bore.owner);
            let (less, by) = (less(ring, wanted.least), check.by(&wanted));
            let message = format!("Too narrow: the copper around {name}, {less}{by}");
            faults.push(Fault::new(Rule::Ring, message).of([bore.owner]).at(at));
        }
    }
    faults
}

/// Rules for nets that go below what the board can be made with.
pub(super) fn limits(check: &Check) -> Vec<Fault> {
    let rules = &check.board.rules;
    let limits = check.limits;
    let mut faults = Vec::new();
    let mut look = |sizes: &Sizes, class: Option<&NetClass>| {
        let of_class = class.map_or(String::new(), |class| {
            format!(" of the class {}", class.name)
        });
        for (what, is, least) in [
            ("the clearance", sizes.clearance, limits.clearance),
            ("the width of tracks", sizes.width, limits.width),
            ("the size of vias", sizes.via, limits.via),
            ("the holes of vias", sizes.drill, limits.drill),
            (
                "the copper around the vias",
                (sizes.via - sizes.drill) / 2,
                limits.ring,
            ),
        ] {
            if is_less(is as f64, least) {
                let less = less(is as f64, least);
                let message = format!("Below the limits: {what}{of_class}, {less}");
                faults.push(Fault::new(Rule::Limits, message));
            }
        }
    };
    look(&rules.defaults, None);
    for class in &rules.classes {
        look(&class.sizes, Some(class));
    }
    faults
}
