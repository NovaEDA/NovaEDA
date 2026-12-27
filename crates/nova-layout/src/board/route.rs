//! Leading a track from one place to another.

use std::cell::Cell;
use std::cmp::Reverse;
use std::sync::Arc;

use nova_core::{
    Barred, Command, Id, Kind, Layer, Object, Point, Project, Sizes, Track, Via, distance,
    is_inside, snap,
};

use super::push::{ALL_TRIES, Shoved};
use super::room::{Form, Ground, Planned, Whom};
use super::walk::{Hurdle, Leg, MOST_HURDLES, Walk, heading, length};
use super::{BoardEditor, BoardTool, Step};
use crate::{Blob, Copper, Figure, Film, Layers, Mark, Owner, track_mark};

/// What a track does where something is in its way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RouteMode {
    /// It does not go there.
    Stop,
    /// It goes around that on the shortest way.
    #[default]
    Around,
    /// It pushes other tracks and vias aside, and goes around what cannot be
    /// moved.
    Push,
}

/// What came of pushing others aside.
enum Pushed {
    /// They were.
    Aside(Route),
    /// They have no room.
    NoRoom,
    /// Even without them there is no way.
    NoWay,
}

/// How often a track is led anew after something could not be pushed aside.
pub(super) const MOST_ROUNDS: usize = 12;

/// A track that is being led from place to place, with the vias on its way.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    /// The net of what it began on, or of what it came to.
    net: Option<String>,
    /// The places that are fixed, of which there is always one.
    stops: Vec<Stop>,
}

/// A place that a route goes through.
#[derive(Debug, Clone, PartialEq)]
struct Stop {
    at: Point,
    /// Where the way to it bends.
    bend: Option<Point>,
    /// The width of the way to it.
    width: i64,
    /// The layer on which it goes on.
    layer: Layer,
    /// Whether a via leads to that layer.
    has_via: bool,
    /// Whether the user has put it there. The others only lead around what is
    /// in the way.
    is_set: bool,
    /// What was pushed aside for the route up to here.
    shoved: Arc<Shoved>,
}

impl Route {
    fn last(&self) -> &Stop {
        &self.stops[self.stops.len() - 1]
    }

    /// What was pushed aside for it.
    pub(super) fn shoved(&self) -> &Shoved {
        &self.last().shoved
    }

    /// The net that it is of.
    pub fn net(&self) -> Option<&str> {
        self.net.as_deref()
    }

    /// Where it goes on from.
    pub fn end(&self) -> Point {
        self.last().at
    }

    /// The layer that it goes on on.
    pub(super) fn layer(&self) -> Layer {
        self.last().layer
    }

    /// How many places are fixed on its way.
    pub(super) fn len(&self) -> usize {
        self.stops.len()
    }

    /// The places that are fixed, each with the layers that it is on.
    pub(super) fn places(&self) -> impl Iterator<Item = (Point, Layer)> {
        let before = self.stops.windows(2).map(|two| (two[1].at, two[0].layer));
        let after = self.stops.iter().map(|stop| (stop.at, stop.layer));
        before.chain(after)
    }

    /// How long all of it is.
    pub(super) fn long(&self) -> i64 {
        let ends = self.stops.iter().zip(&self.stops[1..]);
        let parts = ends.map(|(from, to)| {
            let corner = to.bend.unwrap_or(to.at);
            length(from.at, corner).saturating_add(length(corner, to.at))
        });
        parts.fold(0, i64::saturating_add)
    }

    /// The same when it goes on on another layer, to which a via leads or
    /// what is there.
    pub(super) fn on_layer(&self, layer: Layer, with_via: bool) -> Route {
        let mut route = self.clone();
        if let Some(last) = route.stops.last_mut() {
            last.has_via |= with_via;
            last.layer = layer;
        }
        route
    }

    /// Takes back the last stop. Returns the layer that it goes on on, or
    /// nothing if only the beginning was there.
    pub(super) fn step_back(&mut self) -> Option<Layer> {
        if self.stops.len() < 2 {
            return None;
        }
        self.stops.pop();
        while !self.last().is_set {
            self.stops.pop();
        }
        Some(self.last().layer)
    }

