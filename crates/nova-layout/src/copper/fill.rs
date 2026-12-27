//! How the zones of a board are filled with copper.
//!
//! A zone is made smaller by half of its least width, and everything that it
//! has to stay away from is made larger by that and cut out. What is left is
//! made larger again by the same. So the copper is what a round pen of the
//! least width can draw.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::FRAC_PI_2;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use nova_core::{
    Area, Barred, Board, Contour, Hatch, Id, Joint, LandShape, Layer, Point, Project, Quantity,
    Side, Zone, distance, parallel,
};

use super::hatch::hatched;
use super::{Case, Coast, Copper, Layers, Metal, Owner, edge_lines, is_same_net, joint_of};
use crate::Blob;
use crate::shape::{Clip, Island, grow, grown, touches};

/// How far straight pieces may be from the curves they stand for.
const ERROR: f64 = 5_000.0;

/// So many things are cut out in one go. More are worth another thread.
const MANY: usize = 512;

/// The copper of a zone on one layer.
#[derive(Debug, Clone, PartialEq)]
pub struct Fill {
    /// The zone.
    pub zone: Id,
    /// The layer.
    pub layer: Layer,
    /// The number of its net in [`Metal::nets`].
    pub net: Option<u32>,
    /// The pieces that the copper is in.
    pub islands: Arc<Vec<Island>>,
    /// To find the piece at a place.
    pub(crate) coast: Arc<Coast>,
}

impl Fill {
    /// Whether there is copper at a point.
    pub fn has(&self, point: Point) -> bool {
        self.coast.island_at(point).is_some()
    }
}

/// Fills all zones of the board, layer by layer from the front to the back.
///
/// Copper that is connected to nothing of its net is left out.
pub fn fill(project: &Project, metal: &Metal) -> Vec<Fill> {
    Filler::default().fill(project, metal)
}

/// Fills the zones of a board again and again, and remembers those around
/// which nothing changes.
#[derive(Debug, Default)]
pub struct Filler {
    /// What each zone was filled with on each layer, and a number that stands
    /// for all that this depends on.
    known: HashMap<(Id, Layer), Filled>,
}

/// A zone to be filled on one layer.
struct Task<'p> {
    id: Id,
    zone: &'p Zone,
    layer: Layer,
    /// The number of the layer, from the front.
    number: usize,
    net: Option<u32>,
    /// The rectangle around the zone.
    area: Area,
    /// The tasks whose copper it has to stay away from.
    after: Vec<usize>,
    /// How many tasks have to be done one after the other before it.
    turn: usize,
}

/// The copper of a zone on one layer, and the number of what it depends on.
#[derive(Debug, Clone)]
struct Filled {
    key: u64,
    islands: Arc<Vec<Island>>,
    coast: Arc<Coast>,
}

impl Filler {
    /// As [`fill`].
    pub fn fill(&mut self, project: &Project, metal: &Metal) -> Vec<Fill> {
        let tasks = tasks(&project.board, metal);
        let ground = Ground {
            project,
            board: &project.board,
            metal,
            edges: edge_lines(&project.board),
        };
        let mut done: Vec<Option<Filled>> = vec![None; tasks.len()];
        let last = tasks.iter().map(|task| task.turn).max();
        for turn in 0..=last.unwrap_or_default() {
            let now: Vec<usize> = (0..tasks.len())
                .filter(|&at| tasks[at].turn == turn)
                .collect();
            let filled = parallel::map(&now, usize::MAX, |&at| {
                let task = &tasks[at];
                let over = task.after.iter().filter_map(|other| {
                    let filled = done[*other].as_ref()?;
                    Some((tasks[*other].id, &filled.islands))
                });
                let plan = ground.plan(task, over);
                let mut hasher = DefaultHasher::new();
                plan.hash(&mut hasher);
                let key = hasher.finish();
                match self.known.get(&(task.id, task.layer)) {
                    Some(known) if known.key == key => known.clone(),
                    _ => {
                        let (islands, coast) = plan.pour();
                        Filled {
                            key,
                            islands: Arc::new(islands),
                            coast: Arc::new(coast),
                        }
                    }
                }
            });
            for (at, filled) in now.into_iter().zip(filled) {
                done[at] = Some(filled);
            }
        }
        let filled = tasks.into_iter().zip(done.into_iter().flatten());
        self.known.clear();
        filled
            .map(|(task, filled)| {
                let fill = Fill {
                    zone: task.id,
                    layer: task.layer,
                    net: task.net,
                    islands: Arc::clone(&filled.islands),
                    coast: Arc::clone(&filled.coast),
                };
                self.known.insert((task.id, task.layer), filled);
                fill
            })
            .collect()
    }
}

