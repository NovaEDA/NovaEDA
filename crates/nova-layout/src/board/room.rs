//! Whether there is room for new copper.

use nova_core::units::format_mm;
use nova_core::{Barred, Board, Limits, Project};

use super::Scene;
use crate::copper::edge_lines;
use crate::{Blob, Layers, Owner};

/// How much less than what is asked for is still enough, in nanometers. Places
/// are rounded, here and in the files of others.
pub(crate) const SLACK: f64 = 500.0;

/// What copper stays away from that is not copper itself.
#[derive(Debug, Default)]
pub(super) struct Bounds {
    edges: Vec<Blob>,
    keepouts: Vec<Barrier>,
    limits: Limits,
}

/// An area that something has to stay out of.
#[derive(Debug)]
struct Barrier {
    area: Blob,
    layers: Layers,
    barred: Vec<Barred>,
}

impl Bounds {
    pub(super) fn new(board: &Board) -> Self {
        let keepouts = board.keepouts.values().map(|keepout| Barrier {
            area: Blob::polygon(keepout.contour.points()),
            layers: Layers::of(board, &keepout.layers),
            barred: keepout.barred.iter().copied().collect(),
        });
        let edges = edge_lines(board).into_iter();
        Bounds {
            edges: edges.map(|(_, line)| line).collect(),
            keepouts: keepouts.collect(),
            limits: board.rules.limits,
        }
    }
}

/// Copper that is not on the board yet.
#[derive(Debug, Clone)]
pub(super) struct Planned {
    /// What it is.
    pub kind: Barred,
    /// Its form.
    pub blob: Blob,
    /// The hole in it, if it has one.
    pub drill: Option<Blob>,
    /// The layers that it is to be on.
    pub layers: Layers,
    /// Its net.
    pub net: Option<u32>,
}

impl Scene {
    /// Why planned copper cannot be on the board, if it cannot.
    pub(super) fn clash(&self, project: &Project, planned: &Planned) -> Option<String> {
        let near = |owner: Owner, gap: f64, wanted: i64| {
            (gap + SLACK < wanted as f64).then(|| too_near(&owner.name(project), gap, wanted))
        };
        let Planned { blob, net, .. } = planned;
        let (metal, limits) = (&self.metal, &self.bounds.limits);
        let copper = metal.copper_near(&blob.area(), metal.most_clearance());
        let mut copper = copper.into_iter().map(|number| &metal.copper[number]);
        let found = copper.find_map(|other| {
            if other.net == *net || other.layers.common(planned.layers).is_empty() {
                return None;
            }
            let wanted = metal.clearance(other.net, *net);
            near(other.owner, other.blob.gap(blob).width, wanted)
        });
        if found.is_some() {
            return found;
        }
        let bores = metal.bores_near(&blob.area(), limits.hole_clearance);
        let mut bores = bores.into_iter().map(|number| &metal.bores[number]);
        let found = bores.find_map(|bore| {
            let is_own = bore.is_plated && bore.net == *net;
            if is_own || bore.layers.common(planned.layers).is_empty() {
                return None;
            }
            let gap = bore.blob.gap(blob).width;
            near(bore.owner, gap, limits.hole_clearance)
        });
        if found.is_some() {
            return found;
        }
        if let Some(drill) = &planned.drill {
            let bores = metal.bores_near(&drill.area(), limits.hole_gap);
            let mut bores = bores.into_iter().map(|number| &metal.bores[number]);
            let found = bores
                .find_map(|bore| near(bore.owner, bore.blob.gap(drill).width, limits.hole_gap));
            if found.is_some() {
                return found;
            }
        }
        let gaps = self.bounds.edges.iter().map(|edge| edge.gap(blob).width);
        let gap = gaps.fold(f64::INFINITY, f64::min);
        if gap + SLACK < limits.edge_clearance as f64 {
            return Some(too_near("the edge", gap, limits.edge_clearance));
        }
        let mut keepouts = self.bounds.keepouts.iter();
        let is_barred = keepouts.any(|keepout| {
            keepout.barred.contains(&planned.kind)
                && !keepout.layers.common(planned.layers).is_empty()
                && keepout.area.gap(blob).width < 0.0
        });
        is_barred.then(|| "In a keepout".to_string())
    }

    /// Why two holes cannot be this near to each other, if they cannot.
    pub(super) fn holes_clash(&self, drill: &Blob, other: &Blob) -> Option<String> {
        let (gap, wanted) = (drill.gap(other).width, self.bounds.limits.hole_gap);
        (gap + SLACK < wanted as f64).then(|| too_near("another via", gap, wanted))
    }
}

/// Such as `Only 0.1mm from R1.2, which takes 0.2mm`.
fn too_near(what: &str, gap: f64, wanted: i64) -> String {
    match gap.round() as i64 {
        ..=0 => format!("On {what}"),
        gap => format!(
            "Only {} from {what}, which takes {}",
            format_mm(gap),
            format_mm(wanted)
        ),
    }
}
