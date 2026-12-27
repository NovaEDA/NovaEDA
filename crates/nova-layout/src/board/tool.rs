//! What a click on the board does.

use std::collections::BTreeSet;

use nova_core::{
    Barred, Command, Contour, Dimension, Drawing, Hole, Id, Ink, InkShape, Joint, Keepout, Kind,
    Layer, Measure, Object, Pen, PenKind, Plane, Point, Project, Size, Via, Zone, is_inside, snap,
};

use super::pair::PairRoute;
use super::push::Shoved;
use super::route::{Route, RouteMode, via_marks};
use super::scene::drawn_mark;
use super::swap::PadId;
use super::tune::Tuning;
use super::{BoardEditor, BoardItem, Step};
use crate::draw::{THIN, hole_mark, ink_figure};
use crate::{Blob, Film, Layers, Mark, Place};

/// How wide new ink is, if there is none to go by.
const INK: i64 = 150_000;

/// How high new letters are, if there are none to go by.
const LETTERS: i64 = 1_000_000;

/// How wide a new hole is, if there is none to go by: a screw of three
/// millimeters goes through it.
const HOLE: i64 = 3_200_000;

/// How narrow a new zone may get, and how it goes around lands.
const ZONE: i64 = 250_000;

/// The tool for laying out a board that is in hand.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum BoardTool {
    /// Selects what is clicked.
    #[default]
    Select,
    /// Leads tracks from place to place, with the one that is begun.
    Route(Option<Route>),
    /// Leads the two nets of a pair side by side, with those that are begun.
    Pair(Option<PairRoute>),
    /// Bends tracks, so that a net is as long as it should be: a click on the
    /// track where that begins, and one where it ends.
    Tune {
        /// How they are bent.
        how: Tuning,
        /// The track where it was begun, and the point there.
        from: Option<(Id, Point)>,
    },
    /// Places vias.
    Via,
    /// Places holes without copper.
    Hole,
    /// Shows the net that is clicked apart from the others.
    Highlight,
    /// Lets two pads that are clicked change their nets, or the gates that they
    /// are of. See [`BoardEditor::swap_pads`]. It has the first of them.
    Swap(Option<PadId>),
    /// Draws figures. See [`BoardEditor::pen_tool`].
    Draw {
        /// What draws them.
        pen: Pen,
        /// What becomes of them.
        what: DrawnAs,
    },
    /// Writes sizes on the board: a click at each end of what is measured, or
    /// in the middle of a circle and on its edge, and one where the line goes.
    /// See [`BoardEditor::measure_tool`].
    Measure {
        /// What it measures.
        measure: Measure,
        /// Whether it is printed, or only there for the reader.
        is_ink: bool,
        /// The points of the one that is begun.
        points: Vec<Point>,
    },
}

/// What becomes of a figure that is drawn on a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawnAs {
    /// It is printed on the side of the layer that is worked on.
    Ink,
    /// It is only there for the reader.
    Note,
    /// The board ends there, or has a hole if it is inside of the board.
    Edge,
    /// It is filled with copper.
    Zone,
    /// Copper stays out of it.
    Keepout,
}

impl DrawnAs {
    /// Whether it has to be a closed line.
    pub fn is_area(self) -> bool {
        matches!(self, DrawnAs::Edge | DrawnAs::Zone | DrawnAs::Keepout)
    }
}

/// What a click would put on the board.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Preview {
    /// How it looks.
    pub marks: Vec<Mark>,
    /// Why it cannot be there, if it cannot.
    pub clash: Option<String>,
    /// What else there is to say about it, such as how long a net is then.
    pub note: Option<String>,
    /// The tracks and vias that are pushed aside, and are not where they were.
    pub gone: BTreeSet<Id>,
    /// How those look then.
    pub instead: Vec<Mark>,
}

/// What is being led.
#[derive(Debug, Clone, PartialEq)]
enum Begun {
    One(Route),
    Pair(PairRoute),
    Bends(Tuning, Option<(Id, Point)>),
}

