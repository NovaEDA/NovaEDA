//! All that is shown of a board, and what is known of its copper.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use nova_core::{Area, Contour, Footprint, Ink, Layer, Part, Plane, Point, Project, Side, Text};

use super::BoardItem;
use super::room::Bounds;
use crate::copper::Metal;
use crate::draw::{FULL_TURN, THIN, hole_mark, ink_figure, number_mark};
use crate::shape::{Tree, grown};
use crate::{Air, Blob, Figure, Fill, Filler, Film, Links, Mark, Place, area_of, footprint_marks};

/// Something that is shown of a board.
#[derive(Debug, Clone, PartialEq)]
pub struct BoardMark {
    /// What it is of.
    pub item: BoardItem,
    /// What is shown.
    pub mark: Mark,
    /// The rectangle around it.
    pub area: Area,
}

/// All that is shown of a board as it is now.
#[derive(Debug, Default)]
pub struct Scene {
    /// The marks, film by film.
    marks: Vec<BoardMark>,
    films: BTreeMap<Film, Range<usize>>,
    /// Which of the marks are of an item.
    of: BTreeMap<BoardItem, Vec<u32>>,
    tree: Tree,
    /// The parts and the area that each takes.
    bodies: Vec<(BoardItem, Blob)>,
    body_tree: Tree,
    /// What else copper stays away from.
    pub(super) bounds: Bounds,
    /// The copper but that of zones, and the holes.
    pub metal: Metal,
    /// The copper of the zones.
    pub fills: Vec<Fill>,
    /// What is connected.
    pub links: Links,
    /// What is not connected yet.
    pub air: Vec<Air>,
}

/// How something looks that is drawn on a plane.
pub(super) fn drawn_mark(plane: Plane, mut ink: Ink) -> Mark {
    let film = match plane {
        Plane::Copper(layer) => Film::Copper(layer),
        Plane::Ink(side) => Film::Ink(side),
        Plane::Note => Film::Note,
    };
    if ink.width == 0 && !ink.shape.is_filled() {
        ink.width = THIN;
    }
    let mut figure = ink_figure(&ink, &Place::LIBRARY);
    if let Figure::Letters { side, .. } = &mut figure {
        *side = match plane {
            Plane::Copper(layer) => layer.side().unwrap_or_default(),
            Plane::Ink(side) => side,
            Plane::Note => Side::Top,
        };
    }
    Mark { film, figure }
}

impl Scene {
    /// Looks at the board of a design.
    pub fn new(project: &Project, filler: &mut Filler) -> Self {
        let board = &project.board;
        let mut sketch = Sketch::default();
        let mut bodies = Vec::new();
        // Many parts share a footprint, which is then looked up once.
        let mut known: HashMap<&str, Option<&Footprint>> = HashMap::new();
        for (id, part) in &board.parts {
            let footprint = part.footprint.as_deref().and_then(|name| {
                *(known.entry(name)).or_insert_with(|| project.libraries.footprint(name))
            });
            let item = BoardItem::Object(*id);
            bodies.push((item, sketch.part(item, part, footprint)));
            if let Some(mark) = caption_mark(part) {
                sketch.add(BoardItem::Caption(*id), mark);
            }
        }
        for (id, track) in &board.tracks {
            let line = Blob::line(track.from, track.to, track.width);
            sketch.blob(BoardItem::Object(*id), Film::Copper(track.layer), line);
        }
        for (id, via) in &board.vias {
            let item = BoardItem::Object(*id);
            sketch.blob(item, Film::Thru, Blob::dot(via.at, via.size / 2));
            sketch.blob(item, Film::Drill, Blob::dot(via.at, via.drill / 2));
        }
        for (id, zone) in &board.zones {
            for layer in &zone.layers {
                let film = Film::Zone(*layer);
                sketch.line(BoardItem::Object(*id), film, &zone.contour, THIN);
            }
        }
        for (id, keepout) in &board.keepouts {
            for layer in &keepout.layers {
                let film = Film::Barred(*layer);
                sketch.line(BoardItem::Object(*id), film, &keepout.contour, THIN);
            }
        }
        for (id, hole) in &board.holes {
            sketch.add(BoardItem::Object(*id), hole_mark(hole, &Place::LIBRARY));
        }
        for (id, drawing) in &board.drawings {
            let mark = drawn_mark(drawing.plane, drawing.ink.clone());
            sketch.add(BoardItem::Object(*id), mark);
        }
        for (id, dimension) in &board.dimensions {
            for ink in dimension.inks() {
                let mark = drawn_mark(dimension.plane, ink);
                sketch.add(BoardItem::Object(*id), mark);
            }
        }
        for (id, contour) in board.edges() {
            let item = id.map_or(BoardItem::Outline, BoardItem::Object);
            sketch.line(item, Film::Edge, contour, 2 * THIN);
        }

        let metal = Metal::new(project);
        for drop in &metal.drops {
            let track = board.tracks.get(&drop.owner.id());
            if let Some(track) = track {
                let item = BoardItem::Object(drop.owner.id());
                sketch.blob(item, Film::Copper(track.layer), drop.blob.clone());
            }
        }

        let mut marks = sketch.marks;
        marks.sort_by_key(|mark| mark.mark.film);
        let mut films = BTreeMap::new();
        let mut start = 0;
        for same in marks.chunk_by(|a, b| a.mark.film == b.mark.film) {
            films.insert(same[0].mark.film, start..start + same.len());
            start += same.len();
        }
        let mut of: BTreeMap<BoardItem, Vec<u32>> = BTreeMap::new();
        for (number, mark) in marks.iter().enumerate() {
            of.entry(mark.item).or_default().push(number as u32);
        }
        let areas: Vec<Area> = marks.iter().map(|mark| mark.area).collect();
        let body_areas: Vec<Area> = bodies.iter().map(|(_, body)| body.area()).collect();
        let fills = filler.fill(project, &metal);
        let links = Links::new(&metal, &fills);
        let air = links.air(&metal);
        Scene {
            tree: Tree::new(&areas),
            body_tree: Tree::new(&body_areas),
            bounds: Bounds::new(board),
            marks,
            films,
            of,
            bodies,
            metal,
            fills,
            links,
            air,
        }
    }

