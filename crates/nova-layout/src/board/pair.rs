//! Leading the two nets of a pair side by side.

use std::cell::Cell;
use std::sync::Arc;

use nova_core::{
    Barred, Command, Id, Kind, Layer, Object, Point, Project, Quantity, Track, Via, distance,
};

use super::lanes::{Gate, Lanes, gates, sides};
use super::push::{ALL_TRIES, Shoved};
use super::room::{Form, Ground, Loose, Moved, Planned, Whom};
use super::route::{MOST_ROUNDS, RouteMode, bend, hurdles_of, via_marks};
use super::walk::{Hurdle, Leg, Walk, corners_of, heading, length};
use super::{BoardEditor, Step};
use crate::{Blob, Layers, Mark, Owner, track_mark};

/// So many ways are looked at from a beginning to an end.
const MOST_WAYS: usize = 60;

/// So many of them can go around what is in the way.
const MOST_WALKS: usize = 4;

/// Two nets that are being led side by side, with the vias on their way.
#[derive(Debug, Clone, PartialEq)]
pub struct PairRoute {
    /// The name of the signal.
    name: String,
    nets: [String; 2],
    /// What there was after each click. There is always one.
    states: Vec<State>,
}

/// How far a pair is led.
#[derive(Debug, Clone, PartialEq)]
struct State {
    /// From two places to the next ones. There is always one.
    stretches: Vec<Stretch>,
    /// What was pushed aside for all of it.
    shoved: Arc<Shoved>,
}

/// A part of the way that is on one layer.
#[derive(Debug, Clone, PartialEq)]
struct Stretch {
    layer: Layer,
    /// Where both nets begin.
    from: [Point; 2],
    width: i64,
    lanes: Lanes,
    /// Nothing until it leads somewhere.
    way: Option<Way>,
    /// Whether vias are at its end.
    has_vias: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Way {
    begin: Gate,
    /// The way of the middle between the lines.
    middle: Vec<Point>,
    /// How the lines part again, if they end at two places.
    end: Option<Gate>,
}

/// Where a pair is to go.
enum Goal {
    /// The middle comes to a point.
    Point(Point),
    /// The nets come to these places.
    Places([Point; 2]),
    /// Two vias are put there.
    Vias(Point),
}

impl Stretch {
    /// The way of each net, if there is one that goes evenly.
    fn lines(&self) -> Option<[Vec<Point>; 2]> {
        let way = self.way.as_ref()?;
        let beside = self.lanes.beside(&way.middle)?;
        if !beside.is_even {
            return None;
        }
        let of = |net: usize| {
            let lane = if net == 0 {
                way.begin.lane
            } else {
                1 - way.begin.lane
            };
            let mut line = way.begin.lines[net].clone();
            line.extend(&beside.lines[lane]);
            if let Some(end) = &way.end {
                line.extend(end.lines[net].iter().rev());
            }
            straightened(line)
        };
        Some([of(0), of(1)])
    }

    /// Where the middle is at its end.
    fn end(&self) -> Option<Point> {
        self.way.as_ref()?.middle.last().copied()
    }
}

/// The same way without points on it that are no corners.
fn straightened(line: Vec<Point>) -> Vec<Point> {
    let mut corners: Vec<Point> = Vec::new();
    for point in line {
        if corners.last() == Some(&point) {
            continue;
        }
        while let [.., before, last] = corners[..]
            && heading(before, last) == heading(last, point)
        {
            corners.pop();
        }
        corners.push(point);
    }
    corners
}

impl State {
    fn last(&self) -> &Stretch {
        &self.stretches[self.stretches.len() - 1]
    }

    /// The same with another way for the last stretch.
    fn with(&self, stretch: Stretch) -> Self {
        let mut state = self.clone();
        state.stretches.pop();
        state.stretches.push(stretch);
        state
    }
}

impl PairRoute {
    fn last(&self) -> &State {
        &self.states[self.states.len() - 1]
    }

    /// The name of the signal, such as `USB_D` for `USB_D+` and `USB_D-`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What was pushed aside for it.
    pub(super) fn shoved(&self) -> &Shoved {
        &self.last().shoved
    }

    /// The layer that it goes on on.
    pub(super) fn layer(&self) -> Layer {
        self.last().last().layer
    }