/// All that the way of a route depends on, besides the board.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Asked {
    cursor: Point,
    reach: i64,
    route: Begun,
    width: Option<i64>,
    grid: i64,
    layer: Layer,
    straight_first: bool,
    mode: RouteMode,
}

impl BoardEditor {
    /// The tool in hand.
    pub fn tool(&self) -> &BoardTool {
        &self.tool
    }

    /// Takes a tool in hand. What the one before has begun is given up.
    pub fn set_tool(&mut self, tool: BoardTool) {
        self.tool = tool;
    }

    /// The tool that draws figures. Letters are as high as those of a text
    /// that is there.
    pub fn pen_tool(&self, project: &Project, kind: PenKind, what: DrawnAs) -> BoardTool {
        let drawings = project.board.drawings.values();
        let mut sizes = drawings.filter_map(|drawing| match &drawing.ink.shape {
            InkShape::Text(text) if drawing.plane == self.plane_of(what) => Some(text.size),
            _ => None,
        });
        BoardTool::Draw {
            pen: Pen::new(kind, sizes.next().unwrap_or(LETTERS)),
            what,
        }
    }

    /// The tool that writes sizes on the board, printed or for the reader only.
    pub fn measure_tool(&self, measure: Measure, is_ink: bool) -> BoardTool {
        BoardTool::Measure {
            measure,
            is_ink,
            points: Vec::new(),
        }
    }

    /// The width of new tracks, if it is not that of the rules.
    pub fn width(&self) -> Option<i64> {
        self.width
    }

    /// Makes new tracks this wide, or as the rules say.
    pub fn set_width(&mut self, width: Option<i64>) {
        self.width = width.map(|width| width.max(1));
    }

    /// Lets tracks bend at the other end of their way from now on.
    pub fn bend_otherwise(&mut self) {
        self.straight_first = !self.straight_first;
    }

    /// What tracks do where something is in their way.
    pub fn mode(&self) -> RouteMode {
        self.mode
    }

    /// Lets tracks do something else where something is in their way.
    pub fn set_mode(&mut self, mode: RouteMode) {
        self.mode = mode;
    }

    /// The route that is begun.
    pub fn route(&self) -> Option<&Route> {
        match &self.tool {
            BoardTool::Route(route) => route.as_ref(),
            _ => None,
        }
    }

    /// Whether a route is begun, of one net or of a pair.
    pub fn is_routing(&self) -> bool {
        self.led_to().is_some()
    }

    /// Where the route that is begun goes on from.
    pub fn led_to(&self) -> Option<Point> {
        match &self.tool {
            BoardTool::Pair(route) => route.as_ref().map(PairRoute::end),
            _ => self.route().map(Route::end),
        }
    }

    pub(super) fn set_route(&mut self, route: Route) {
        self.tool = BoardTool::Route(Some(route));
    }

    pub(super) fn take_route(&mut self) -> Option<Route> {
        match &mut self.tool {
            BoardTool::Route(route) => route.take(),
            _ => None,
        }
    }