    /// The tracks up to each stop. Those that go straight on are one.
    fn tracks(&self) -> Vec<Track> {
        let mut tracks: Vec<Track> = Vec::new();
        for (from, to) in self.stops.iter().zip(&self.stops[1..]) {
            let corner = to.bend.unwrap_or(to.at);
            for (start, end) in [(from.at, corner), (corner, to.at)] {
                if start == end {
                    continue;
                }
                let track = Track {
                    from: start,
                    to: end,
                    width: to.width,
                    layer: from.layer,
                    net: self.net.clone(),
                };
                match tracks.last_mut() {
                    Some(last) if goes_on(last, &track) => last.to = end,
                    _ => tracks.push(track),
                }
            }
        }
        tracks
    }

    /// Keeps what was pushed aside for all of it.
    fn push_aside(&mut self, shoved: Shoved) {
        let shoved = Arc::new(shoved);
        if let Some(last) = self.stops.last_mut() {
            last.shoved = shoved;
        }
    }

    /// The places of its vias.
    fn vias(&self) -> impl Iterator<Item = Point> {
        self.stops
            .iter()
            .filter(|stop| stop.has_via)
            .map(|stop| stop.at)
    }
}

/// The lines from each point to the next one, or one point alone.
pub(super) fn lines(points: &[Point]) -> Vec<Blob> {
    match points {
        [only] => vec![Blob::dot(*only, 0)],
        _ => (points.windows(2))
            .map(|ends| Blob::line(ends[0], ends[1], 0))
            .collect(),
    }
}

/// The corners around what is in the way of planned copper and nearest to a
/// point, the nearest first. They are farther away by `more` than they have to
/// be.
pub(super) fn hurdles_of(
    ground: &Ground,
    planned: &[Planned],
    at: Point,
    more: i64,
) -> Vec<Hurdle> {
    let blockers = planned.iter().flat_map(|planned| {
        let blockers = ground.blockers(planned).into_iter();
        blockers.map(move |blocker| (blocker.blob.distance(at), blocker, planned))
    });
    let mut blockers: Vec<_> = blockers.collect();
    blockers.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut found = Vec::new();
    for (_, blocker, planned) in blockers {
        let mut hurdles: Vec<(f64, Hurdle)> = (blocker.hurdles(planned, more))
            .map(|(blob, hurdle)| (blob.distance(at), hurdle))
            .collect();
        hurdles.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.extend(hurdles.into_iter().map(|(_, hurdle)| hurdle));
        if found.len() >= MOST_HURDLES {
            break;
        }
    }
    found
}

pub(super) fn delta(from: Point, to: Point) -> Point {
    Point {
        x: to.x.saturating_sub(from.x).max(-i64::MAX),
        y: to.y.saturating_sub(from.y).max(-i64::MAX),
    }
}

/// Whether a track goes on in the direction of the one before it.
fn goes_on(before: &Track, track: &Track) -> bool {
    let way = |track: &Track| {
        // Every track goes along the grid or halfway between.
        let Point { x, y } = delta(track.from, track.to);
        (x.signum(), y.signum())
    };
    (before.to, before.layer, before.width) == (track.from, track.layer, track.width)
        && way(before) == way(track)
}

/// Where a way from one point to another bends, so that one part goes along
/// the grid and the other halfway between. It is the first part that goes
/// along the grid if `straight_first`.
pub(super) fn bend(from: Point, to: Point, straight_first: bool) -> Option<Point> {
    let Point { x, y } = delta(from, to);
    let slanted = x.abs().min(y.abs());
    if slanted == 0 || x.abs() == y.abs() {
        return None;
    }
    let (slanted_x, slanted_y) = (slanted * x.signum(), slanted * y.signum());
    Some(match straight_first {
        true => Point {
            x: to.x - slanted_x,
            y: to.y - slanted_y,
        },
        false => Point {
            x: from.x + slanted_x,
            y: from.y + slanted_y,
        },
    })
}

