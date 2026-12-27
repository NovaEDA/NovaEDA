//! Whether there is room for new copper.

use std::collections::{BTreeMap, BTreeSet};

use nova_core::units::format_mm;
use nova_core::{Area, Barred, Board, Id, Kind, Project, Quantity, Track, Via};

use super::Scene;
use super::walk::{Hurdle, corners_around};
use crate::check::SLACK;
use crate::copper::{Case, edge_lines, near};
use crate::shape::{Tree, grown, touches};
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

impl Planned {
    /// What has to stay away from holes and by which rule: the copper, and the
    /// hole in it. Last is whether holes of the same net do not count.
    fn to_holes(&self) -> impl Iterator<Item = (Quantity, &Blob, bool)> {
        let drill = self.drill.as_ref();
        let drill = drill.map(|drill| (Quantity::HoleGap, drill, false));
        [(Quantity::HoleClearance, &self.blob, true)]
            .into_iter()
            .chain(drill)
    }
}

/// A track or a via that is not where the board has it.
#[derive(Debug, Clone)]
pub(super) struct Loose {
    /// What it was, if it is not new.
    pub owner: Option<Owner>,
    /// What it is now.
    pub form: Form,
    /// Its copper.
    pub planned: Planned,
    /// Whether it stays there, and others have to make room for it.
    pub is_settled: bool,
    case: Case,
    around: Area,
}

/// What can be moved out of the way.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Form {
    Track(Track),
    Via(Via),
}

impl Loose {
    pub(super) fn new(
        scene: &Scene,
        owner: Option<Owner>,
        form: Form,
        planned: Planned,
        is_settled: bool,
    ) -> Self {
        Loose {
            owner,
            form,
            case: scene.case(&planned),
            around: planned.blob.area(),
            planned,
            is_settled,
        }
    }
}

/// The tracks and vias that are not where the board has them.
#[derive(Debug, Clone, Default)]
pub(super) struct Moved {
    /// Those of the board that are not there any more.
    pub gone: BTreeSet<Id>,
    /// Where they are now.
    pub loose: BTreeMap<usize, Loose>,
    /// Those that others have to go around.
    pub stuck: BTreeSet<Id>,
}

impl Moved {
    /// Only what is loose in an area.
    pub(super) fn near(&self, area: &Area) -> Self {
        let loose = self.loose.iter();
        let loose = loose.filter(|(_, loose)| touches(&loose.around, area));
        Moved {
            gone: self.gone.clone(),
            loose: loose.map(|(at, loose)| (*at, loose.clone())).collect(),
            stuck: self.stuck.clone(),
        }
    }
}

/// What of the board counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Whom {
    /// Everything.
    All,
    /// What cannot be moved out of the way, or not any more.
    Firm,
    /// Only what was moved or is new, and stays there.
    Settled,
}

/// Something that is in the way of planned copper.
#[derive(Debug, Clone, Copy)]
pub(super) struct Blocker<'b> {
    what: What,
    /// The number in [`Moved::loose`], if it is not where the board has it.
    pub loose: Option<usize>,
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
    /// What is just being drawn.
    New,
    Edge,
    Keepout,
}

impl<'b> Blocker<'b> {
    /// Something that `own` has to stay `wanted` away from, if it is nearer.
    fn new(
        what: What,
        loose: Option<usize>,
        blob: &'b Blob,
        own: &Blob,
        wanted: i64,
    ) -> Option<Self> {
        let gap = blob.gap(own).width;
        is_near(gap, wanted).then(|| Blocker {
            what,
            loose,
            blob,
            gap,
            wanted,
            away: wanted.saturating_add(own.radius),
        })
    }

    /// The track or the via of the board that it is.
    pub(super) fn movable(&self) -> Option<Owner> {
        match self.what {
            What::Of(owner @ (Owner::Track(_) | Owner::Via(_))) => Some(owner),
            _ => None,
        }
    }

    /// The pieces of it that are in the way, and the corners around each, which
    /// are farther away by `more` than they have to be. One that is hollow has a
    /// piece on every side.
    pub(super) fn hurdles(
        &self,
        planned: &Planned,
        more: i64,
    ) -> impl Iterator<Item = (Blob, Hurdle)> {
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
        let away = self.away.saturating_add(more);
        pieces.into_iter().map(move |piece| {
            let corners = corners_around(&piece, away);
            (piece, corners)
        })
    }