    /// Clicks at a point with the tool in hand. `reach` is how near counts as
    /// on, and `add` adds to the selection or takes from it.
    ///
    /// # Errors
    ///
    /// Says why there is no room for what the tool makes.
    pub fn click(
        &mut self,
        project: &Project,
        at: Point,
        reach: i64,
        add: bool,
    ) -> Result<Option<Step>, String> {
        let on_grid = snap(at, self.grid);
        match &mut self.tool {
            BoardTool::Select => {
                self.pick_at(at, reach, add);
                Ok(None)
            }
            BoardTool::Highlight => {
                self.highlight = self.net_at(project, at, reach);
                Ok(None)
            }
            BoardTool::Swap(first) => {
                let first = first.clone();
                let here = self.pad_at(project, at, reach);
                let (first, step) = match (first, here) {
                    (Some(first), Some(here)) if first != here => {
                        (None, Some(self.swap_pads(project, &first, &here)?))
                    }
                    // A second click on a pad lets it go again.
                    (Some(_), _) => (None, None),
                    (None, here) => (here, None),
                };
                self.tool = BoardTool::Swap(first);
                Ok(step)
            }
            BoardTool::Route(None) => {
                let route = self.begin_route(project, at, reach);
                self.set_route(route);
                Ok(None)
            }
            BoardTool::Route(Some(route)) => {
                let route = route.clone();
                self.click_route(project, &route, at, reach)
            }
            BoardTool::Pair(None) => {
                let route = self.begin_pair(project, at, reach)?;
                self.tool = BoardTool::Pair(Some(route));
                Ok(None)
            }
            BoardTool::Pair(Some(route)) => {
                let route = route.clone();
                let (led, is_end, clash) = self.pair_led(project, &route, at, reach);
                if let Some(clash) = clash {
                    return Err(clash);
                }
                if led == route {
                    // A second click in one place ends it there.
                    return Ok(self.finish(project));
                }
                self.tool = BoardTool::Pair(Some(led));
                Ok(is_end.then(|| self.finish(project)).flatten())
            }
            BoardTool::Tune { how, from } => {
                let (how, from) = (*how, *from);
                let (from, step) = match from {
                    None => {
                        let from = self.begin_tuning(project, &how, at, reach)?;
                        (Some(from), None)
                    }
                    Some(from) => (None, Some(self.tune(project, &how, from, at)?)),
                };
                self.tool = BoardTool::Tune { how, from };
                Ok(step)
            }
            BoardTool::Via => self.click_via(project, at, reach).map(Some),
            BoardTool::Hole => {
                let hole = Object::Hole(next_hole(project, on_grid));
                Ok(Some(self.added("Place hole".to_string(), hole)))
            }
            BoardTool::Draw { pen, what } => {
                let what = *what;
                let shape = pen.click(on_grid);
                Ok(shape.and_then(|shape| self.drawn(project, shape, what)))
            }
            BoardTool::Measure { points, .. } if points.len() < 2 => {
                let known = points.first().copied();
                let spot = self.spot(project, at, reach);
                if let BoardTool::Measure { points, .. } = &mut self.tool
                    && known != Some(spot)
                {
                    points.push(spot);
                }
                Ok(None)
            }
            BoardTool::Measure { .. } => {
                let dimension = self.next_dimension(project, at, reach);
                if let BoardTool::Measure { points, .. } = &mut self.tool {
                    points.clear();
                }
                Ok(dimension.map(|dimension| {
                    let name = "Add dimension".to_string();
                    self.added(name, Object::Dimension(dimension))
                }))
            }
        }
    }

    /// Leads a track to a point, which can end it.
    fn click_route(
        &mut self,
        project: &Project,
        route: &Route,
        at: Point,
        reach: i64,
    ) -> Result<Option<Step>, String> {
        let (led, is_end, clash) = self.led(project, route, at, reach);
        if led.end() == route.end() {
            // A second click in one place ends it there.
            return Ok(self.finish(project));
        }
        if let Some(clash) = clash {
            return Err(clash);
        }
        self.set_route(led);
        Ok(is_end.then(|| self.finish(project)).flatten())
    }

    fn click_via(&mut self, project: &Project, at: Point, reach: i64) -> Result<Step, String> {
        let (at, net) = self.via_at(project, at, reach);
        let planned = self.planned_via(project, at, net.as_deref());
        if let Some(clash) = self.scene.clash(project, &planned) {
            return Err(clash);
        }
        let sizes = self.via_sizes(project, net.as_deref(), at);
        let name = match &net {
            Some(net) => format!("Place via {net}"),
            None => "Place via".to_string(),
        };
        let via = Via {
            at,
            size: sizes.via,
            drill: sizes.drill,
            net,
            ..Via::default()
        };
        Ok(self.added(name, Object::Via(via)))
    }