    /// Where it goes on from: the middle between both.
    pub fn end(&self) -> Point {
        let last = self.last().last();
        last.end().unwrap_or_else(|| middle_of(last.from))
    }

    /// Takes back the last place. Returns the layer that it goes on on, or
    /// nothing if only the beginning was there.
    pub(super) fn step_back(&mut self) -> Option<Layer> {
        if self.states.len() < 2 {
            return None;
        }
        self.states.pop();
        Some(self.layer())
    }

    /// The same with one place more.
    fn then(&self, state: State) -> Self {
        let mut route = self.clone();
        route.states.push(state);
        route
    }
}

fn middle_of([one, two]: [Point; 2]) -> Point {
    Blob::line(one, two, 0).middle()
}

/// One way of a pair to a goal, before it is looked at whether there is room.
struct Candidate {
    begin: Gate,
    /// The way of the middle as far as it is fixed.
    middle: Vec<Point>,
    /// Where the middle comes to.
    to: Point,
    end: Option<Gate>,
    /// How it goes straight there.
    leg: Leg,
    cost: i64,
}

impl BoardEditor {
    /// The number of a net of a pair, the pair and which of its nets it is.
    fn pair_at(&self, net: u32) -> Option<(&str, [u32; 2], usize)> {
        let mut pairs = self.scene.metal.demands().pairs().iter();
        pairs.find_map(|pair| {
            let side = pair.nets.iter().position(|own| *own == net)?;
            Some((&*pair.name, pair.nets, side))
        })
    }

    /// The place where something of a net is on a layer that is the nearest to
    /// a point, and where a track can go to.
    fn place_near(&self, net: u32, layer: Layer, at: Point) -> Option<Point> {
        let metal = &self.scene.metal;
        let layer = metal.layer_number(layer);
        let copper = metal.copper.iter();
        let own = copper.filter(|copper| copper.net == Some(net) && copper.layers.has(layer));
        let places = own.flat_map(|copper| match copper.owner {
            Owner::Land(..) | Owner::Via(_) => {
                let middle = copper.blob.middle();
                let is_on = copper.blob.distance(middle) <= 0.0;
                vec![if is_on { middle } else { copper.blob.core[0] }]
            }
            Owner::Track(_) => copper.blob.core.clone(),
            _ => Vec::new(),
        });
        places.min_by(|a, b| distance(*a, at).total_cmp(&distance(*b, at)))
    }

    /// How wide the tracks of a pair are, and how they go side by side.
    fn lanes_of(&self, project: &Project, net: &str, layer: Layer) -> (i64, Lanes) {
        let layers = Layers::only(&project.board, layer);
        let sizes = self.sizes(Kind::Track, Some(net), &[], layers);
        let width = self.width.unwrap_or(sizes.width_in_pair());
        (width, Lanes::new(width + sizes.gap_in_pair()))
    }

    /// Begins to lead the pair whose net is at a point.
    ///
    /// # Errors
    ///
    /// Says so if there is none.
    pub(super) fn begin_pair(
        &mut self,
        project: &Project,
        at: Point,
        reach: i64,
    ) -> Result<PairRoute, String> {
        let nothing = || "There is no pair of nets here, such as D+ and D-".to_string();
        let is_in_pair = |net: Option<u32>| net.is_some_and(|net| self.pair_at(net).is_some());
        let target = self.target(at, reach, |copper| is_in_pair(copper.net));
        let metal = &self.scene.metal;
        let (net, layers) = target.on.ok_or_else(nothing)?;
        let number = net.and_then(|net| metal.net(&net)).ok_or_else(nothing)?;
        let (name, numbers, side) = self.pair_at(number).ok_or_else(nothing)?;
        let on = |layer: &Layer| {
            if !layers.has(metal.layer_number(*layer)) {
                return None;
            }
            let other = self.place_near(numbers[1 - side], *layer, target.at)?;
            Some((*layer, other))
        };
        let found = [self.layer].iter().chain(&self.layers).find_map(on);
        let (layer, other) = found.ok_or_else(nothing)?;
        let nets = numbers.map(|net| metal.nets[net as usize].clone());
        let (width, lanes) = self.lanes_of(project, &nets[0], layer);
        let from = if side == 0 {
            [target.at, other]
        } else {
            [other, target.at]
        };
        let route = PairRoute {
            name: name.to_string(),
            nets,
            states: vec![State {
                stretches: vec![Stretch {
                    layer,
                    from,
                    width,
                    lanes,
                    way: None,
                    has_vias: false,
                }],
                shoved: Arc::default(),
            }],
        };
        self.set_layer(layer);
        Ok(route)
    }