/// Where the pointer leads to.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Target {
    pub at: Point,
    /// The net and the layers of the copper that is there.
    pub on: Option<(Option<String>, Layers)>,
}

impl BoardEditor {
    /// The copper of the board within `reach` of a point that is most likely
    /// meant, and the point of it that a track goes to.
    pub(super) fn target(
        &self,
        at: Point,
        reach: i64,
        is_meant: impl Fn(&Copper) -> bool,
    ) -> Target {
        let on_grid = snap(at, self.grid);
        let metal = &self.scene.metal;
        let own = metal.layer_number(self.layer);
        let area = Blob::dot(at, 0).area();
        let near = metal.copper_near(&area, reach).into_iter();
        let near = near.filter_map(|number| {
            let copper = &metal.copper[number];
            let away = copper.blob.distance(at);
            let kind = match copper.owner {
                Owner::Land(..) | Owner::Via(_) => 0,
                Owner::Track(_) => 1,
                _ => 2,
            };
            let rank = (!copper.layers.has(own), away > 0.0, kind);
            (away <= reach as f64 && is_meant(copper)).then_some((rank, away, number))
        });
        let nearest = near.min_by(|a, b| (a.0.cmp(&b.0)).then(a.1.total_cmp(&b.1)));
        let Some((.., number)) = nearest else {
            return Target {
                at: on_grid,
                on: None,
            };
        };
        let copper = &metal.copper[number];
        let net = copper.net.map(|net| metal.nets[net as usize].clone());
        Target {
            at: anchor(copper, at, on_grid, reach),
            on: Some((net, copper.layers)),
        }
    }

    /// How the copper of a net is drawn: as the rules say, or as wide as the
    /// user wants it.
    pub(super) fn sizes(
        &self,
        kind: Kind,
        net: Option<&str>,
        form: &[Blob],
        layers: Layers,
    ) -> Sizes {
        let demands = self.scene.metal.demands();
        let case = demands.case_of(kind, net, form, layers);
        let sizes = demands.sizes(&case, layers);
        Sizes {
            width: self.width.unwrap_or(sizes.width),
            ..sizes
        }
    }

    /// The sizes of a via of a net at a place.
    pub(super) fn via_sizes(&self, project: &Project, net: Option<&str>, at: Point) -> Sizes {
        let layers = Layers::all(&project.board);
        let sizes = |size: i64| {
            let form = [Blob::dot(at, size / 2)];
            self.sizes(Kind::Via, net, &form, layers)
        };
        // How large it is can say whether it is in an area.
        sizes(sizes(0).via)
    }

    /// Begins a route at a point, on a layer of what is there.
    pub(super) fn begin_route(&mut self, project: &Project, at: Point, reach: i64) -> Route {
        let target = self.target(at, reach, |_| true);
        let net = match target.on {
            Some((net, layers)) => {
                let metal = &self.scene.metal;
                let is_there = |layer: &Layer| layers.has(metal.layer_number(*layer));
                if !is_there(&self.layer)
                    && let Some(layer) = self.layers.iter().copied().find(is_there)
                {
                    self.set_layer(layer);
                }
                net
            }
            None => self.net_of_zone(project, target.at),
        };
        Route {
            net,
            stops: vec![Stop {
                at: target.at,
                bend: None,
                width: 0,
                layer: self.layer,
                has_via: false,
                is_set: true,
                shoved: Arc::default(),
            }],
        }
    }

    /// The net of the zone whose copper is at a point, first of all on the
    /// layer that is worked on. One that has no copper there yet will do, as
    /// it may be this that connects it.
    pub(super) fn net_of_zone(&self, project: &Project, at: Point) -> Option<String> {
        let on = self.scene.fills.iter().filter(|fill| fill.has(at));
        if let Some(fill) = on.min_by_key(|fill| (fill.layer != self.layer, fill.layer)) {
            return Some(self.scene.metal.nets[fill.net? as usize].clone());
        }
        let zones = project.board.zones.values();
        let on = zones.filter(|zone| is_inside(at, &zone.contour.points()));
        let zone =
            on.min_by_key(|zone| (!zone.layers.contains(&self.layer), Reverse(zone.rank)))?;
        zone.net.clone()
    }

