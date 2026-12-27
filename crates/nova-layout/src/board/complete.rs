//! Leading a track that is begun to its end.
//!
//! The way is looked for in two steps. On one layer it is a [`Walk`] around
//! what is in the way. Between the layers it goes over a few places for vias
//! around where it begins and around where it can end, and the shortest way
//! over those is taken.
//!
//! [`Walk`]: super::walk::Walk

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap, HashSet};

use nova_core::{Layer, Point, Project, is_inside};

use super::room::{Ground, Whom};
use super::route::{Route, Target};
use super::walk::length;
use super::{BoardEditor, BoardTool, RouteMode, Step};
use crate::{Blob, Layers, Owner};

/// How much longer a way may be for one via less, in nanometers.
const VIA: i64 = 4_000_000;

/// To how many places a way is looked for, the nearest first.
const MOST_ENDS: usize = 6;

/// How many vias are put on a way at most.
const MOST_VIAS: usize = 4;

/// How many ways are tried for all of it, and for a part on one layer.
const ALL_TRIES: usize = 30_000;
const MOST_TRIES: usize = 2_500;

/// How far from an end places for vias are looked for, in tenths of the room
/// that a via takes.
const RINGS: [i64; 6] = [10, 15, 22, 35, 60, 100];

/// How much later a part is looked at that is likely to lead nowhere.
const LATE: i64 = 1_000_000_000_000;

/// The ways to all sides, along the grid and halfway between.
pub(super) const SIDES: [(i64, i64); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

/// Where a route can end.
struct End {
    at: Point,
    layers: Layers,
    owner: Owner,
    net: Option<String>,
}

/// Where a part of the way leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Aim {
    /// The end with this number.
    End(usize),
    /// The place for a via with this number.
    Spot(usize),
}

/// The end that a place is around, or nothing for where the route begins.
type Home = Option<usize>;

/// A way that was found up to some place.
struct Reached {
    route: Route,
    home: Home,
    cost: i64,
    vias: usize,
    is_end: bool,
}

/// What is to be looked at next: how long the whole way is at least, and either
/// something that was reached or a part that goes on from there. Last is
/// whether that was put off.
type Open = (Reverse<i64>, Reverse<(usize, Option<Aim>, bool)>);

/// A place in a direction, so many nanometers along the grid or as far halfway
/// between.
pub(super) fn beside(at: Point, (x, y): (i64, i64), far: i64) -> Point {
    let far = match x != 0 && y != 0 {
        true => (far as f64 * std::f64::consts::FRAC_1_SQRT_2) as i64,
        false => far,
    };
    Point {
        x: at.x.saturating_add(x * far),
        y: at.y.saturating_add(y * far),
    }
}

/// Looks for the way of one route.
struct Climb<'a> {
    editor: &'a BoardEditor,
    project: &'a Project,
    ground: Ground<'a>,
    /// The groups of copper that the route is connected to.
    own: BTreeSet<u32>,
    ends: Vec<End>,
    spots: Vec<(Home, Point)>,
    /// Whether a zone can be reached with a via.
    has_zones: bool,
    left: Cell<usize>,
}

impl BoardEditor {
    /// Leads the route that is begun to the nearest copper of its net that it
    /// is not connected to, and returns what puts it on the board. It goes
    /// around what is in the way, and to other layers if it has to. Without a
    /// route one begins at a point, within `reach` of which copper counts as
    /// there.
    ///
    /// # Errors
    ///
    /// Says why there is no such way. What was begun stays as it was.
    pub fn complete(
        &mut self,
        project: &Project,
        at: Point,
        reach: i64,
    ) -> Result<Option<Step>, String> {
        let (tool, layer) = (self.tool.clone(), self.layer);
        let route = match &self.tool {
            BoardTool::Pair(Some(_)) => return Err("Only a single track is completed".into()),
            BoardTool::Route(Some(route)) => route.clone(),
            _ => self.begin_route(project, at, reach),
        };
        match self.completed(project, &route) {
            Ok(led) => {
                self.set_route(led);
                let step = self.finish(project);
                self.tool = match tool {
                    BoardTool::Route(_) => BoardTool::Route(None),
                    tool => tool,
                };
                Ok(step)
            }
            Err(why) => {
                (self.tool, self.layer) = (tool, layer);
                Err(why)
            }
        }
    }