    /// The pair as it is after a click at a point, whether that ends it, and
    /// why it cannot go there, if it cannot.
    pub(super) fn pair_led(
        &self,
        project: &Project,
        route: &PairRoute,
        at: Point,
        reach: i64,
    ) -> (PairRoute, bool, Option<String>) {
        let metal = &self.scene.metal;
        let numbers = route.nets.each_ref().map(|net| metal.net(net));
        let last = route.last().last();
        let layer = metal.layer_number(last.layer);
        let target = self.target(at, reach, |copper| {
            copper.layers.has(layer) && copper.net.is_some() && numbers.contains(&copper.net)
        });
        let places = target.on.as_ref().and_then(|(net, _)| {
            let side = usize::from(net.as_deref() != Some(&*route.nets[0]));
            let other = self.place_near(numbers[1 - side]?, last.layer, target.at)?;
            Some(if side == 0 {
                [target.at, other]
            } else {
                [other, target.at]
            })
        });
        // Where it began it does not end.
        let places = places.filter(|places| {
            let begun = last.from;
            !places.iter().any(|place| begun.contains(place))
        });
        if places.is_none() && target.at == route.end() {
            return (route.clone(), false, None);
        }
        let is_end = places.is_some();
        let goal = places.map_or(Goal::Point(target.at), Goal::Places);
        let (state, clash) = self.pair_to(project, route, &goal);
        match state {
            Some(state) => (route.then(state), is_end && clash.is_none(), clash),
            None => (route.clone(), false, clash),
        }
    }

    /// How far a pair is when it goes on to a goal, and why it cannot, if it
    /// cannot.
    fn pair_to(
        &self,
        project: &Project,
        route: &PairRoute,
        goal: &Goal,
    ) -> (Option<State>, Option<String>) {
        let mut moved = self.moved(project, route.shoved());
        let left = Cell::new(ALL_TRIES);
        let all = Ground::with(&self.scene, &moved, Whom::All);
        let straight = self.pair_straight(project, &all, route, goal);
        if let (_, None) = straight {
            return straight;
        }
        if self.mode == RouteMode::Push {
            for _ in 0..MOST_ROUNDS {
                let ground = Ground::with(&self.scene, &moved, Whom::Firm);
                let mut found = self.pair_straight(project, &ground, route, goal);
                if found.1.is_some() {
                    let around = self.pair_around(project, &ground, route, goal, &left);
                    found = (around, None);
                }
                let Some(mut state) = found.0 else {
                    break;
                };
                let new = self.pair_forms(project, route, &state.stretches);
                match self.shoved(project, new, &moved, &left) {
                    Ok(shoved) => {
                        state.shoved = Arc::new(shoved);
                        return (Some(state), None);
                    }
                    Err(stuck) => {
                        let before = moved.stuck.len();
                        moved.stuck.extend(stuck);
                        if moved.stuck.len() == before || left.get() == 0 {
                            break;
                        }
                    }
                }
            }
        }
        if self.mode != RouteMode::Stop {
            let moved = self.moved(project, route.shoved());
            let ground = Ground::with(&self.scene, &moved, Whom::All);
            let around = self.pair_around(project, &ground, route, goal, &left);
            if around.is_some() {
                return (around, None);
            }
        }
        straight
    }

    /// The gates from two places for which there is room, one for each
    /// direction and side.
    fn open_gates(
        &self,
        project: &Project,
        ground: &Ground,
        route: &PairRoute,
        stretch: &Stretch,
        from: [Point; 2],
        only: Option<u8>,
    ) -> Vec<Gate> {
        let least = self.least_between(project, route, stretch.layer);
        let has_room = |gate: &Gate| {
            let new =
                [0, 1].map(|net| self.planned(project, route, stretch, net, &gate.lines[net]));
            let mut pairs = new[0]
                .iter()
                .flat_map(|one| new[1].iter().map(move |two| (one, two)));
            pairs.all(|(one, two)| one.blob.gap(&two.blob).width >= least)
                && new.iter().flatten().all(|planned| ground.has_room(planned))
        };
        let headings = (0..8).filter(|heading| only.is_none_or(|only| only == *heading));
        let ways = headings.flat_map(|heading| {
            let sides = sides(from, heading).iter();
            sides.map(move |lane| (heading, *lane))
        });
        let mut found: Vec<Gate> = ways
            .filter_map(|(heading, lane)| {
                gates(from, stretch.lanes, heading, lane).find(|gate| has_room(gate))
            })
            .collect();
        found.sort_by_key(|gate| gate.cost);
        found
    }

