//! Whether there is room for new copper.

use nova_core::units::format_mm;
use nova_core::{Barred, Board, Kind, Project, Quantity};

use super::Scene;
use crate::check::SLACK;
use crate::copper::{Case, Demand, edge_lines};
use crate::{Blob, Layers, Owner};

/// What copper stays away from that is not copper itself.
#[derive(Debug, Default)]
pub(super) struct Bounds {
    edges: Vec<Blob>,
    keepouts: Vec<Barrier>,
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
        let near = |owner: Owner, gap: f64, wanted: Demand| {
            is_near(gap, wanted).then(|| too_near(&owner.name(project), gap, wanted.least))
        };
        let Planned { blob, net, .. } = planned;
        let metal = &self.metal;
        let demands = metal.demands();
        let case = self.case(planned);
        let copper = metal.copper_near(&blob.area(), metal.most_clearance());
        let found = copper.into_iter().find_map(|number| {
            let other = &metal.copper[number];
            let layers = other.layers.common(planned.layers);
            if other.net == *net || layers.is_empty() {
                return None;
            }
            let two = metal.copper_case(number);
            let wanted = demands.between(Quantity::Clearance, &case, two, layers);
            near(other.owner, other.blob.gap(blob).width, wanted)
        });
        if found.is_some() {
            return found;
        }
        let quantity = Quantity::HoleClearance;
        let bores = metal.bores_near(&blob.area(), demands.most(quantity));
        let found = bores.into_iter().find_map(|number| {
            let bore = &metal.bores[number];
            let layers = bore.layers.common(planned.layers);
            let is_own = bore.is_plated && bore.net == *net;
            if is_own || layers.is_empty() {
                return None;
            }
            let wanted = demands.between(quantity, &case, metal.bore_case(number), layers);
            near(bore.owner, bore.blob.gap(blob).width, wanted)
        });
        if found.is_some() {
            return found;
        }
        if let Some(drill) = &planned.drill {
            let quantity = Quantity::HoleGap;
            let bores = metal.bores_near(&drill.area(), demands.most(quantity));
            let found = bores.into_iter().find_map(|number| {
                let bore = &metal.bores[number];
                let layers = bore.layers.common(planned.layers);
                let wanted = demands.between(quantity, &case, metal.bore_case(number), layers);
                near(bore.owner, bore.blob.gap(drill).width, wanted)
            });
            if found.is_some() {
                return found;
            }
        }
        let gaps = self.bounds.edges.iter().map(|edge| edge.gap(blob).width);
        let gap = gaps.fold(f64::INFINITY, f64::min);
        let wanted = demands.of(Quantity::EdgeClearance, &case, planned.layers);
        if is_near(gap, wanted) {
            return Some(too_near("the edge", gap, wanted.least));
        }
        let mut keepouts = self.bounds.keepouts.iter();
        let is_barred = keepouts.any(|keepout| {
            keepout.barred.contains(&planned.kind)
                && !keepout.layers.common(planned.layers).is_empty()
                && keepout.area.gap(blob).width < 0.0
        });
        is_barred.then(|| "In a keepout".to_string())
    }

    /// What the rules ask about copper that is planned.
    fn case(&self, planned: &Planned) -> Case {
        let kind = match planned.kind {
            Barred::Vias => Kind::Via,
            _ => Kind::Track,
        };
        let net = planned.net.map(|net| &*self.metal.nets[net as usize]);
        let form = std::slice::from_ref(&planned.blob);
        let demands = self.metal.demands();
        demands.case_of(kind, net, form, planned.layers)
    }

    /// Why the holes of two planned vias cannot be this near to each other, if
    /// they cannot.
    pub(super) fn holes_clash(&self, one: &Planned, two: &Planned) -> Option<String> {
        let gap = one.drill.as_ref()?.gap(two.drill.as_ref()?).width;
        let layers = one.layers.common(two.layers);
        let (case, other) = (self.case(one), self.case(two));
        let demands = self.metal.demands();
        let wanted = demands.between(Quantity::HoleGap, &case, &other, layers);
        is_near(gap, wanted).then(|| too_near("another via", gap, wanted.least))
    }
}

/// Whether a gap is less than what is wanted, or not there at all.
fn is_near(gap: f64, wanted: Demand) -> bool {
    gap <= 0.0 || gap + SLACK < wanted.least as f64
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