    /// What is shown on a film.
    pub fn on(&self, film: Film) -> &[BoardMark] {
        let range = self.films.get(&film).cloned();
        range.map_or(&[], |range| &self.marks[range])
    }

    /// What is shown of an item.
    pub fn marks_of(&self, item: BoardItem) -> impl Iterator<Item = &BoardMark> {
        let marks = self.of.get(&item).into_iter().flatten();
        marks.map(|number| &self.marks[*number as usize])
    }

    /// Everything that is shown, from what is below to what is above.
    pub fn marks(&self) -> &[BoardMark] {
        &self.marks
    }

    /// The items there are, in their order.
    pub(super) fn items(&self) -> impl Iterator<Item = BoardItem> {
        self.of.keys().copied()
    }

    pub(super) fn has(&self, item: BoardItem) -> bool {
        self.of.contains_key(&item)
    }

    /// Whether an item is a part.
    pub(super) fn is_part(&self, item: BoardItem) -> bool {
        self.bodies
            .binary_search_by_key(&item, |(item, _)| *item)
            .is_ok()
    }

    /// The rectangle around everything.
    pub fn area(&self) -> Option<Area> {
        around(self.marks.iter())
    }

    /// The rectangle around an item. That of a part is without its reference.
    pub fn area_of(&self, item: BoardItem) -> Option<Area> {
        around(self.marks_of(item))
    }

    /// The marks that are within `reach` of a point.
    pub(super) fn near(&self, point: Point, reach: i64) -> impl Iterator<Item = &BoardMark> {
        let area = grown(
            Area {
                from: point,
                to: point,
            },
            reach,
        );
        let mut found = Vec::new();
        self.tree.near(&area, |number| found.push(number));
        found.into_iter().map(|number| &self.marks[number])
    }

    /// The parts and the area that each takes.
    pub(crate) fn bodies(&self) -> &[(BoardItem, Blob)] {
        &self.bodies
    }

    /// The parts that take the place of a point.
    pub(super) fn bodies_at(&self, point: Point) -> impl Iterator<Item = &(BoardItem, Blob)> {
        let mut found = Vec::new();
        let area = Area {
            from: point,
            to: point,
        };
        self.body_tree.near(&area, |number| found.push(number));
        let bodies = found.into_iter().map(|number| &self.bodies[number]);
        bodies.filter(move |(_, body)| body.distance(point) <= 0.0)
    }
}