/// All zones on all of their layers. Those that others stay away from come
/// before them.
fn tasks<'p>(board: &'p Board, metal: &Metal) -> Vec<Task<'p>> {
    let mut zones: Vec<(&Id, &Zone)> = board.zones.iter().collect();
    zones.sort_by_key(|(id, zone)| (Reverse(zone.rank), **id));
    let mut tasks: Vec<Task> = Vec::new();
    for (number, layer) in board.copper().enumerate() {
        let first = tasks.len();
        for (id, zone) in &zones {
            let area = Area::around(zone.contour.points());
            let Some(area) = area.filter(|_| zone.layers.contains(&layer)) else {
                continue;
            };
            let net = zone.net.as_deref().and_then(|net| metal.net(net));
            let near = grown(
                area,
                metal.most_clearance().max(zone.clearance) + zone.width,
            );
            let after = tasks[first..]
                .iter()
                .enumerate()
                .filter(|(_, other)| !is_same_net(net, other.net) && touches(&near, &other.area));
            let after: Vec<usize> = after.map(|(at, _)| first + at).collect();
            let turns = after.iter().map(|at| tasks[*at].turn + 1);
            tasks.push(Task {
                id: **id,
                zone,
                layer,
                number,
                net,
                area,
                turn: turns.max().unwrap_or_default(),
                after,
            });
        }
    }
    tasks
}

/// How many spokes each land has that is on the copper of a zone by those, by
/// the number of its copper.
pub(crate) fn spokes_of(
    project: &Project,
    metal: &Metal,
    fills: &[Fill],
) -> BTreeMap<usize, usize> {
    let ground = Ground {
        project,
        board: &project.board,
        metal,
        edges: Vec::new(),
    };
    let mut counts = BTreeMap::new();
    for fill in fills {
        let zone = &project.board.zones[&fill.zone];
        let Some(area) = fill.coast.area() else {
            continue;
        };
        let (layer, half) = (metal.layer_number(fill.layer), zone.width.max(0) / 2);
        for number in metal.copper_near(&area, metal.most_clearance()) {
            let copper = &metal.copper[number];
            let Joint::Thermal { gap, spoke } = joint_of(zone.joint, copper.owner) else {
                continue;
            };
            if !copper.layers.has(layer) || !is_same_net(fill.net, copper.net) {
                continue;
            }
            // Between the land and the copper around there is only the spoke.
            let back = (half + gap / 2) as f64 + 2.0 * ERROR;
            let spokes = ground.spokes(copper, gap + half, spoke).into_iter();
            let made = spokes.filter(|spoke| {
                let ends = spoke.core.first().zip(spoke.core.last());
                ends.is_some_and(|(from, to)| fill.has(towards(*to, *from, back)))
            });
            *counts.entry(number).or_default() += made.count();
        }
    }
    counts
}

/// The point that is so far from one on the way to another.
fn towards(from: Point, to: Point, away: f64) -> Point {
    let length = distance(from, to).max(1.0);
    let part = |from: i64, to: i64| from + ((to - from) as f64 / length * away).round() as i64;
    Point {
        x: part(from.x, to.x),
        y: part(from.y, to.y),
    }
}