    /// Where a click puts a via, and its net.
    pub(super) fn via_at(
        &self,
        project: &Project,
        at: Point,
        reach: i64,
    ) -> (Point, Option<String>) {
        let target = self.target(at, reach, |_| true);
        match target.on {
            Some((net, _)) => (target.at, net),
            None => (target.at, self.net_of_zone(project, target.at)),
        }
    }

    /// The step that adds an object, which is then selected.
    fn added(&mut self, name: String, object: Object) -> Step {
        let id = Id::new_v4();
        self.fresh = vec![BoardItem::Object(id)];
        Step {
            name,
            commands: vec![Command::Add(id, object)],
        }
    }

    /// The step that puts a figure on the board.
    fn drawn(&mut self, project: &Project, shape: InkShape, what: DrawnAs) -> Option<Step> {
        if !what.is_area() {
            let kind = shape.name();
            let plane = self.plane_of(what);
            let ink = ink_like(project, shape, plane);
            let net = None;
            let drawing = Object::Drawing(Drawing { plane, net, ink });
            return Some(self.added(format!("Draw {kind}"), drawing));
        }
        let contour = match shape {
            InkShape::Polygon { contour, .. } => contour,
            InkShape::Circle { at, radius, .. } => Contour::circle(at, radius),
            _ => return None,
        };
        let layers = BTreeSet::from([self.layer]);
        Some(match what {
            DrawnAs::Zone => {
                let zone = self.next_zone(project, contour);
                let name = match &zone.net {
                    Some(net) => format!("Draw zone {net}"),
                    None => "Draw zone".to_string(),
                };
                let step = self.added(name, Object::Zone(zone));
                self.last_zone = match step.commands[..] {
                    [Command::Add(id, _)] => Some(id),
                    _ => None,
                };
                step
            }
            DrawnAs::Keepout => {
                let barred = [Barred::Tracks, Barred::Vias, Barred::Fill];
                let keepout = Object::Keepout(Keepout {
                    contour,
                    layers,
                    barred: barred.into(),
                    ..Keepout::default()
                });
                self.added("Draw keepout".to_string(), keepout)
            }
            _ => {
                let outline = project.board.outline.as_ref().map(Contour::points);
                let is_within = |outline: Vec<Point>| {
                    let mut points = contour.points().into_iter();
                    points.all(|point| is_inside(point, &outline))
                };
                if outline.is_some_and(is_within) {
                    return Some(self.added("Cut out".to_string(), Object::Cut(contour)));
                }
                self.fresh = vec![BoardItem::Outline];
                Step {
                    name: "Draw outline".to_string(),
                    commands: vec![Command::SetOutline(Some(contour))],
                }
            }
        })
    }

    /// The size that is measured if the next click is there: once both of its
    /// points are known the line goes there.
    fn next_dimension(&self, project: &Project, at: Point, reach: i64) -> Option<Dimension> {
        let BoardTool::Measure {
            measure,
            is_ink,
            points,
        } = &self.tool
        else {
            return None;
        };
        let what = if *is_ink { DrawnAs::Ink } else { DrawnAs::Note };
        let like = project.board.dimensions.values().next();
        let mut dimension = Dimension {
            plane: self.plane_of(what),
            measure: *measure,
            from: *points.first()?,
            to: match points.get(1) {
                Some(to) => *to,
                None => self.spot(project, at, reach),
            },
            away: 0,
            size: like.map_or(LETTERS, |like| like.size),
            width: like.map_or(INK, |like| like.width),
        };
        if points.len() > 1 {
            dimension.away = dimension.away_at(snap(at, self.grid));
        }
        Some(dimension)
    }