/// The films in the order in which they are drawn, from below to above, with
/// `active` on top of the other layers of copper.
pub fn films_of(layers: impl DoubleEndedIterator<Item = Layer>, active: Layer) -> Vec<Film> {
    // Seen from the side that the layer is nearer to.
    let near = active.side().unwrap_or_default();
    let printed = |side: Side| [Film::Courtyard(side), Film::Ink(side)];
    let mut films = Vec::from(printed(near.other()));
    let mut copper: Vec<Layer> = match near {
        Side::Top => layers.rev().collect(),
        Side::Bottom => layers.collect(),
    };
    copper.sort_by_key(|layer| *layer == active);
    for layer in copper {
        films.extend([Film::Fill(layer), Film::Zone(layer), Film::Barred(layer)]);
        films.extend([Film::Copper(layer), Film::Number(Some(layer))]);
    }
    films.extend([Film::Thru, Film::Drill, Film::Number(None)]);
    films.extend(printed(near));
    films.extend([Film::Note, Film::Edge, Film::Air]);
    films
}

fn around<'m>(marks: impl Iterator<Item = &'m BoardMark>) -> Option<Area> {
    Area::around(marks.flat_map(|mark| [mark.area.from, mark.area.to]))
}

/// The marks while they are collected.
#[derive(Default)]
struct Sketch {
    marks: Vec<BoardMark>,
}

impl Sketch {
    fn add(&mut self, item: BoardItem, mark: Mark) {
        let area = mark.area();
        self.marks.push(BoardMark { item, mark, area });
    }

    fn blob(&mut self, item: BoardItem, film: Film, blob: Blob) {
        let figure = Figure::Blob(blob);
        self.add(item, Mark { film, figure });
    }

    /// The line around something.
    fn line(&mut self, item: BoardItem, film: Film, contour: &Contour, width: i64) {
        let figure = Figure::Path {
            points: contour.points(),
            closed: true,
            filled: false,
            width,
        };
        self.add(item, Mark { film, figure });
    }

    /// Adds a part and returns the area that it takes.
    fn part(&mut self, item: BoardItem, part: &Part, footprint: Option<&Footprint>) -> Blob {
        let place = Place::from(part);
        let Some(footprint) = footprint else {
            // Something has to be seen of it.
            let text = Text {
                text: part.reference.clone(),
                at: part.at,
                ..Text::default()
            };
            let figure = Figure::Text(text);
            let film = Film::Ink(part.side);
            let mark = Mark { film, figure };
            let area = mark.area();
            self.add(item, mark);
            return Blob::polygon(corners(area));
        };
        let marks = footprint_marks(footprint, &place);
        // Their numbers come in the order of the lands.
        let mut lands = footprint.lands.iter();
        for mut mark in marks {
            let numbered = match mark.film {
                Film::Number(_) => lands.next(),
                _ => None,
            };
            let named = numbered.and_then(|land| Some((land, part.nets.get(&land.number)?)));
            if let Some((land, net)) = named {
                let (upper, lower) = halves(crate::land(land, &place).area());
                mark = number_mark(&land.number, upper, mark.film);
                // The sheet that a net is on is left out.
                let net = net.rsplit('/').next().unwrap_or(net);
                self.add(item, number_mark(net, lower, mark.film));
            }
            self.add(item, mark);
        }
        // The area as the footprint says it, or else what is around it.
        let own = footprint_marks(footprint, &Place::LIBRARY);
        let around = area_of(
            own.iter()
                .filter(|mark| !matches!(mark.figure, Figure::Letters { .. })),
        );
        let points = match &footprint.keepout {
            Some(area) => area.points(),
            None => corners(around.unwrap_or_default()),
        };
        Blob::polygon(points.into_iter().map(|point| place.point(point)).collect())
    }
}

/// The two halves of an area, one above the other.
fn halves(area: Area) -> (Area, Area) {
    let middle = area.from.y + (area.to.y - area.from.y) / 2;
    let (mut upper, mut lower) = (area, area);
    (upper.to.y, lower.from.y) = (middle, middle);
    (upper, lower)
}

fn corners(area: Area) -> Vec<Point> {
    Contour::rectangle(area.from, area.to).points()
}

/// How wide the pen is that prints references, in hundredths of their size.
const CAPTION_PEN: i64 = 15;

/// The reference that is printed beside a part.
pub(crate) fn caption_mark(part: &Part) -> Option<Mark> {
    let caption = part.caption?;
    let text = Text {
        text: part.reference.clone(),
        at: caption.at,
        size: caption.size,
        turn: caption.turn % FULL_TURN,
        ..Text::default()
    };
    Some(Mark {
        film: Film::Ink(part.side),
        figure: Figure::Letters {
            text: Place::from(part).text(&text),
            width: caption.size.saturating_mul(CAPTION_PEN) / 100,
            side: part.side,
        },
    })
}