/// All that the copper of a zone on a layer depends on.
#[derive(Debug, Hash)]
struct Plan {
    /// The line around the zone.
    zone: Vec<Point>,
    /// Half of the least width of the copper.
    half: i64,
    /// The lines that the board is cut along.
    edges: Vec<Vec<Point>>,
    /// What is cut out.
    cuts: Vec<Blob>,
    /// The copper of other zones, and how far to stay away from it.
    others: Vec<(Arc<Vec<Island>>, i64)>,
    /// The bridges to lands, which are made if their last point is on the
    /// copper.
    spokes: Vec<Blob>,
    /// The copper of its net, or `None` if it has no net.
    own: Option<Vec<Blob>>,
    /// The lines that it is filled with, if it is not filled all over.
    hatch: Option<Hatch>,
    /// The lands and vias that it is connected to, with the gap around them.
    solid: Vec<Blob>,
}

/// What zones are filled around.
struct Ground<'p> {
    project: &'p Project,
    board: &'p Board,
    metal: &'p Metal,
    /// The lines that the board is cut along.
    edges: Vec<(Option<Id>, Blob)>,
}

impl Ground<'_> {
    /// Finds all that matters for a zone. `others` is the copper of the zones
    /// before it.
    fn plan<'i>(
        &self,
        task: &Task,
        others: impl Iterator<Item = (Id, &'i Arc<Vec<Island>>)>,
    ) -> Plan {
        let Task {
            zone, net, area, ..
        } = task;
        let half = zone.width.max(0) / 2;
        let (case, demands) = (self.metal.zone_case(task.id), self.metal.demands());
        let layers = Layers::only(self.board, task.layer);
        let mut cuts = Vec::new();
        let away = demands.of(Quantity::EdgeClearance, case, layers).least;
        let away = away.max(0) + half;
        let edges = self.edges.iter().map(|(_, edge)| edge.inflated(away));
        cuts.extend(edges.filter(|edge| touches(&edge.area(), area)));
        let keepouts = self.board.keepouts.values().filter(|keepout| {
            keepout.barred.contains(&Barred::Fill) && keepout.layers.contains(&task.layer)
        });
        let keepouts = keepouts.map(|keepout| Blob {
            core: keepout.contour.points(),
            radius: half,
        });
        cuts.extend(keepouts.filter(|keepout| touches(&keepout.area(), area)));

        let between = |other: &Case| {
            let wanted = demands.between(Quantity::Clearance, case, other, layers);
            wanted.least.max(zone.clearance)
        };
        let clearance = |number: usize| between(self.metal.copper_case(number));
        let most = self.metal.most_clearance().max(zone.clearance);
        let hatch = zone.hatch.map(|hatch| Hatch {
            width: hatch.width.max(zone.width),
            ..hatch
        });
        let (mut spokes, mut own, mut solid) = (Vec::new(), Vec::new(), Vec::new());
        for number in self.metal.copper_near(area, most + half) {
            let copper = &self.metal.copper[number];
            if !copper.layers.has(task.number) {
                continue;
            }
            if !is_same_net(*net, copper.net) {
                cuts.push(copper.blob.inflated(clearance(number) + half));
                continue;
            }
            own.push(copper.blob.clone());
            let is_met = matches!(copper.owner, Owner::Land(..) | Owner::Via(_));
            let away = match joint_of(zone.joint, copper.owner) {
                Joint::Solid => {
                    solid.extend((is_met && hatch.is_some()).then(|| copper.blob.clone()));
                    continue;
                }
                Joint::Apart => clearance(number),
                Joint::Thermal { gap, spoke } => {
                    let all = self.spokes(copper, gap + half, spoke);
                    spokes.extend(all.into_iter().filter(|spoke| {
                        let near = self.metal.copper_near(&spoke.area(), most);
                        near.into_iter().all(|number| {
                            let other = &self.metal.copper[number];
                            !other.layers.has(task.number)
                                || is_same_net(*net, other.net)
                                || spoke.gap(&other.blob).width >= clearance(number) as f64
                        }) && self.metal.drops_by(spoke, most).into_iter().all(|number| {
                            let drop = &self.metal.drops[number];
                            let away = clearance(self.metal.track_of_drop(number));
                            !drop.layers.has(task.number)
                                || is_same_net(*net, drop.net)
                                || spoke.gap(&drop.blob).width >= away as f64
                        })
                    }));
                    solid.extend(hatch.map(|_| copper.blob.inflated(gap)));
                    gap
                }
            };
            cuts.push(copper.blob.inflated(away + half));
        }
        let around = Blob::polygon(Contour::rectangle(area.from, area.to).points());
        for number in self.metal.drops_by(&around, most + half) {
            let drop = &self.metal.drops[number];
            if drop.layers.has(task.number) && !is_same_net(*net, drop.net) {
                let away = clearance(self.metal.track_of_drop(number));
                cuts.push(drop.blob.inflated(away + half));
            }
        }
        let quantity = Quantity::HoleClearance;
        for number in self.metal.bores_near(area, demands.most(quantity) + half) {
            let bore = &self.metal.bores[number];
            if bore.layers.has(task.number) && !is_same_net(*net, bore.net) {
                let other = self.metal.bore_case(number);
                let away = demands.between(quantity, case, other, layers).least;
                cuts.push(bore.blob.inflated(away.max(0) + half));
            }
        }
        Plan {
            zone: zone.contour.points(),
            half,
            edges: self.board.edges().map(|(_, edge)| edge.points()).collect(),
            cuts,
            others: others
                .map(|(zone, islands)| (Arc::clone(islands), between(self.metal.zone_case(zone))))
                .collect(),
            spokes,
            own: net.map(|_| own),
            hatch,
            solid,
        }
    }

    /// The four bridges from a land over the gap around it. The last point of
    /// each has to be on the copper around.
    fn spokes(&self, copper: &Copper, gap: i64, width: i64) -> Vec<Blob> {
        let Owner::Land(id, number) = copper.owner else {
            return Vec::new();
        };
        let part = &self.board.parts[&id];
        let name = part.footprint.as_deref().unwrap_or_default();
        let footprint = self.project.libraries.footprint(name);
        let Some(land) = footprint.and_then(|footprint| footprint.lands.get(number)) else {
            return Vec::new();
        };
        let area = copper.blob.area();
        let middle = |from: i64, to: i64| from + (to - from) / 2;
        // Along the sides of the land, unless it has a shape of its own.
        let (turn, size) = match land.shape {
            LandShape::Polygon => (0, (area.to.x - area.from.x, area.to.y - area.from.y)),
            _ => {
                let sign = match part.side {
                    Side::Top => 1,
                    Side::Bottom => -1,
                };
                let turn = i64::from(part.turn) + sign * i64::from(land.turn);
                (turn, (land.size.width, land.size.height))
            }
        };
        let at = Point {
            x: middle(area.from.x, area.to.x),
            y: middle(area.from.y, area.to.y),
        };
        let turn = (turn as f64 / 1000.0).to_radians();
        let spokes = [size.0, size.1, size.0, size.1].into_iter().enumerate();
        spokes
            .map(|(quarter, size)| {
                let (sin, cos) = (FRAC_PI_2 * quarter as f64 - turn).sin_cos();
                let point = |away: i64| Point {
                    x: at.x.saturating_add((cos * away as f64).round() as i64),
                    y: at.y.saturating_add((sin * away as f64).round() as i64),
                };
                let from = (size / 2 - width).max(0);
                let to = size / 2 + gap + 2 * ERROR as i64;
                Blob::line(point(from), point(to), width)
            })
            .collect()
    }
}