    /// The route as it is after a click at a point, whether that ends it, and
    /// why it cannot go there, if it cannot.
    pub(super) fn led(
        &self,
        project: &Project,
        route: &Route,
        at: Point,
        reach: i64,
    ) -> (Route, bool, Option<String>) {
        let metal = &self.scene.metal;
        let last = route.last();
        let number = route.net.as_deref().and_then(|net| metal.net(net));
        let layer = metal.layer_number(last.layer);
        let target = self.target(at, reach, |copper| {
            copper.layers.has(layer) && (route.net.is_none() || copper.net == number)
        });
        let mut next = route.clone();
        let is_new = target.at != last.at;
        if let Some((net, _)) = &target.on
            && route.net.is_none()
        {
            next.net.clone_from(net);
        }
        let is_changed = next.net != route.net;
        let moved = self.moved(project, route.shoved());
        let ground = Ground::with(&self.scene, &moved, Whom::All);
        let count = |led: &Route| match is_changed {
            true => 0,
            false => led.stops.len() - route.stops.len(),
        };
        let way = |straight_first: bool| {
            let led = self.led_straight(project, &next, &target, straight_first);
            let clash = self.route_clash(project, &ground, &led, count(&led));
            (led, clash)
        };
        let is_end = is_new && target.on.is_some();
        let (led, clash) = way(self.straight_first);
        if clash.is_none() {
            return (led, is_end, None);
        }
        let (other, other_clash) = way(!self.straight_first);
        if other_clash.is_none() {
            return (other, is_end, None);
        }
        let around = || {
            let around =
                self.led_around(project, &ground, &next, &target, &Cell::new(ALL_TRIES))?;
            let clash = self.route_clash(project, &ground, &around, count(&around));
            clash.is_none().then_some(around)
        };
        let found = match self.mode {
            RouteMode::Stop => None,
            RouteMode::Around => around(),
            RouteMode::Push => match self.led_pushing(project, &next, &target, &count) {
                Pushed::Aside(led) => Some(led),
                Pushed::NoRoom => around(),
                Pushed::NoWay => None,
            },
        };
        match found {
            Some(found) => {
                let is_end = is_end && found.end() == target.at;
                (found, is_end, None)
            }
            None => (led, is_end, clash),
        }
    }

    /// The route when it goes on to a target with one bend.
    fn led_straight(
        &self,
        project: &Project,
        route: &Route,
        target: &Target,
        straight_first: bool,
    ) -> Route {
        let leg = Leg {
            bend: bend(route.end(), target.at, straight_first),
            to: target.at,
        };
        self.with_legs(project, route, &[leg])
    }

    /// The route when it goes on to a target and pushes others aside. `count` tells how many of the last
    /// stops of a route are new.
    fn led_pushing(
        &self,
        project: &Project,
        route: &Route,
        target: &Target,
        count: &dyn Fn(&Route) -> usize,
    ) -> Pushed {
        let mut moved = self.moved(project, route.shoved());
        let left = Cell::new(ALL_TRIES);
        for _ in 0..MOST_ROUNDS {
            let ground = Ground::with(&self.scene, &moved, Whom::Firm);
            let is_free = |led: &Route| {
                let clash = self.route_clash(project, &ground, led, count(led));
                clash.is_none()
            };
            let straight = [self.straight_first, !self.straight_first].into_iter();
            let mut straight =
                straight.map(|first| self.led_straight(project, route, target, first));
            let around = || self.led_around(project, &ground, route, target, &left);
            let led = straight.find(is_free).or_else(|| around().filter(is_free));
            let Some(mut led) = led else {
                return match left.get() {
                    0 => Pushed::NoRoom,
                    _ => Pushed::NoWay,
                };
            };
            let new = self.forms(project, &led);
            match self.shoved(project, new, &moved, &left) {
                Ok(shoved) => {
                    led.push_aside(shoved);
                    return Pushed::Aside(led);
                }
                Err(stuck) => {
                    let before = moved.stuck.len();
                    moved.stuck.extend(stuck);
                    if moved.stuck.len() == before {
                        break;
                    }
                }
            }
        }
        Pushed::NoRoom
    }