    /// A zone like the last one that was drawn, or like any there is. Where it
    /// is over others it goes first.
    fn next_zone(&self, project: &Project, contour: Contour) -> Zone {
        let board = &project.board;
        let last = self.last_zone.and_then(|id| board.zones.get(&id));
        let like = last.or_else(|| board.zones.values().next());
        let mut zone = like.cloned().unwrap_or_else(|| Zone {
            net: self.widest_net(project),
            clearance: (self.sizes(Kind::Zone, None, &[], Layers::default())).clearance,
            width: ZONE,
            joint: Joint::Thermal {
                gap: ZONE,
                spoke: ZONE,
            },
            ..Zone::default()
        });
        let area = Blob::polygon(contour.points());
        let below = board.zones.values().filter(|other| {
            other.layers.contains(&self.layer)
                && Blob::polygon(other.contour.points()).gap(&area).width <= 0.0
        });
        let highest = below.map(|other| other.rank).max();
        zone.rank = highest.map_or(0, |rank| rank.saturating_add(1));
        zone.layers = BTreeSet::from([self.layer]);
        zone.contour = contour;
        zone
    }

    /// The net that the most lands are on, which is most often the ground.
    fn widest_net(&self, project: &Project) -> Option<String> {
        let metal = &self.scene.metal;
        let mut lands = vec![0_usize; metal.nets.len()];
        for net in metal.copper.iter().filter_map(|copper| copper.net) {
            lands[net as usize] += 1;
        }
        let most = lands
            .iter()
            .max()
            .filter(|_| !project.board.parts.is_empty());
        let net = most.and_then(|most| lands.iter().position(|count| count == most));
        net.map(|net| metal.nets[net].clone())
    }

    fn plane_of(&self, what: DrawnAs) -> Plane {
        match what {
            DrawnAs::Ink => Plane::Ink(self.layer.side().unwrap_or_default()),
            _ => Plane::Note,
        }
    }

    /// What a click at the cursor would put on the board.
    pub fn preview(&self, project: &Project, cursor: Point, reach: i64) -> Preview {
        let on_grid = snap(cursor, self.grid);
        let marks = match &self.tool {
            BoardTool::Select
            | BoardTool::Highlight
            | BoardTool::Route(None)
            | BoardTool::Pair(None) => Vec::new(),
            BoardTool::Route(Some(route)) => {
                let begun = Begun::One(route.clone());
                return self.preview_of(project, begun, cursor, reach);
            }
            BoardTool::Pair(Some(route)) => {
                let begun = Begun::Pair(route.clone());
                return self.preview_of(project, begun, cursor, reach);
            }
            BoardTool::Tune { how, from } => {
                let begun = Begun::Bends(*how, *from);
                return self.preview_of(project, begun, cursor, reach);
            }
            BoardTool::Swap(first) => {
                return self.swap_preview(project, first.as_ref(), cursor, reach);
            }
            BoardTool::Via => {
                let (at, net) = self.via_at(project, cursor, reach);
                let planned = self.planned_via(project, at, net.as_deref());
                let clash = self.scene.clash(project, &planned);
                return Preview {
                    marks: via_marks(planned.blob, planned.drill).collect(),
                    clash,
                    ..Preview::default()
                };
            }
            BoardTool::Hole => vec![hole_mark(&next_hole(project, on_grid), &Place::LIBRARY)],
            BoardTool::Draw { pen, what } => {
                let film = match what {
                    DrawnAs::Ink => Film::Ink(self.layer.side().unwrap_or_default()),
                    DrawnAs::Note => Film::Note,
                    DrawnAs::Edge => Film::Edge,
                    DrawnAs::Zone => Film::Zone(self.layer),
                    DrawnAs::Keepout => Film::Barred(self.layer),
                };
                let shapes = pen.preview(on_grid).into_iter().map(|shape| {
                    let mut ink = ink_like(project, shape, self.plane_of(*what));
                    if what.is_area() {
                        ink.width = 2 * THIN;
                    }
                    let figure = ink_figure(&ink, &Place::LIBRARY);
                    Mark { film, figure }
                });
                shapes.collect()
            }
            BoardTool::Measure { .. } => {
                let dimension = self.next_dimension(project, cursor, reach);
                (dimension.iter())
                    .flat_map(|own| own.inks().into_iter().map(|ink| drawn_mark(own.plane, ink)))
                    .collect()
            }
        };
        Preview {
            marks,
            ..Preview::default()
        }
    }

