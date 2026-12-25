//! Copper and holes that are too small to be made.

use nova_core::{InkShape, NetClass, Plane, Sizes};

use super::{Check, Fault, Rule, SLACK, is_less, less};
use crate::Owner;

/// Tracks, drawings and zones that are too narrow, and vias that are too
/// small.
pub(super) fn copper(check: &Check) -> Vec<Fault> {
    let (board, limits) = (check.board, check.limits);
    let mut faults = Vec::new();
    let mut narrow = |owner: Owner, width: i64, at, layer| {
        if is_less(width as f64, limits.width) {
            let less = less(width as f64, limits.width);
            let message = format!("Too narrow: {}, {less}", check.name(owner));
            let fault = Fault::new(Rule::Width, message).of([owner]);
            faults.push(Fault { at, ..fault }.on(layer));
        }
    };
    for (id, track) in &board.tracks {
        let middle = crate::Blob::line(track.from, track.to, 0).middle();
        let layer = Some(track.layer);
        narrow(Owner::Track(*id), track.width, Some(middle), layer);
    }
    for (id, drawing) in &board.drawings {
        let Plane::Copper(layer) = drawing.plane else {
            continue;
        };
        let ink = &drawing.ink;
        let is_line = !ink.shape.is_filled() && !matches!(ink.shape, InkShape::Text(_));
        if is_line {
            narrow(Owner::Drawing(*id), ink.width, None, Some(layer));
        }
    }
    for (id, zone) in &board.zones {
        let layer = zone.layers.first().copied();
        narrow(Owner::Zone(*id), zone.width, None, layer);
    }
    for (id, via) in &board.vias {
        if is_less(via.size as f64, limits.via) {
            let owner = Owner::Via(*id);
            let less = less(via.size as f64, limits.via);
            let message = format!("Too small: {}, {less}", check.name(owner));
            faults.push(Fault::new(Rule::ViaSize, message).of([owner]).at(via.at));
        }
    }
    faults
}

/// Holes that are too small, or that have too little copper around them.
pub(super) fn holes(check: &Check) -> Vec<Fault> {
    let (metal, limits) = (check.metal, check.limits);
    let mut faults = Vec::new();
    for bore in &metal.bores {
        let (width, at) = (2.0 * bore.blob.radius as f64, bore.blob.middle());
        let name = check.hole_name(bore.owner);
        if is_less(width, limits.drill) {
            let message = format!("Too small: {name}, {}", less(width, limits.drill));
            faults.push(Fault::new(Rule::Drill, message).of([bore.owner]).at(at));
        }
        if !bore.is_plated {
            continue;
        }
        let copper = metal.copper_near(&bore.blob.area(), 0).into_iter();
        let mut copper = copper.map(|number| &metal.copper[number]);
        let Some(around) = copper.find(|copper| copper.owner == bore.owner) else {
            continue;
        };
        let ring = around.blob.margin(&bore.blob);
        if ring + SLACK < limits.ring as f64 {
            let less = less(ring, limits.ring);
            let message = format!("Too narrow: the copper around {name}, {less}");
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