    /// What a route is made of.
    fn forms(&self, project: &Project, route: &Route) -> Vec<(Form, Planned)> {
        let scene = &self.scene;
        let tracks = route.tracks().into_iter().map(|track| {
            let planned = scene.planned_track(project, &track);
            (Form::Track(track), planned)
        });
        let vias = self.vias_of(project, route).into_iter().map(|via| {
            let planned = scene.planned_via(project, &via);
            (Form::Via(via), planned)
        });
        tracks.chain(vias).collect()
    }

    /// The vias of a route.
    fn vias_of(&self, project: &Project, route: &Route) -> Vec<Via> {
        let mut places: Vec<Point> = route.vias().collect();
        places.dedup();
        let vias = places.into_iter().map(|at| {
            let sizes = self.via_sizes(project, route.net(), at);
            Via {
                at,
                size: sizes.via,
                drill: sizes.drill,
                net: route.net.clone(),
                ..Via::default()
            }
        });
        vias.collect()
    }

    /// A route that goes on along these legs.
    fn with_legs(&self, project: &Project, route: &Route, legs: &[Leg]) -> Route {
        let mut led = route.clone();
        let layer = route.last().layer;
        for (number, leg) in legs.iter().enumerate() {
            let points = [Some(led.end()), leg.bend, Some(leg.to)];
            let points: Vec<Point> = points.into_iter().flatten().collect();
            led.stops.push(Stop {
                at: leg.to,
                bend: leg.bend,
                width: self.width_of(project, route.net(), layer, &lines(&points)),
                layer,
                has_via: false,
                is_set: number + 1 == legs.len(),
                shoved: Arc::clone(&route.last().shoved),
            });
        }
        led
    }

    /// How wide a track along these lines is.
    fn width_of(&self, project: &Project, net: Option<&str>, layer: Layer, form: &[Blob]) -> i64 {
        let layers = Layers::only(&project.board, layer);
        self.sizes(Kind::Track, net, form, layers).width
    }

    /// The route when it goes on to a target around everything that is in the
    /// way, or as near to it as it can. There is none if it cannot get there.
    pub(super) fn led_around(
        &self,
        project: &Project,
        ground: &Ground,
        route: &Route,
        target: &Target,
        left: &Cell<usize>,
    ) -> Option<Route> {
        let last = route.last();
        let net = route.net().and_then(|net| self.scene.metal.net(net));
        let layers = Layers::only(&project.board, last.layer);
        let probe = |points: &[Point]| {
            let form = lines(points);
            let width = self.width_of(project, route.net(), last.layer, &form);
            let planned = form.into_iter().map(|line| Planned {
                kind: Barred::Tracks,
                blob: line.inflated(width / 2),
                drill: None,
                layers,
                net,
            });
            hurdles_of(ground, &planned.collect::<Vec<_>>(), points[0], 0)
        };
        let mut walk = Walk::new(&probe);
        walk.most = walk.most.min(left.get());
        walk.straight_first = self.straight_first;
        let tracks = route.tracks();
        walk.heading = tracks
            .last()
            .and_then(|track| heading(track.from, track.to));
        let to = match target.on {
            Some(_) => target.at,
            None => walk.nearest(target.at)?,
        };
        if to == last.at {
            return None;
        }
        let legs = walk.find(last.at, to);
        left.set(left.get().saturating_sub(walk.tries));
        let legs = legs?;
        Some(self.with_legs(project, route, &legs))
    }