    /// The route when it is led to its end.
    fn completed(&self, project: &Project, route: &Route) -> Result<Route, String> {
        let Some(net) = route.net() else {
            return Err("There is no net here".into());
        };
        let moved = self.moved(project, route.shoved());
        let mut climb = Climb {
            editor: self,
            project,
            ground: Ground::with(&self.scene, &moved, Whom::All),
            own: self.joined_to(project, route),
            ends: Vec::new(),
            spots: Vec::new(),
            has_zones: false,
            left: Cell::new(ALL_TRIES),
        };
        climb.look_around(route);
        if climb.ends.is_empty() && !climb.has_zones {
            return Err(format!("All of {net} is connected"));
        }
        let pushed = || {
            let is_pushing = self.mode == RouteMode::Push;
            let mut ends = climb.ends.iter().filter(|_| is_pushing);
            ends.find_map(|end| {
                let (led, is_end, clash) = self.led(project, route, end.at, 0);
                (is_end && clash.is_none()).then_some(led)
            })
        };
        climb.find(route).or_else(pushed).ok_or_else(|| {
            let to = climb.ends.first().map(|end| end.owner.name(project));
            format!("There is no way to {}", to.unwrap_or("a zone".into()))
        })
    }

    /// The groups of copper that a route is connected to.
    fn joined_to(&self, project: &Project, route: &Route) -> BTreeSet<u32> {
        let (metal, links) = (&self.scene.metal, &self.scene.links);
        let net = route.net().and_then(|net| metal.net(net));
        let mut groups = BTreeSet::new();
        for (at, layer) in route.places() {
            let number = metal.layer_number(layer);
            let near = metal.copper_near(&Blob::dot(at, 0).area(), 0).into_iter();
            let touching = near.filter(|copper| {
                let copper = &metal.copper[*copper];
                copper.net == net && copper.layers.has(number) && copper.blob.distance(at) <= 0.0
            });
            groups.extend(touching.map(|copper| links.group(copper)));
            let zones = self.zones_at(project, at, net).into_iter();
            groups.extend(zones.filter_map(|(on, group)| group.filter(|_| on == layer)));
        }
        groups
    }

    /// The zones of a net that can be connected to at a point: the layer, and
    /// the group of the copper that is there. One that nothing is connected to
    /// yet has no copper, and gets some then.
    fn zones_at(
        &self,
        project: &Project,
        at: Point,
        net: Option<u32>,
    ) -> Vec<(Layer, Option<u32>)> {
        let scene = &self.scene;
        let fills = scene.fills.iter().enumerate();
        let fills = fills.filter(|(_, fill)| net.is_some() && fill.net == net);
        let there = fills.filter_map(|(number, fill)| {
            if fill.islands.is_empty() {
                let zone = project.board.zones.get(&fill.zone)?;
                return is_inside(at, &zone.contour.points()).then_some((fill.layer, None));
            }
            let island = fill.coast.island_at(at)? as usize;
            Some((fill.layer, Some(scene.links.island_group(number, island))))
        });
        there.collect()
    }

    /// Whether a via would be on a pad of its own net.
    pub(super) fn is_on_pad(&self, at: Point, size: i64, net: Option<u32>) -> bool {
        let metal = &self.scene.metal;
        let blob = Blob::dot(at, size / 2);
        let near = metal.copper_near(&blob.area(), 0).into_iter();
        let mut near = near.map(|number| &metal.copper[number]);
        near.any(|copper| {
            let is_land = matches!(copper.owner, Owner::Land(..));
            is_land && copper.net == net && copper.blob.gap(&blob).width <= 0.0
        })
    }
}

