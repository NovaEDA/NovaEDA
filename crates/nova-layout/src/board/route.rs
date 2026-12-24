//! Leading a track from one place to another.

use std::cmp::Reverse;

use nova_core::{
    Barred, Command, Id, Kind, Layer, Object, Point, Project, Sizes, Track, Via, distance,
    is_inside, snap,
};

use super::room::{Ground, Planned};
use super::walk::{Hurdle, Leg, Walk, heading};
use super::{BoardEditor, Step};
use crate::{Blob, Copper, Figure, Film, Layers, Mark, Owner, track_mark};

/// What a track does where something is in its way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RouteMode {
    /// It does not go there.
    Stop,
    /// It goes around that on the shortest way.
    #[default]
    Around,
}

/// A track that is being led from place to place, with the vias on its way.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    /// The net of what it began on, or of what it came to.
    net: Option<String>,
    /// The places that are fixed, of which there is always one.
    stops: Vec<Stop>,
}

/// A place that a route goes through.
#[derive(Debug, Clone, Copy, PartialEq)]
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
}

impl Route {
    fn last(&self) -> Stop {
        self.stops[self.stops.len() - 1]
    }

    /// The net that it is of.
    pub fn net(&self) -> Option<&str> {
        self.net.as_deref()
    }

    /// Where it goes on from.
    pub fn end(&self) -> Point {
        self.last().at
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

    /// The places of its vias.
    fn vias(&self) -> impl Iterator<Item = Point> {
        self.stops
            .iter()
            .filter(|stop| stop.has_via)
            .map(|stop| stop.at)
    }
}

/// The lines from each point to the next one, or one point alone.
fn lines(points: &[Point]) -> Vec<Blob> {
    match points {
        [only] => vec![Blob::dot(*only, 0)],
        _ => (points.windows(2))
            .map(|ends| Blob::line(ends[0], ends[1], 0))
            .collect(),
    }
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
        let way = |straight_first: bool| {
            let leg = Leg {
                bend: bend(last.at, target.at, straight_first),
                to: target.at,
            };
            let led = self.with_legs(project, &next, &[leg]);
            let clash = self.route_clash(project, &led, if is_changed { 0 } else { 1 });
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
        if self.mode == RouteMode::Around
            && let Some(around) = self.led_around(project, &next, &target)
        {
            let count = around.stops.len() - route.stops.len();
            let is_free = self
                .route_clash(project, &around, if is_changed { 0 } else { count })
                .is_none();
            if is_free {
                let is_end = is_end && around.end() == target.at;
                return (around, is_end, None);
            }
        }
        (led, is_end, clash)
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
    fn led_around(&self, project: &Project, route: &Route, target: &Target) -> Option<Route> {
        let last = route.last();
        let ground = Ground::new(&self.scene);
        let net = route.net().and_then(|net| self.scene.metal.net(net));
        let layers = Layers::only(&project.board, last.layer);
        let probe = |points: &[Point]| {
            let form = lines(points);
            let width = self.width_of(project, route.net(), last.layer, &form);
            let mut found: Vec<(f64, Hurdle)> = Vec::new();
            for line in form {
                let planned = Planned {
                    kind: Barred::Tracks,
                    blob: line.inflated(width / 2),
                    drill: None,
                    layers,
                    net,
                };
                for blocker in ground.blockers(&planned) {
                    let hurdles = blocker.hurdles(&planned);
                    let hurdles = hurdles.map(|(blob, hurdle)| (blob.distance(points[0]), hurdle));
                    found.extend(hurdles);
                }
            }
            found.sort_by(|a, b| a.0.total_cmp(&b.0));
            found.into_iter().map(|(_, hurdle)| hurdle).collect()
        };
        let mut walk = Walk::new(&probe);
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
        let legs = walk.find(last.at, to)?;
        Some(self.with_legs(project, route, &legs))
    }

    /// Why a route cannot be where it is, if it cannot. Only what leads to the
    /// last stops is looked at, or all of it if there are none.
    fn route_clash(&self, project: &Project, route: &Route, last: usize) -> Option<String> {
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
            self.scene.clash(project, &planned)
        });
        if last > 0 {
            // Its vias were looked at when they were made.
            return found;
        }
        found.or_else(|| {
            let mut vias = route.vias();
            vias.find_map(|at| self.via_clash(project, route, at))
        })
    }

    /// Why a via of a route cannot be where it is, if it cannot.
    fn via_clash(&self, project: &Project, route: &Route, at: Point) -> Option<String> {
        let planned = self.planned_via(project, at, route.net());
        self.scene.clash(project, &planned).or_else(|| {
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
        let metal = &self.scene.metal;
        let net = led.net().and_then(|net| metal.net(net));
        let place = led.end();
        let [from, to] = [led.last().layer, layer].map(|layer| metal.layer_number(layer));
        let near = metal.copper_near(&Blob::dot(place, 0).area(), 0);
        let is_joined = near.into_iter().any(|number| {
            let copper = &metal.copper[number];
            (copper.net == net && copper.layers.has(from) && copper.layers.has(to))
                && copper.blob.distance(place) <= 0.0
        });
        let has_via = led.last().has_via || !is_joined;
        if let Some(last) = led.stops.last_mut() {
            (last.layer, last.has_via) = (layer, has_via);
        }
        if has_via && let Some(clash) = self.via_clash(project, &led, place) {
            return Err(clash);
        }
        self.set_route(led);
        self.set_layer(layer);
        Ok(())
    }

    /// Ends the route where it is and returns what puts it on the board, if
    /// there is anything of it.
    pub fn finish(&mut self, project: &Project) -> Option<Step> {
        let route = self.take_route()?;
        let tracks = route.tracks().into_iter().map(Object::Track);
        let mut places: Vec<Point> = route.vias().collect();
        places.dedup();
        let vias = places.into_iter().map(|at| {
            let sizes = self.via_sizes(project, route.net(), at);
            Object::Via(Via {
                at,
                size: sizes.via,
                drill: sizes.drill,
                net: route.net.clone(),
                ..Via::default()
            })
        });
        let objects = tracks.chain(vias);
        let commands: Vec<Command> = objects
            .map(|object| Command::Add(Id::new_v4(), object))
            .collect();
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
            via_marks(planned)
        });
        tracks.chain(vias).collect()
    }
}

/// What is shown of a via that is planned.
pub(super) fn via_marks(planned: Planned) -> impl Iterator<Item = Mark> {
    let drill = planned.drill.map(|drill| (Film::Drill, drill));
    let blobs = [(Film::Thru, planned.blob)].into_iter().chain(drill);
    blobs.map(|(film, blob)| Mark {
        film,
        figure: Figure::Blob(blob),
    })
}

/// The point of a piece of copper that a track goes to.
fn anchor(copper: &Copper, at: Point, on_grid: Point, reach: i64) -> Point {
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