    /// How near the tracks of both nets may be, less what is lost by rounding.
    fn least_between(&self, project: &Project, route: &PairRoute, layer: Layer) -> f64 {
        let layers = Layers::only(&project.board, layer);
        let demands = self.scene.metal.demands();
        let [one, two] =
            (route.nets.each_ref()).map(|net| demands.case_of(Kind::Track, Some(net), &[], layers));
        let wanted = demands.between(Quantity::Clearance, &one, &two, layers);
        wanted.least as f64 - crate::check::SLACK
    }

    /// The lines of one net of a stretch as copper that is not there yet.
    fn planned(
        &self,
        project: &Project,
        route: &PairRoute,
        stretch: &Stretch,
        net: usize,
        line: &[Point],
    ) -> Vec<Planned> {
        let blob = |from: Point, to: Point| Blob::line(from, to, stretch.width);
        let blobs = match line {
            [only] => vec![blob(*only, *only)],
            _ => (line.windows(2))
                .map(|part| blob(part[0], part[1]))
                .collect(),
        };
        let blobs = blobs.into_iter().map(|blob| Planned {
            kind: Barred::Tracks,
            blob,
            drill: None,
            layers: Layers::only(&project.board, stretch.layer),
            net: self.scene.metal.net(&route.nets[net]),
        });
        blobs.collect()
    }

    /// The ways to a goal that go straight there, the shortest first.
    fn candidates(
        &self,
        project: &Project,
        ground: &Ground,
        route: &PairRoute,
        goal: &Goal,
    ) -> Vec<Candidate> {
        let last = route.last().last();
        let begins: Vec<(Gate, Vec<Point>, u8)> = match &last.way {
            Some(way) => {
                let end = way.middle.windows(2).last();
                let heading = end.and_then(|part| heading(part[0], part[1]));
                let heading = heading.unwrap_or(way.begin.heading);
                vec![(way.begin.clone(), way.middle.clone(), heading)]
            }
            None => {
                let gates = self.open_gates(project, ground, route, last, last.from, None);
                let begins = gates.into_iter().map(|gate| {
                    let middle = vec![gate.at, gate.beyond(last.lanes)];
                    let heading = gate.heading;
                    (gate, middle, heading)
                });
                begins.collect()
            }
        };
        let ends: Vec<(Point, Option<Gate>)> = match goal {
            Goal::Point(to) => vec![(*to, None)],
            Goal::Places(places) => {
                let gates = self.open_gates(project, ground, route, last, *places, None);
                let ends = gates.into_iter();
                ends.map(|gate| (gate.beyond(last.lanes), Some(gate)))
                    .collect()
            }
            Goal::Vias(at) => {
                let apart = self.vias_apart(project, route, *at);
                let ways = (0..8).flat_map(|heading| {
                    let places = apart.at(*at, heading);
                    [places, [places[1], places[0]]].map(|places| (places, heading))
                });
                let gates = ways.flat_map(|(places, heading)| {
                    self.open_gates(project, ground, route, last, places, Some(heading))
                });
                let ends = gates.map(|gate| (gate.beyond(last.lanes), Some(gate)));
                ends.collect()
            }
        };
        let mut found = Vec::new();
        for (begin, middle, before) in &begins {
            let Some(from) = middle.last().copied() else {
                continue;
            };
            for (to, end) in &ends {
                // From the other end the sides are the other way around.
                if end.as_ref().is_some_and(|end| end.lane == begin.lane) {
                    continue;
                }
                let after = end.as_ref().map(|end| (end.heading + 4) % 8);
                let mut legs = [self.straight_first, !self.straight_first]
                    .map(|first| bend(from, *to, first))
                    .to_vec();
                legs.dedup();
                for bend in legs {
                    let points = [Some(from), bend, Some(*to)];
                    let points: Vec<Point> = points.into_iter().flatten().collect();
                    let mut cost = begin.cost + end.as_ref().map_or(0, |end| end.cost);
                    let mut own = Some(*before);
                    for part in points.windows(2) {
                        let next = heading(part[0], part[1]);
                        cost += length(part[0], part[1]) + corners_of(own, next);
                        own = next.or(own);
                    }
                    cost += corners_of(own, after);
                    found.push(Candidate {
                        begin: begin.clone(),
                        middle: middle.clone(),
                        to: *to,
                        end: end.clone(),
                        leg: Leg { bend, to: *to },
                        cost,
                    });
                }
            }
        }
        found.sort_by_key(|candidate| candidate.cost);
        found.truncate(MOST_WAYS);
        found
    }