impl Climb<'_> {
    /// Finds out where a route can end, and where vias can be on its way.
    fn look_around(&mut self, route: &Route) {
        let (scene, from) = (&self.editor.scene, route.end());
        let metal = &scene.metal;
        let net = route.net().and_then(|net| metal.net(net));
        let others = metal.copper.iter().enumerate();
        let others = others.filter(|(number, copper)| {
            copper.net == net && !self.own.contains(&scene.links.group(*number))
        });
        let mut ends: Vec<End> = others
            .map(|(_, copper)| End {
                at: super::route::anchor(copper, from, from, 0),
                layers: copper.layers,
                owner: copper.owner,
                net: route.net().map(str::to_string),
            })
            .collect();
        ends.sort_by_key(|end| (length(from, end.at), end.owner));
        ends.truncate(MOST_ENDS);
        self.has_zones = (scene.fills.iter().enumerate()).any(|(number, fill)| {
            let mut islands = 0..fill.islands.len();
            let is_other = |island| !self.own.contains(&scene.links.island_group(number, island));
            fill.net == net && (islands.is_empty() || islands.any(is_other))
        });

        let sizes = self.editor.via_sizes(self.project, route.net(), from);
        let room = sizes.via + sizes.clearance;
        let around = ends.iter().enumerate();
        let around = around.map(|(number, end)| (Some(number), end.at));
        let mut spots: Vec<(Home, Point)> = Vec::new();
        for (home, middle) in [(None, from)].into_iter().chain(around) {
            let rings = RINGS.iter().flat_map(|ring| {
                let far = room.saturating_mul(*ring) / 10;
                SIDES.iter().map(move |side| beside(middle, *side, far))
            });
            for at in [middle].into_iter().chain(rings) {
                let planned = self.editor.planned_via(self.project, at, route.net());
                let is_free = !self.editor.is_on_pad(at, sizes.via, net);
                let is_new = spots.iter().all(|(_, spot)| *spot != at);
                if is_free && is_new && self.ground.has_room(&planned) {
                    spots.push((home, at));
                }
            }
        }
        (self.ends, self.spots) = (ends, spots);
    }

    /// How far it is at least from a place to an end.
    fn rest(&self, at: Point, layer: usize, vias: usize) -> i64 {
        let ends = self.ends.iter().map(|end| {
            let via = if end.layers.has(layer) { 0 } else { VIA };
            length(at, end.at).saturating_add(via)
        });
        let zone = self.has_zones.then_some(if vias > 0 { 0 } else { VIA });
        ends.chain(zone).min().unwrap_or(i64::MAX)
    }

    /// The shortest way to an end.
    fn find(&self, route: &Route) -> Option<Route> {
        let metal = &self.editor.scene.metal;
        let before = route.long();
        let mut reached: Vec<Reached> = Vec::new();
        let mut open: BinaryHeap<Open> = BinaryHeap::new();
        let mut best: HashMap<(Point, Layer), i64> = HashMap::new();
        // Between which places there was no way on which layer. For what is
        // around them it is likely the same, and the board is large.
        let mut barred: HashSet<(Layer, Home, Home)> = HashSet::new();
        for layer in self.editor.layers_at(route) {
            open.push((
                Reverse(self.rest(route.end(), metal.layer_number(layer), 0)),
                Reverse((reached.len(), None, false)),
            ));
            reached.push(Reached {
                route: route.on_layer(layer, false),
                home: None,
                cost: 0,
                vias: 0,
                is_end: false,
            });
        }
        while let Some((Reverse(far), Reverse((number, aim, is_late)))) = open.pop() {
            if self.left.get() == 0 {
                return None;
            }
            let Reached {
                route, vias, home, ..
            } = &reached[number];
            let (vias, from) = (*vias, *home);
            let Some(aim) = aim else {
                if reached[number].is_end {
                    return Some(route.clone());
                }
                let cost = reached[number].cost;
                let place = (route.end(), route.layer());
                if best.get(&place).is_some_and(|best| *best <= cost) {
                    continue;
                }
                best.insert(place, cost);
                self.go_on(&reached[number], number, &mut open);
                continue;
            };
            let home = match aim {
                Aim::End(end) => Some(end),
                Aim::Spot(spot) => self.spots[spot].0,
            };
            let part = (route.layer(), from, home);
            if !is_late && barred.contains(&part) {
                let later = far.saturating_add(LATE);
                open.push((Reverse(later), Reverse((number, Some(aim), true))));
                continue;
            }
            let Some(led) = self.led_to(route, aim) else {
                if from != home {
                    barred.insert(part);
                }
                continue;
            };
            let far = led.long() - before;
            let mut add = |route: Route, vias: usize, is_end: bool| {
                let cost = far + VIA * vias as i64;
                let layer = metal.layer_number(route.layer());
                let rest = if is_end {
                    0
                } else {
                    self.rest(route.end(), layer, vias)
                };
                open.push((
                    Reverse(cost.saturating_add(rest)),
                    Reverse((reached.len(), None, false)),
                ));
                reached.push(Reached {
                    route,
                    home,
                    cost,
                    vias,
                    is_end,
                });
            };
            if let Aim::End(_) = aim {
                add(led, vias, true);
                continue;
            }
            let on = led.layer();
            let net = led.net().and_then(|net| metal.net(net));
            let zones = self.editor.zones_at(self.project, led.end(), net);
            let is_other = |(layer, group): &(Layer, Option<u32>)| {
                *layer != on && group.is_none_or(|group| !self.own.contains(&group))
            };
            if let Some((layer, _)) = zones.into_iter().find(is_other) {
                add(led.on_layer(layer, true), vias + 1, true);
                continue;
            }
            for layer in self.editor.layers.iter().filter(|layer| **layer != on) {
                add(led.on_layer(*layer, true), vias + 1, false);
            }
        }
        None
    }

    /// Adds all that a way can lead to from a place that was reached.
    fn go_on(&self, from: &Reached, number: usize, open: &mut BinaryHeap<Open>) {
        let (route, at) = (&from.route, from.route.end());
        let metal = &self.editor.scene.metal;
        let layer = metal.layer_number(route.layer());
        let ends = self.ends.iter().enumerate();
        let ends = ends.filter(|(_, end)| end.layers.has(layer));
        let ends = ends.map(|(end, to)| (length(at, to.at), Aim::End(end)));
        let is_more = from.vias < MOST_VIAS && self.editor.layers.len() > 1;
        let spots = self.spots.iter().enumerate().filter(|_| is_more);
        let spots = spots.map(|(spot, (_, to))| {
            // It is another layer from there on, and then it is right for some.
            let rest = (self.ends.iter()).map(|end| length(*to, end.at));
            let rest = rest.chain(self.has_zones.then_some(0)).min();
            let far = length(at, *to).saturating_add(rest.unwrap_or_default());
            (far.saturating_add(VIA), Aim::Spot(spot))
        });
        open.extend(ends.chain(spots).map(|(far, aim)| {
            let far = from.cost.saturating_add(far);
            (Reverse(far), Reverse((number, Some(aim), false)))
        }));
    }

    /// The route when it goes on to a place on its layer.
    fn led_to(&self, route: &Route, aim: Aim) -> Option<Route> {
        let (editor, project) = (self.editor, self.project);
        let target = match aim {
            Aim::End(number) => {
                let End {
                    at, layers, net, ..
                } = &self.ends[number];
                Target {
                    at: *at,
                    on: Some((net.clone(), *layers)),
                }
            }
            Aim::Spot(number) => Target {
                at: self.spots[number].1,
                // It is not to be anywhere near.
                on: Some((None, Layers::default())),
            },
        };
        if target.at == route.end() {
            return Some(route.clone());
        }
        let most = self.left.get().min(MOST_TRIES);
        let left = Cell::new(most);
        let led = editor.led_around(project, &self.ground, route, &target, &left);
        // Looking at it is some work too.
        let tried = (most - left.get()).max(1);
        self.left.set(self.left.get().saturating_sub(tried));
        let led = led?;
        let new = led.len() - route.len();
        let is_free = |led: &Route| {
            (editor.route_clash(project, &self.ground, led, new)).is_none()
                && match aim {
                    Aim::End(_) => true,
                    Aim::Spot(_) => {
                        (editor.via_clash(project, &self.ground, led, led.end())).is_none()
                    }
                }
        };
        is_free(&led).then_some(led)
    }
}