    /// Why a route cannot be where it is, if it cannot. Only what leads to the
    /// last stops is looked at, or all of it if there are none.
    pub(super) fn route_clash(
        &self,
        project: &Project,
        ground: &Ground,
        route: &Route,
        last: usize,
    ) -> Option<String> {
        let first = match last {
            0 => 0,
            last => route.stops.len() - 1 - last,
        };
        let part = Route {
            net: route.net.clone(),
            stops: route.stops[first..].to_vec(),
        };
        let net = route.net().and_then(|net| self.scene.metal.net(net));
        let mut tracks = part.tracks().into_iter();
        let found = tracks.find_map(|track| {
            let planned = Planned {
                kind: Barred::Tracks,
                blob: Blob::line(track.from, track.to, track.width),
                drill: None,
                layers: Layers::only(&project.board, track.layer),
                net,
            };
            ground.clash(project, &planned)
        });
        if last > 0 {
            // Its vias were looked at when they were made.
            return found;
        }
        found.or_else(|| {
            let mut vias = route.vias();
            vias.find_map(|at| self.via_clash(project, ground, route, at))
        })
    }

    /// Why a via of a route cannot be where it is, if it cannot.
    pub(super) fn via_clash(
        &self,
        project: &Project,
        ground: &Ground,
        route: &Route,
        at: Point,
    ) -> Option<String> {
        let planned = self.planned_via(project, at, route.net());
        ground.clash(project, &planned).or_else(|| {
            let mut others = route.vias().filter(|other| *other != at);
            others.find_map(|other| {
                let other = self.planned_via(project, other, route.net());
                self.scene.holes_clash(&planned, &other)
            })
        })
    }

    /// A via as the rules want it for a net.
    pub(super) fn planned_via(&self, project: &Project, at: Point, net: Option<&str>) -> Planned {
        let sizes = self.via_sizes(project, net, at);
        Planned {
            kind: Barred::Vias,
            blob: Blob::dot(at, sizes.via / 2),
            drill: Some(Blob::dot(at, sizes.drill / 2)),
            layers: Layers::all(&project.board),
            net: net.and_then(|net| self.scene.metal.net(net)),
        }
    }

    /// Works on another layer. A route goes on there: it is led to a point,
    /// and a via is put there if nothing connects the layers yet.
    ///
    /// # Errors
    ///
    /// Says why there is no room for that.
    pub fn go_to_layer(
        &mut self,
        project: &Project,
        at: Point,
        reach: i64,
        layer: Layer,
    ) -> Result<(), String> {
        if let BoardTool::Pair(Some(route)) = &self.tool {
            if self.layers.contains(&layer) && route.layer() != layer {
                let led = self.pair_to_layer(project, route, at, reach, layer)?;
                self.tool = BoardTool::Pair(Some(led));
                self.set_layer(layer);
            }
            return Ok(());
        }
        let Some(route) = self.route() else {
            self.set_layer(layer);
            return Ok(());
        };
        if !self.layers.contains(&layer) || route.last().layer == layer {
            return Ok(());
        }
        let (mut led, _, clash) = self.led(project, route, at, reach);
        if let Some(clash) = clash {
            return Err(clash);
        }
        if led.end() == route.end() {
            // Only the layer changes.
            led.stops.pop();
        }
        let has_via = led.last().has_via || !self.layers_at(&led).contains(&layer);
        if let Some(last) = led.stops.last_mut() {
            (last.layer, last.has_via) = (layer, has_via);
        }
        if has_via {
            self.make_room_for_via(project, route.shoved(), &mut led)?;
        }
        self.set_route(led);
        self.set_layer(layer);
        Ok(())
    }

    /// The layers that a route can go on on from where it ends: its own, and
    /// those to which copper leads that is there.
    pub(super) fn layers_at(&self, route: &Route) -> Vec<Layer> {
        if route.last().has_via {
            return self.layers.clone();
        }
        let metal = &self.scene.metal;
        let net = route.net().and_then(|net| metal.net(net));
        let (at, on) = (route.end(), route.last().layer);
        let number = metal.layer_number(on);
        let near = metal.copper_near(&Blob::dot(at, 0).area(), 0).into_iter();
        let near = near.map(|copper| &metal.copper[copper]);
        let there: Vec<Layers> = near
            .filter(|copper| copper.net == net && copper.layers.has(number))
            .filter(|copper| copper.blob.distance(at) <= 0.0)
            .map(|copper| copper.layers)
            .collect();
        let is_there = |layer: &Layer| {
            let number = metal.layer_number(*layer);
            *layer == on || there.iter().any(|layers| layers.has(number))
        };
        self.layers.iter().copied().filter(is_there).collect()
    }

