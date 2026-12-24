//! Parts that are where they cannot be, and those that are not as the
//! schematic says.

use nova_core::{Barred, FindingKind, Layer, Side, check_board};

use super::{Check, Fault, Rule, SLACK};
use crate::shape::{Tree, common};
use crate::{Blob, BoardItem, Layers, Owner, Place, UpdateOptions, update_board};

/// What is in an area that it has to stay out of.
pub(super) fn keepouts(check: &Check) -> Vec<Fault> {
    let (board, metal) = (check.board, check.metal);
    let mut faults = Vec::new();
    for (id, keepout) in &board.keepouts {
        let area = Blob::polygon(keepout.contour.points());
        let layers = Layers::of(board, &keepout.layers);
        let mut report = |item: BoardItem, name: String, layers: Layers, blob: &Blob| {
            if layers.is_empty() {
                return;
            }
            if let Some(at) = common(blob, &area, SLACK) {
                let message = format!("In a keepout: {name}");
                let mut fault = Fault::new(Rule::Keepout, message).at(at);
                fault.items = vec![item, BoardItem::Object(*id)];
                faults.push(fault.on(check.layer(layers)));
            }
        };
        for number in metal.copper_near(&area.area(), 0) {
            let copper = &metal.copper[number];
            let kind = match copper.owner {
                Owner::Track(_) => Barred::Tracks,
                Owner::Via(_) => Barred::Vias,
                Owner::Land(..) => Barred::Lands,
                _ => continue,
            };
            if keepout.barred.contains(&kind) {
                let item = BoardItem::Object(copper.owner.id());
                let layers = copper.layers.common(layers);
                report(item, check.name(copper.owner), layers, &copper.blob);
            }
        }
        if keepout.barred.contains(&Barred::Parts) {
            for (item, body) in check.scene.bodies() {
                let BoardItem::Object(part) = item else {
                    continue;
                };
                let part = &board.parts[part];
                let own = Layers::only(board, Layer::from(part.side));
                report(*item, part.reference.clone(), own.common(layers), body);
            }
        }
    }
    faults
}

/// Parts that take the place of others, and pins that come out in the place of
/// a part on the other side.
pub(super) fn courtyards(check: &Check) -> Vec<Fault> {
    // Only what a footprint says to be its area counts.
    let mut taken: Vec<(Owner, &str, Side, Blob)> = Vec::new();
    for (id, part) in &check.board.parts {
        let footprint = check.footprints.get(id);
        if let Some(area) = footprint.and_then(|footprint| footprint.keepout.as_ref()) {
            let place = Place::from(part);
            let points = area.points().into_iter().map(|point| place.point(point));
            let area = Blob::polygon(points.collect());
            // Of parts, only which one it is matters here.
            taken.push((Owner::Land(*id, 0), &part.reference, part.side, area));
        }
    }
    let areas: Vec<_> = taken.iter().map(|(.., area)| area.area()).collect();
    let tree = Tree::new(&areas);
    let mut faults = Vec::new();
    for (number, (owner, name, side, area)) in taken.iter().enumerate() {
        let mut near = Vec::new();
        tree.near(&areas[number], |other| near.push(other));
        near.sort_unstable();
        for other in near.into_iter().filter(|other| *other > number) {
            let (beside, second, other_side, other) = &taken[other];
            if side == other_side
                && let Some(at) = common(area, other, SLACK)
            {
                let message = format!("Overlapping: {name} and {second}");
                let fault = Fault::new(Rule::Courtyard, message).of([*owner, *beside]);
                faults.push(fault.at(at).on(Some(Layer::from(*side))));
            }
        }
        for number in check.metal.bores_near(&areas[number], 0) {
            let bore = &check.metal.bores[number];
            let part = check.board.parts.get(&bore.owner.id());
            // What is on the same side overlaps itself.
            let is_below = part.is_some_and(|part| part.side != *side);
            if is_below && let Some(at) = common(&bore.blob, area, SLACK) {
                let hole = check.hole_name(bore.owner);
                let message = format!("In the place of {name}: {hole}");
                let fault = Fault::new(Rule::PinBelow, message).of([*owner, bore.owner]);
                faults.push(fault.at(at).on(Some(Layer::from(*side))));
            }
        }
    }
    faults
}

/// What the board says that cannot be, and what is not as in the schematic.
pub(super) fn design(check: &Check) -> Vec<Fault> {
    let mut faults = Vec::new();
    for finding in check_board(check.project) {
        // What has no width is too narrow, and a part without a symbol is not
        // as in the schematic.
        let is_said = matches!(
            finding.kind,
            FindingKind::NonPositiveWidth | FindingKind::MissingSymbol
        );
        if !is_said {
            faults.push(Fault {
                items: finding.ids.into_iter().map(BoardItem::Object).collect(),
                ..Fault::new(Rule::Design(finding.kind), finding.message)
            });
        }
    }
    let options = UpdateOptions {
        removes: true,
        ..UpdateOptions::default()
    };
    let update = update_board(check.project, options);
    for change in update.changes {
        let message = format!("Not as in the schematic: {}", change.what);
        faults.push(Fault {
            items: (change.part.into_iter()).map(BoardItem::Object).collect(),
            ..Fault::new(Rule::Schematic, message)
        });
    }
    for problem in update.problems {
        if !faults.iter().any(|fault| fault.message == problem) {
            faults.push(Fault::new(Rule::Schematic, problem));
        }
    }
    faults
}
