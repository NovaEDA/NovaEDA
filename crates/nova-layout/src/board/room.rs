//! Whether there is room for new copper.

use nova_core::units::format_mm;
use nova_core::{Barred, Board, Kind, Project, Quantity};

use super::Scene;
use super::walk::{Hurdle, corners_around};
use crate::check::SLACK;
use crate::copper::{Case, edge_lines, near};
use crate::shape::Tree;
use crate::{Blob, Layers, Owner};

/// What copper stays away from that is not copper itself.
#[derive(Debug, Default)]
pub(super) struct Bounds {
    edges: Vec<Blob>,
    edge_tree: Tree,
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
        let edges: Vec<Blob> = edges.map(|(_, line)| line).collect();
        Bounds {
            edge_tree: Tree::new(&edges.iter().map(Blob::area).collect::<Vec<_>>()),
            edges,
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

/// Something that is in the way of planned copper.
#[derive(Debug, Clone, Copy)]
pub(super) struct Blocker<'b> {
    what: What,
    /// Its form.
    pub blob: &'b Blob,
    gap: f64,
    wanted: i64,
    /// How far the middle of what is planned has to be from that form.
    pub away: i64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum What {
    Of(Owner),
    Edge,
    Keepout,
}

impl Blocker<'_> {
    /// The pieces of it that are in the way, and the corners around each. One
    /// that is hollow has a piece on every side.
    pub(super) fn hurdles(&self, planned: &Planned) -> impl Iterator<Item = (Blob, Hurdle)> {
        let pieces = match self.blob.is_convex() {
            true => vec![self.blob.clone()],
            false => {
                let sides = self.blob.sides();
                let sides = sides.map(|(from, to)| Blob {
                    core: vec![from, to],
                    radius: self.blob.radius,
                });
                let away = (self.away - planned.blob.radius) as f64;
                sides
                    .filter(|side| side.gap(&planned.blob).width < away)
                    .collect()
            }
        };
        let away = self.away;
        pieces.into_iter().map(move |piece| {
            let corners = corners_around(&piece, away);
            (piece, corners)
        })
    }

    /// What is said about it.
    fn message(&self, project: &Project) -> String {
        let what = match self.what {
            What::Of(owner) => owner.name(project),
            What::Edge => "the edge".to_string(),
            What::Keepout => return "In a keepout".to_string(),
        };
        too_near(&what, self.gap, self.wanted)
    }
}

/// The board that copper is planned for.
#[derive(Debug, Clone, Copy)]
pub(super) struct Ground<'b> {
    scene: &'b Scene,
}

impl<'b> Ground<'b> {
    pub(super) fn new(scene: &'b Scene) -> Self {
        Ground { scene }
    }

    /// Everything that is in the way of planned copper.
    pub(super) fn blockers(&self, planned: &Planned) -> Vec<Blocker<'b>> {
        let mut found = Vec::new();
        let mut check = |what: What, blob: &'b Blob, own: &Blob, wanted: i64| {
            let gap = blob.gap(own).width;
            if is_near(gap, wanted) {
                found.push(Blocker {
                    what,
                    blob,
                    gap,
                    wanted,
                    away: wanted.saturating_add(own.radius),
                });
            }
        };
        let Planned { blob, net, .. } = planned;
        let metal = &self.scene.metal;
        let demands = metal.demands();
        let case = self.scene.case(planned);
        for number in metal.copper_by(blob, metal.most_clearance()) {
            let other = &metal.copper[number];
            let layers = other.layers.common(planned.layers);
            if other.net == *net || layers.is_empty() {
                continue;
            }
            let two = metal.copper_case(number);
            let wanted = demands.between(Quantity::Clearance, &case, two, layers);
            check(What::Of(other.owner), &other.blob, blob, wanted.least);
        }
        let mut holes = |quantity: Quantity, own: &Blob, is_connected: bool| {
            for number in metal.bores_by(own, demands.most(quantity)) {
                let bore = &metal.bores[number];
                let layers = bore.layers.common(planned.layers);
                let is_own = is_connected && bore.is_plated && bore.net == *net;
                if is_own || layers.is_empty() {
                    continue;
                }
                let wanted = demands.between(quantity, &case, metal.bore_case(number), layers);
                check(What::Of(bore.owner), &bore.blob, own, wanted.least);
            }
        };
        holes(Quantity::HoleClearance, blob, true);
        if let Some(drill) = &planned.drill {
            holes(Quantity::HoleGap, drill, false);
        }
        let bounds = &self.scene.bounds;
        let wanted = demands.of(Quantity::EdgeClearance, &case, planned.layers);
        for number in near(&bounds.edge_tree, blob, wanted.least) {
            check(What::Edge, &bounds.edges[number], blob, wanted.least);
        }
        for keepout in &bounds.keepouts {
            let is_for = keepout.barred.contains(&planned.kind)
                && !keepout.layers.common(planned.layers).is_empty();
            let gap = match is_for {
                true => keepout.area.gap(blob).width,
                false => continue,
            };
            if gap < 0.0 {
                found.push(Blocker {
                    what: What::Keepout,
                    blob: &keepout.area,
                    gap,
                    wanted: 0,
                    away: blob.radius,
                });
            }
        }
        found
    }

    /// Why planned copper cannot be on the board, if it cannot.
    pub(super) fn clash(&self, project: &Project, planned: &Planned) -> Option<String> {
        let found = self.blockers(planned);
        let first = found.first()?;
        // Of the edge it is the nearest place.
        let same = found.iter().filter(|other| other.what == first.what);
        let nearest = same.min_by(|a, b| a.gap.total_cmp(&b.gap));
        nearest.map(|blocker| blocker.message(project))
    }
}

impl Scene {
    /// Why planned copper cannot be on the board, if it cannot.
    pub(super) fn clash(&self, project: &Project, planned: &Planned) -> Option<String> {
        Ground::new(self).clash(project, planned)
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
        is_near(gap, wanted.least).then(|| too_near("another via", gap, wanted.least))
    }
}

/// Whether a gap is less than what is wanted, or not there at all.
fn is_near(gap: f64, wanted: i64) -> bool {
    gap <= 0.0 || gap + SLACK < wanted as f64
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