    /// What is said about it.
    fn message(&self, project: &Project) -> String {
        let what = match self.what {
            What::Of(owner) => owner.name(project),
            What::New => "what is drawn".to_string(),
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
    moved: Option<&'b Moved>,
    whom: Whom,
}

impl<'b> Ground<'b> {
    pub(super) fn new(scene: &'b Scene) -> Self {
        Ground {
            scene,
            moved: None,
            whom: Whom::All,
        }
    }

    /// The board with some of it moved.
    pub(super) fn with(scene: &'b Scene, moved: &'b Moved, whom: Whom) -> Self {
        Ground {
            scene,
            moved: Some(moved),
            whom,
        }
    }

    /// Whether something counts that is where the board has it.
    fn has(&self, owner: Owner) -> bool {
        let (Some(moved), Owner::Track(id) | Owner::Via(id)) = (self.moved, owner) else {
            return true;
        };
        let is_firm = self.whom == Whom::All || moved.stuck.contains(&id);
        is_firm && !moved.gone.contains(&id)
    }

    /// Whether something counts that is somewhere else now.
    fn has_loose(&self, loose: &Loose) -> bool {
        let is_stuck = |owner: Owner| {
            let moved = self.moved;
            moved.is_some_and(|moved| moved.stuck.contains(&owner.id()))
        };
        loose.is_settled
            || match self.whom {
                Whom::All => true,
                Whom::Firm => loose.owner.is_some_and(is_stuck),
                Whom::Settled => false,
            }
    }

    /// Everything that is in the way of planned copper.
    pub(super) fn blockers(&self, planned: &Planned) -> Vec<Blocker<'b>> {
        let case = self.scene.case(planned);
        let mut found = Vec::new();
        if self.whom != Whom::Settled {
            self.by_copper(planned, &case, &mut found);
            self.by_holes(planned, &case, &mut found);
        }
        self.by_loose(planned, &case, &mut found);
        if self.whom != Whom::Settled {
            self.by_bounds(planned, &case, &mut found);
        }
        found
    }

    /// Adds the copper of the board that is too near.
    fn by_copper(&self, planned: &Planned, case: &Case, found: &mut Vec<Blocker<'b>>) {
        let metal = &self.scene.metal;
        for number in metal.copper_by(&planned.blob, metal.most_clearance()) {
            let other = &metal.copper[number];
            let layers = other.layers.common(planned.layers);
            if other.net == planned.net || layers.is_empty() || !self.has(other.owner) {
                continue;
            }
            let two = metal.copper_case(number);
            let wanted = (metal.demands()).between(Quantity::Clearance, case, two, layers);
            let (what, least) = (What::Of(other.owner), wanted.least);
            found.extend(Blocker::new(what, None, &other.blob, &planned.blob, least));
        }
    }

    /// Adds the holes of the board that are too near.
    fn by_holes(&self, planned: &Planned, case: &Case, found: &mut Vec<Blocker<'b>>) {
        let metal = &self.scene.metal;
        let demands = metal.demands();
        for (quantity, own, is_connected) in planned.to_holes() {
            for number in metal.bores_by(own, demands.most(quantity)) {
                let bore = &metal.bores[number];
                let layers = bore.layers.common(planned.layers);
                let is_own = is_connected && bore.is_plated && bore.net == planned.net;
                if is_own || layers.is_empty() || !self.has(bore.owner) {
                    continue;
                }
                let wanted = demands.between(quantity, case, metal.bore_case(number), layers);
                let (what, least) = (What::Of(bore.owner), wanted.least);
                found.extend(Blocker::new(what, None, &bore.blob, own, least));
            }
        }
    }

    /// Adds what is too near where it was moved to.
    fn by_loose(&self, planned: &Planned, case: &Case, found: &mut Vec<Blocker<'b>>) {
        let metal = &self.scene.metal;
        let demands = metal.demands();
        let most = [Quantity::HoleClearance, Quantity::HoleGap].map(|what| demands.most(what));
        let most = most.into_iter().fold(metal.most_clearance(), i64::max);
        let around = planned.blob.area();
        let loose = self.moved.iter().flat_map(|moved| &moved.loose);
        for (at, loose) in loose.filter(|(_, loose)| self.has_loose(loose)) {
            let other = &loose.planned;
            let layers = other.layers.common(planned.layers);
            if layers.is_empty() || !touches(&grown(loose.around, most), &around) {
                continue;
            }
            let what = loose.owner.map_or(What::New, What::Of);
            if other.net != planned.net {
                let wanted = demands.between(Quantity::Clearance, case, &loose.case, layers);
                let (blob, own) = (&other.blob, &planned.blob);
                found.extend(Blocker::new(what, Some(*at), blob, own, wanted.least));
            }
            let Some(bore) = other.drill.as_ref() else {
                continue;
            };
            for (quantity, own, is_connected) in planned.to_holes() {
                if !is_connected || other.net != planned.net {
                    let wanted = demands.between(quantity, case, &loose.case, layers);
                    found.extend(Blocker::new(what, Some(*at), bore, own, wanted.least));
                }
            }
        }
    }

    /// Adds the edge of the board, if it is too near, and the keepouts.
    fn by_bounds(&self, planned: &Planned, case: &Case, found: &mut Vec<Blocker<'b>>) {
        let Planned { blob, layers, .. } = planned;
        let bounds = &self.scene.bounds;
        let demands = self.scene.metal.demands();
        let wanted = demands.of(Quantity::EdgeClearance, case, *layers);
        for number in near(&bounds.edge_tree, blob, wanted.least) {
            let edge = &bounds.edges[number];
            found.extend(Blocker::new(What::Edge, None, edge, blob, wanted.least));
        }
        let keepouts = bounds.keepouts.iter().filter(|keepout| {
            keepout.barred.contains(&planned.kind) && !keepout.layers.common(*layers).is_empty()
        });
        for keepout in keepouts {
            let gap = keepout.area.gap(blob).width;
            if gap < 0.0 {
                found.push(Blocker {
                    what: What::Keepout,
                    loose: None,
                    blob: &keepout.area,
                    gap,
                    wanted: 0,
                    away: blob.radius,
                });
            }
        }
    }

    /// Whether nothing is in the way of planned copper.
    pub(super) fn has_room(&self, planned: &Planned) -> bool {
        self.blockers(planned).is_empty()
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