impl Plan {
    /// The copper.
    fn pour(&self) -> (Vec<Island>, Coast) {
        let mut clip = Clip::default();
        for line in &self.edges {
            clip.add(EDGE, line);
        }
        let cuts: Vec<&[Blob]> = self.cuts.chunks(MANY).collect();
        clip.extend(parallel::map(&cuts, usize::MAX, |cuts| {
            let mut clip = Clip::default();
            cuts.iter().for_each(|cut| cut_blob(&mut clip, cut));
            clip
        }));
        for (islands, away) in &self.others {
            for island in moved(islands, (away + self.half) as f64 + ERROR) {
                island.lines().for_each(|line| clip.add(CUT, line));
            }
        }
        // The line can lead to a hole in the zone and back the same way, which
        // is not an edge of it.
        let mut zone = Clip::default();
        zone.add(ZONE, &self.zone);
        for island in zone.islands(|counts| counts[ZONE] != 0) {
            for line in island.lines() {
                clip.add(ZONE, line);
                let ends = line.iter().zip(line.iter().cycle().skip(1));
                for (from, to) in ends.filter(|_| self.half > 0) {
                    cut_blob(&mut clip, &Blob::line(*from, *to, 2 * self.half));
                }
            }
        }
        let is_open = self.edges.is_empty();
        let small = clip.islands(|counts| {
            counts[ZONE] != 0 && counts[CUT] == 0 && (is_open || counts[EDGE] % 2 != 0)
        });

        // Larger again, with the bridges to lands that reach it.
        let mut clip = Clip::default();
        let lines = small.iter().flat_map(Island::lines);
        for line in grow(lines, self.half as f64, ERROR) {
            clip.add(ZONE, &line);
        }
        if !self.spokes.is_empty() {
            let coast = Coast::new(&small);
            for spoke in &self.spokes {
                let end = spoke.core.last().copied();
                if end.is_some_and(|end| coast.island_at(end).is_some()) {
                    for line in spoke.outlines(ERROR, false) {
                        clip.add_around(CUT, &line);
                    }
                }
            }
        }
        let mut islands = clip.islands(|counts| counts[ZONE] > 0 || counts[CUT] > 0);
        if let Some(hatch) = &self.hatch {
            islands = hatched(islands, hatch, &self.solid, ERROR);
        }
        let coast = Coast::new(&islands);
        let Some(own) = &self.own else {
            return (islands, coast);
        };
        let mut is_connected = vec![false; islands.len()];
        let mut left = islands.len();
        for copper in own {
            if left == 0 {
                return (islands, coast);
            }
            for island in coast.touched(copper) {
                left -= usize::from(!is_connected[island as usize]);
                is_connected[island as usize] = true;
            }
        }
        if left == 0 {
            return (islands, coast);
        }
        let mut is_connected = is_connected.into_iter();
        islands.retain(|_| is_connected.next().unwrap_or_default());
        let coast = Coast::new(&islands);
        (islands, coast)
    }
}

/// The groups that lines are added to: the zone, what is cut out of it, and
/// the edge of the board.
const ZONE: usize = 0;
const CUT: usize = 1;
const EDGE: usize = 2;

/// Cuts out all that is in a blob.
fn cut_blob(clip: &mut Clip, blob: &Blob) {
    if blob.is_convex() {
        for line in blob.outlines(ERROR, true) {
            clip.add_around(CUT, &line);
        }
        return;
    }
    // The lines of others can go over themselves, and would then count down
    // in some places.
    let mut own = Clip::default();
    own.add(ZONE, &blob.core);
    for side in blob.sides() {
        for line in Blob::line(side.0, side.1, 2 * blob.radius).outlines(ERROR, true) {
            own.add_around(CUT, &line);
        }
    }
    for island in own.islands(|counts| counts[ZONE] != 0 || counts[CUT] != 0) {
        island.lines().for_each(|line| clip.add(CUT, line));
    }
}

/// Islands with their edge moved out.
fn moved(islands: &[Island], by: f64) -> Vec<Island> {
    let mut clip = Clip::default();
    for line in grow(islands.iter().flat_map(Island::lines), by, ERROR) {
        clip.add(ZONE, &line);
    }
    clip.islands(|counts| counts[ZONE] > 0)
}