    /// How far a pair is when it takes a way along these legs.
    fn along(&self, route: &PairRoute, way: &Candidate, legs: &[Leg], goal: &Goal) -> State {
        let last = route.last().last();
        let mut middle = way.middle.clone();
        for leg in legs {
            middle.extend(leg.bend);
            middle.push(leg.to);
        }
        middle.extend(way.end.as_ref().map(|end| end.at));
        route.last().with(Stretch {
            way: Some(Way {
                begin: way.begin.clone(),
                middle,
                end: way.end.clone(),
            }),
            has_vias: matches!(goal, Goal::Vias(_)),
            ..last.clone()
        })
    }

    /// The shortest way to a goal that goes straight there, or else the first
    /// one and why there is no room for it.
    fn pair_straight(
        &self,
        project: &Project,
        ground: &Ground,
        route: &PairRoute,
        goal: &Goal,
    ) -> (Option<State>, Option<String>) {
        let mut first = None;
        for way in self.candidates(project, ground, route, goal) {
            let state = self.along(route, &way, &[way.leg], goal);
            match self.pair_clash(project, ground, route, &state) {
                None => return (Some(state), None),
                Some(clash) => {
                    first.get_or_insert((Some(state), Some(clash)));
                }
            }
        }
        first.unwrap_or_else(|| (None, Some("There is no room for two tracks".to_string())))
    }

    /// The shortest way to a goal around what is in the way, if there is one.
    fn pair_around(
        &self,
        project: &Project,
        ground: &Ground,
        route: &PairRoute,
        goal: &Goal,
        left: &Cell<usize>,
    ) -> Option<State> {
        let last = route.last().last();
        let mut best: Option<(i64, State)> = None;
        // With more room there can be a way where corners need it.
        for more in [0, last.lanes.away] {
            let probe = |points: &[Point]| self.pair_hurdles(project, ground, route, points, more);
            let mut ways = self.candidates(project, ground, route, goal);
            // Both legs of a candidate lead from and to the same.
            ways.dedup_by(|next, way| {
                (next.middle == way.middle) && next.to == way.to && next.cost >= way.cost
            });
            for way in ways.into_iter().take(MOST_WALKS) {
                let is_longer = |(cost, _): &(i64, State)| *cost <= way.cost;
                if best.as_ref().is_some_and(is_longer) || left.get() == 0 {
                    break;
                }
                let mut walk = Walk::new(&probe);
                walk.most = walk.most.min(left.get());
                walk.straight_first = self.straight_first;
                let (Some(from), Some(part)) = (way.middle.last(), way.middle.windows(2).last())
                else {
                    continue;
                };
                walk.heading = heading(part[0], part[1]);
                walk.ending = way.end.as_ref().map(|end| (end.heading + 4) % 8);
                let to = match goal {
                    Goal::Point(to) => walk.nearest(*to),
                    _ => Some(way.to),
                };
                let legs = to.and_then(|to| walk.find(*from, to));
                left.set(left.get().saturating_sub(walk.tries));
                let Some(legs) = legs else {
                    continue;
                };
                let state = self.along(route, &way, &legs, goal);
                if self.pair_clash(project, ground, route, &state).is_some() {
                    continue;
                }
                let cost = way_cost(&way, &legs);
                if best.as_ref().is_none_or(|(known, _)| cost < *known) {
                    best = Some((cost, state));
                }
            }
            if best.is_some() {
                break;
            }
        }
        best.map(|(_, state)| state)
    }