    /// What is shown of a route that is led to the cursor. It is only looked for
    /// once.
    fn preview_of(&self, project: &Project, route: Begun, cursor: Point, reach: i64) -> Preview {
        let asked = Asked {
            cursor,
            reach,
            route,
            width: self.width,
            grid: self.grid,
            layer: self.layer,
            straight_first: self.straight_first,
            mode: self.mode,
        };
        let mut shown = self.shown.borrow_mut();
        if let Some((_, preview)) = shown.as_ref().filter(|(known, _)| *known == asked) {
            return preview.clone();
        }
        let of = |marks, clash, shoved: &Shoved| Preview {
            marks,
            clash,
            gone: shoved.gone().collect(),
            instead: self.shoved_marks(project, shoved),
            ..Preview::default()
        };
        let preview = match &asked.route {
            Begun::One(route) => {
                let (led, _, clash) = self.led(project, route, cursor, reach);
                of(self.route_marks(project, &led), clash, led.shoved())
            }
            Begun::Pair(route) => {
                let (led, _, clash) = self.pair_led(project, route, cursor, reach);
                of(self.pair_marks(project, &led), clash, led.shoved())
            }
            Begun::Bends(how, from) => self.tuning_shown(project, how, *from, cursor, reach),
        };
        *shown = Some((asked, preview.clone()));
        preview
    }

    /// Takes back the last place that was fixed. Returns whether there was
    /// one.
    pub fn step_back(&mut self) -> bool {
        let layer = match &mut self.tool {
            BoardTool::Route(Some(route)) => route.step_back(),
            BoardTool::Pair(Some(route)) => route.step_back(),
            BoardTool::Tune { from, .. } => return from.take().is_some(),
            BoardTool::Swap(first) => return first.take().is_some(),
            _ => return false,
        };
        match (layer, &mut self.tool) {
            (Some(layer), _) => self.set_layer(layer),
            (None, BoardTool::Pair(route)) => *route = None,
            (None, tool) => *tool = BoardTool::Route(None),
        }
        true
    }

    /// Steps back: gives up what is begun, or else puts the tool away, or else
    /// clears the selection.
    pub fn cancel(&mut self) {
        let had_begun = match &mut self.tool {
            BoardTool::Route(route) => route.take().is_some(),
            BoardTool::Pair(route) => route.take().is_some(),
            BoardTool::Tune { from, .. } => from.take().is_some(),
            BoardTool::Swap(first) => first.take().is_some(),
            BoardTool::Draw { pen, .. } => pen.cancel(),
            BoardTool::Measure { points, .. } => !std::mem::take(points).is_empty(),
            _ => false,
        };
        if !had_begun && std::mem::take(&mut self.tool) == BoardTool::Select {
            // Both are put away at once, as on the schematic.
            self.select([]);
            self.highlight = None;
        }
    }
}

/// A figure drawn as wide as others on its plane.
fn ink_like(project: &Project, shape: InkShape, plane: Plane) -> Ink {
    let mut drawings = project.board.drawings.values();
    let like = drawings.find(|drawing| drawing.plane == plane && drawing.ink.width > 0);
    let width = like.map_or(INK, |drawing| drawing.ink.width);
    Ink { shape, width }
}

fn next_hole(project: &Project, at: Point) -> Hole {
    let like = project.board.holes.values().next().copied();
    let drill = Size {
        width: HOLE,
        height: HOLE,
    };
    let hole = like.unwrap_or(Hole { at, drill, turn: 0 });
    Hole { at, ..hole }
}
