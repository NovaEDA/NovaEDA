//! What is not connected, or leads nowhere.

use nova_core::{Joint, Point};

use super::{Check, Fault, Rule, SLACK};
use crate::copper::{is_same_net, spokes_of};
use crate::shape::common;
use crate::{Blob, Owner};

/// Copper of one net that nothing connects.
pub(super) fn open(check: &Check) -> Vec<Fault> {
    let air = check.scene.air.iter();
    air.map(|air| {
        let (one, two) = (check.name(air.from_owner), check.name(air.to_owner));
        let message = format!("Not connected: {one} and {two}");
        let middle = Blob::line(air.from, air.to, 0).middle();
        let fault = Fault::new(Rule::Open, message).at(middle);
        fault.of([air.from_owner, air.to_owner])
    })
    .collect()
}

impl Check<'_> {
    /// Whether copper on a layer is met by any other than that of its owner.
    /// What it is of another net is a fault of its own.
    fn is_met(&self, blob: &Blob, layer: usize, owner: Owner, net: Option<u32>) -> bool {
        let near = self.metal.copper_near(&blob.area(), 0).into_iter();
        let mut near = near.map(|number| &self.metal.copper[number]);
        near.any(|copper| {
            copper.owner != owner && copper.layers.has(layer) && copper.blob.gap(blob).width <= 0.0
        }) || self.is_filled(blob, layer, net)
    }

    /// Whether the copper of a zone of the net touches a blob.
    fn is_filled(&self, blob: &Blob, layer: usize, net: Option<u32>) -> bool {
        let fills = self.scene.fills.iter();
        let mut fills = fills.filter(|fill| {
            is_same_net(fill.net, net) && self.metal.layer_number(fill.layer) == layer
        });
        fills.any(|fill| !fill.coast.touched(blob).is_empty())
    }
}

/// Tracks with an end that nothing is at.
pub(super) fn tracks(check: &Check) -> Vec<Fault> {
    let metal = check.metal;
    let mut faults = Vec::new();
    for (id, track) in &check.board.tracks {
        let (owner, layer) = (Owner::Track(*id), metal.layer_number(track.layer));
        let net = track.net.as_deref().and_then(|net| metal.net(net));
        let is_met = |blob: &Blob| check.is_met(blob, layer, owner, net);
        let is_loose = |at: &Point| !is_met(&Blob::dot(*at, track.width / 2));
        let mut ends = vec![track.from, track.to];
        ends.dedup();
        ends.retain(is_loose);
        let line = Blob::line(track.from, track.to, track.width);
        let name = check.name(owner);
        let fault = |message, at| {
            let fault = Fault::new(Rule::LooseEnd, message).of([owner]);
            fault.at(at).on(Some(track.layer))
        };
        if ends.len() == 2 && !is_met(&line) {
            let message = format!("Connected to nothing: {name}");
            faults.push(fault(message, line.middle()));
            continue;
        }
        let ends = ends.into_iter();
        faults.extend(ends.map(|at| fault(format!("Goes nowhere: an end of {name}"), at)));
    }
    faults
}

/// Vias that something is connected to on one layer only, or on none.
pub(super) fn vias(check: &Check) -> Vec<Fault> {
    let metal = check.metal;
    let mut faults = Vec::new();
    let vias = metal.copper.iter();
    for via in vias.filter(|copper| matches!(copper.owner, Owner::Via(_))) {
        let layers = (0..usize::from(check.board.layers)).filter(|layer| via.layers.has(*layer));
        let met = layers.filter(|layer| check.is_met(&via.blob, *layer, via.owner, via.net));
        let what = match met.take(2).count() {
            0 => "Connected to nothing",
            1 => "Leads to no other layer",
            _ => continue,
        };
        let message = format!("{what}: {}", check.name(via.owner));
        let fault = Fault::new(Rule::LooseVia, message).of([via.owner]);
        faults.push(fault.at(via.blob.middle()));
    }
    faults
}

/// Zones that nothing is filled with, and those of which it is not said which
/// one comes first.
pub(super) fn zones(check: &Check) -> Vec<Fault> {
    let board = check.board;
    let mut faults = Vec::new();
    let areas: Vec<_> = (board.zones.iter())
        .map(|(id, zone)| (Owner::Zone(*id), zone, Blob::polygon(zone.contour.points())))
        .collect();
    for (number, (owner, zone, area)) in areas.iter().enumerate() {
        let mut fills = check.scene.fills.iter();
        if !fills.any(|fill| fill.zone == owner.id() && !fill.islands.is_empty()) {
            let message = format!("Without copper: {}", check.name(*owner));
            let fault = Fault::new(Rule::EmptyZone, message).of([*owner]);
            faults.push(fault.at(area.middle()).on(zone.layers.first().copied()));
        }
        for (other, beside, taken) in &areas[number + 1..] {
            let mut layers = zone.layers.intersection(&beside.layers);
            let Some(layer) = layers.next() else {
                continue;
            };
            let is_said = zone.rank != beside.rank;
            let is_one = zone.net.is_some() && zone.net == beside.net;
            if is_said || is_one {
                continue;
            }
            if let Some(at) = common(area, taken, SLACK) {
                let (one, two) = (check.name(*owner), check.name(*other));
                let message = format!("Of the same rank: {one} and {two}");
                let fault = Fault::new(Rule::ZoneRank, message).of([*owner, *other]);
                faults.push(fault.at(at).on(Some(*layer)));
            }
        }
    }
    faults
}

/// Pads that hang on a single spoke of a zone and on nothing else.
pub(super) fn spokes(check: &Check) -> Vec<Fault> {
    let (board, metal) = (check.board, check.metal);
    let mut faults = Vec::new();
    for (number, count) in spokes_of(check.project, metal, &check.scene.fills) {
        let land = &metal.copper[number];
        if count != 1 {
            continue;
        }
        let near = metal.copper_near(&land.blob.area(), 0).into_iter();
        let mut near = near.map(|number| &metal.copper[number]);
        let is_met = near.any(|copper| {
            copper.owner != land.owner
                && !copper.layers.common(land.layers).is_empty()
                && copper.blob.gap(&land.blob).width <= 0.0
        });
        let mut fills = check.scene.fills.iter();
        let is_in_solid = fills.any(|fill| {
            let is_solid = board.zones[&fill.zone].joint == Joint::Solid;
            is_solid
                && is_same_net(fill.net, land.net)
                && land.layers.has(metal.layer_number(fill.layer))
                && !fill.coast.touched(&land.blob).is_empty()
        });
        if !is_met && !is_in_solid {
            let message = format!("Only one spoke: {}", check.name(land.owner));
            let fault = Fault::new(Rule::Spokes, message).of([land.owner]);
            faults.push(fault.at(land.blob.middle()).on(check.layer(land.layers)));
        }
    }
    faults
}