    /// Whether the via at the end of a route can be there. Others are pushed
    /// aside for it if tracks do that, beginning with what was before.
    fn make_room_for_via(
        &self,
        project: &Project,
        before: &Shoved,
        route: &mut Route,
    ) -> Result<(), String> {
        let moved = self.moved(project, route.shoved());
        let clash = |whom: Whom| {
            let ground = Ground::with(&self.scene, &moved, whom);
            self.via_clash(project, &ground, route, route.end())
        };
        let Some(why) = clash(Whom::All) else {
            return Ok(());
        };
        if self.mode != RouteMode::Push || clash(Whom::Firm).is_some() {
            return Err(why);
        }
        let new = self.forms(project, route);
        let left = Cell::new(ALL_TRIES);
        match self.shoved(project, new, &self.moved(project, before), &left) {
            Ok(shoved) => {
                route.push_aside(shoved);
                Ok(())
            }
            Err(_) => Err(why),
        }
    }

    /// Ends the route where it is and returns what puts it on the board, if
    /// there is anything of it.
    pub fn finish(&mut self, project: &Project) -> Option<Step> {
        if let BoardTool::Pair(route) = &mut self.tool {
            let route = route.take()?;
            return self.pair_step(project, &route);
        }
        let route = self.take_route()?;
        let tracks = route.tracks().into_iter().map(Object::Track);
        let vias = self.vias_of(project, &route).into_iter().map(Object::Via);
        let new = tracks
            .chain(vias)
            .map(|object| Command::Add(Id::new_v4(), object));
        // Others make room before it is there.
        let others = route.shoved().clone().commands();
        let commands: Vec<Command> = others.chain(new).collect();
        (!commands.is_empty()).then(|| Step {
            name: format!("Route {}", route.net().unwrap_or("track")),
            commands,
        })
    }

    /// What is shown of a route.
    pub(super) fn route_marks(&self, project: &Project, route: &Route) -> Vec<Mark> {
        let tracks = route.tracks().into_iter();
        let tracks = tracks.map(|track| track_mark(&track));
        let vias = route.vias().flat_map(|at| {
            let planned = self.planned_via(project, at, route.net());
            via_marks(planned.blob, planned.drill)
        });
        tracks.chain(vias).collect()
    }

    /// What is shown in the place of what was pushed aside for a route.
    pub(super) fn shoved_marks(&self, project: &Project, shoved: &Shoved) -> Vec<Mark> {
        let Shoved { tracks, vias } = shoved;
        let tracks = tracks.values().flatten().map(track_mark);
        let vias = vias.values();
        let vias = vias.flat_map(|via| {
            let planned = self.scene.planned_via(project, via);
            via_marks(planned.blob, planned.drill)
        });
        tracks.chain(vias).collect()
    }
}

/// What is shown of a via.
pub(super) fn via_marks(copper: Blob, drill: Option<Blob>) -> impl Iterator<Item = Mark> {
    let drill = drill.map(|drill| (Film::Drill, drill));
    let blobs = [(Film::Thru, copper)].into_iter().chain(drill);
    blobs.map(|(film, blob)| Mark {
        film,
        figure: Figure::Blob(blob),
    })
}

/// The point of a piece of copper that a track goes to.
pub(super) fn anchor(copper: &Copper, at: Point, on_grid: Point, reach: i64) -> Point {
    match copper.owner {
        Owner::Land(..) | Owner::Via(_) => {
            let middle = copper.blob.middle();
            // That of a bent form can be beside it.
            match copper.blob.distance(middle) <= 0.0 {
                true => middle,
                false => on_grid,
            }
        }
        Owner::Track(_) => {
            let core = &copper.blob.core;
            let near = reach.max(copper.blob.radius) as f64;
            let ends = core.iter().copied().map(|end| (distance(at, end), end));
            let end = ends.min_by(|a, b| a.0.total_cmp(&b.0));
            match end {
                Some((away, end)) if away <= near => end,
                _ => copper.blob.nearest_of_line(on_grid),
            }
        }
        _ => on_grid,
    }
}