    /// What is in the way of both lines next to a way of the middle, or next
    /// to a point of it.
    fn pair_hurdles(
        &self,
        project: &Project,
        ground: &Ground,
        route: &PairRoute,
        points: &[Point],
        more: i64,
    ) -> Vec<Hurdle> {
        let last = route.last().last();
        let away = last.lanes.away + more;
        let Some(beside) = last.lanes.beside(points) else {
            // Both nets are around a point, whichever side they are on. What
            // belongs to one of them is not in the way.
            let dots = [0, 1].map(|net| {
                let mut dot = self.planned(project, route, last, net, &points[..1]);
                for planned in &mut dot {
                    planned.blob = planned.blob.inflated(away);
                }
                dot
            });
            let [one, two] = dots.map(|dot| hurdles_of(ground, &dot, points[0], 0));
            return one
                .into_iter()
                .filter(|hurdle| two.contains(hurdle))
                .collect();
        };
        let lines = beside.lines.iter().enumerate();
        let first = last.way.as_ref().map_or(0, |way| way.begin.lane);
        let planned = lines.flat_map(|(lane, line)| {
            let net = usize::from(lane != first);
            self.planned(project, route, last, net, line)
        });
        hurdles_of(ground, &planned.collect::<Vec<_>>(), points[0], away)
    }

    /// What stretches are made of.
    fn pair_forms(
        &self,
        project: &Project,
        route: &PairRoute,
        stretches: &[Stretch],
    ) -> Vec<(Form, Planned)> {
        let mut forms = Vec::new();
        for stretch in stretches {
            let Some(lines) = stretch.lines() else {
                continue;
            };
            for (line, net) in lines.iter().zip(&route.nets) {
                for part in line.windows(2) {
                    let track = Track {
                        from: part[0],
                        to: part[1],
                        width: stretch.width,
                        layer: stretch.layer,
                        net: Some(net.clone()),
                    };
                    let planned = self.scene.planned_track(project, &track);
                    forms.push((Form::Track(track), planned));
                }
                let end = line.last().filter(|_| stretch.has_vias);
                forms.extend(end.map(|at| {
                    let sizes = self.via_sizes(project, Some(net), *at);
                    let via = Via {
                        at: *at,
                        size: sizes.via,
                        drill: sizes.drill,
                        net: Some(net.clone()),
                        ..Via::default()
                    };
                    let planned = self.scene.planned_via(project, &via);
                    (Form::Via(via), planned)
                }));
            }
        }
        forms
    }

    /// Why the last stretch of a pair cannot be where it is, if it cannot.
    fn pair_clash(
        &self,
        project: &Project,
        ground: &Ground,
        route: &PairRoute,
        state: &State,
    ) -> Option<String> {
        if state.last().lines().is_none() {
            return Some("There is no room for two tracks to turn".to_string());
        }
        let count = state.stretches.len();
        let new = self.pair_forms(project, route, &state.stretches[count - 1..]);
        let clash = new
            .iter()
            .find_map(|(_, planned)| ground.clash(project, planned));
        if clash.is_some() {
            return clash;
        }
        let all = self.pair_forms(project, route, &state.stretches);
        let numbers = (route.nets.each_ref()).map(|net| self.scene.metal.net(net));
        numbers.into_iter().find_map(|number| {
            let others = all.iter().filter(|(_, planned)| planned.net != number);
            let loose = others.map(|(form, planned)| {
                Loose::new(&self.scene, None, form.clone(), planned.clone(), true)
            });
            let drawn = Moved {
                loose: loose.enumerate().collect(),
                ..Moved::default()
            };
            let ground = Ground::with(&self.scene, &drawn, Whom::Settled);
            let own = new.iter().filter(|(_, planned)| planned.net == number);
            own.into_iter()
                .find_map(|(_, planned)| ground.clash(project, planned))
        })
    }

    /// How far the two vias of a pair are from each other.
    fn vias_apart(&self, project: &Project, route: &PairRoute, at: Point) -> Lanes {
        let sizes = self.via_sizes(project, Some(&route.nets[0]), at);
        let layers = Layers::all(&project.board);
        let demands = self.scene.metal.demands();
        let [one, two] = (route.nets.each_ref())
            .map(|net| demands.case_of(Kind::Via, Some(net), &[Blob::dot(at, 0)], layers));
        let between = |quantity| demands.between(quantity, &one, &two, layers).least;
        let copper = sizes.via + between(Quantity::Clearance);
        let holes = sizes.drill + between(Quantity::HoleGap);
        let hole = (sizes.drill + sizes.via) / 2 + between(Quantity::HoleClearance);
        // The tracks come between them.
        Lanes::new(copper.max(holes).max(hole))
    }

    /// Lets a pair go on on another layer: it is led to a point, and two vias
    /// are put there.
    pub(super) fn pair_to_layer(
        &self,
        project: &Project,
        route: &PairRoute,
        at: Point,
        reach: i64,
        layer: Layer,
    ) -> Result<PairRoute, String> {
        let last = route.last().last();
        let metal = &self.scene.metal;
        let next = |from: [Point; 2]| {
            let (width, lanes) = self.lanes_of(project, &route.nets[0], layer);
            Stretch {
                layer,
                from,
                width,
                lanes,
                way: None,
                has_vias: false,
            }
        };
        if last.way.is_none() {
            // What it begins at can be on both layers.
            let number = metal.layer_number(layer);
            let is_there = |place: usize| {
                let own = metal.net(&route.nets[place]);
                let near = metal.copper_near(&Blob::dot(last.from[place], 0).area(), 0);
                near.into_iter().any(|copper| {
                    let copper = &metal.copper[copper];
                    copper.net == own
                        && copper.layers.has(number)
                        && copper.blob.distance(last.from[place]) <= 0.0
                })
            };
            if is_there(0) && is_there(1) {
                let mut route = route.clone();
                let state = route.last().with(next(last.from));
                route.states.pop();
                route.states.push(state);
                return Ok(route);
            }
        }
        let target = self.target(at, reach, |_| false);
        let (state, clash) = self.pair_to(project, route, &Goal::Vias(target.at));
        if let Some(clash) = clash {
            return Err(clash);
        }
        let mut state = state.unwrap_or_else(|| route.last().clone());
        let lines = state.last().lines();
        let ends = lines.and_then(|[one, two]| Some([*one.last()?, *two.last()?]));
        if let Some(ends) = ends {
            state.stretches.push(next(ends));
        }
        Ok(route.then(state))
    }

    /// What puts a pair on the board, if there is anything of it.
    pub(super) fn pair_step(&self, project: &Project, route: &PairRoute) -> Option<Step> {
        let state = route.last();
        let forms = self.pair_forms(project, route, &state.stretches);
        let new = forms.into_iter().map(|(form, _)| match form {
            Form::Track(track) => Object::Track(track),
            Form::Via(via) => Object::Via(via),
        });
        let new = new.map(|object| Command::Add(Id::new_v4(), object));
        // Others make room before it is there.
        let others = route.shoved().clone().commands();
        let commands: Vec<Command> = others.chain(new).collect();
        (!commands.is_empty()).then(|| Step {
            name: format!("Route pair {}", route.name),
            commands,
        })
    }

    /// What is shown of a pair.
    pub(super) fn pair_marks(&self, project: &Project, route: &PairRoute) -> Vec<Mark> {
        let forms = self.pair_forms(project, route, &route.last().stretches);
        let marks = forms.into_iter().flat_map(|(form, planned)| match form {
            Form::Track(track) => vec![track_mark(&track)],
            Form::Via(_) => via_marks(planned.blob, planned.drill).collect(),
        });
        marks.collect()
    }
}

/// How long a way along these legs is, with its corners.
fn way_cost(way: &Candidate, legs: &[Leg]) -> i64 {
    let mut points = way.middle.clone();
    for leg in legs {
        points.extend(leg.bend);
        points.push(leg.to);
    }
    let first = way.middle.len().saturating_sub(2);
    let mut cost = way.begin.cost + way.end.as_ref().map_or(0, |end| end.cost);
    let mut before = None;
    for (number, part) in points[first..].windows(2).enumerate() {
        let own = heading(part[0], part[1]);
        // The first part was there before.
        if number > 0 {
            cost += length(part[0], part[1]) + corners_of(before, own);
        }
        before = own.or(before);
    }
    cost + corners_of(before, way.end.as_ref().map(|end| (end.heading + 4) % 8))
}
