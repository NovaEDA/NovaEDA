//! What is shown of footprints and boards.

use nova_core::{
    Area, Contour, Footprint, Hole, Ink, InkShape, Land, LandKind, LandShape, Layer, Part, Point,
    Side, Size, Text, Track, arc_points, beside, distance_to_line, is_inside,
};

use crate::Blob;
use crate::shape::grown;

/// How wide lines without a width are shown.
pub(crate) const THIN: i64 = 50_000;

/// A full turn in millidegrees.
pub(crate) const FULL_TURN: u32 = 360_000;

/// What a mark is on, which says how it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Film {
    /// A layer of copper.
    Copper(Layer),
    /// What the zones on a layer of copper are filled with.
    Fill(Layer),
    /// The lines around the zones on a layer of copper.
    Zone(Layer),
    /// The areas of a layer of copper that something has to stay out of.
    Barred(Layer),
    /// The copper around a hole, which is on every layer.
    Thru,
    /// A drilled hole.
    Drill,
    /// What is printed on a side.
    Ink(Side),
    /// The area that a part takes on a side.
    Courtyard(Side),
    /// What is only drawn for the reader.
    Note,
    /// The lines that the board is cut along.
    Edge,
    /// The lines between copper that is still to be connected.
    Air,
    /// The numbers and the nets of lands on a layer of copper, or of those on
    /// every layer.
    Number(Option<Layer>),
}

impl Film {
    /// The film that this one is shown or hidden with.
    pub fn shown_with(self) -> Film {
        match self {
            Film::Fill(layer)
            | Film::Zone(layer)
            | Film::Barred(layer)
            | Film::Number(Some(layer)) => Film::Copper(layer),
            Film::Number(None) => Film::Thru,
            film => film,
        }
    }
}

/// A form to show.
#[derive(Debug, Clone, PartialEq)]
pub enum Figure {
    /// A filled one.
    Blob(Blob),
    /// Lines from point to point, drawn with a round pen.
    Path {
        /// The points.
        points: Vec<Point>,
        /// Whether the last one leads back to the first.
        closed: bool,
        /// Whether the inside is filled.
        filled: bool,
        /// How wide the pen is.
        width: i64,
    },
    /// A line of text of the screen.
    Text(Text),
    /// A text that is on the board, written with a round pen.
    Letters {
        /// The text as it is read from the front.
        text: Text,
        /// How wide the pen is.
        width: i64,
        /// The side that it is on, from which it is to be read.
        side: Side,
    },
}

/// A form on a film.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// What it is on.
    pub film: Film,
    /// The form.
    pub figure: Figure,
}

impl Mark {
    /// The rectangle around it.
    pub fn area(&self) -> Area {
        self.figure.area()
    }

    /// How far a point is from it, which is nothing for one that is on it.
    pub fn distance(&self, point: Point) -> f64 {
        self.figure.distance(point)
    }
}

impl Figure {
    fn area(&self) -> Area {
        match self {
            Figure::Blob(blob) => blob.area(),
            Figure::Path { points, width, .. } => {
                let area = Area::around(points.iter().copied()).unwrap_or_default();
                grown(area, width / 2)
            }
            Figure::Text(text) | Figure::Letters { text, .. } => {
                Area::around(text.corners()).unwrap_or_default()
            }
        }
    }

    fn distance(&self, point: Point) -> f64 {
        match self {
            Figure::Blob(blob) => blob.distance(point),
            Figure::Path {
                points,
                closed,
                filled,
                width,
            } => {
                if *filled && is_inside(point, points) {
                    return 0.0;
                }
                let back = points.last().zip(points.first()).filter(|_| *closed);
                let lines = points.windows(2).map(|ends| (ends[0], ends[1]));
                let nearest = (lines.chain(back.map(|(last, first)| (*last, *first))))
                    .map(|(from, to)| distance_to_line(point, from, to))
                    .fold(f64::INFINITY, f64::min);
                (nearest - *width as f64 / 2.0).max(0.0)
            }
            Figure::Text(text) | Figure::Letters { text, .. } => {
                Blob::polygon(text.corners().to_vec()).distance(point)
            }
        }
    }
}

/// The rectangle around marks, if there are any.
pub fn area_of<'m>(marks: impl IntoIterator<Item = &'m Mark>) -> Option<Area> {
    let areas = marks.into_iter().map(Mark::area);
    Area::around(areas.flat_map(|area| [area.from, area.to]))
}

/// Where a footprint is on a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// Where its origin is.
    pub at: Point,
    /// Rotation in millidegrees, counter-clockwise as seen from the front.
    pub turn: u32,
    /// The side it is on. On the back it is mirrored left to right before it
    /// is turned.
    pub side: Side,
}

impl Place {
    /// Where a library shows it.
    pub const LIBRARY: Place = Place {
        at: Point { x: 0, y: 0 },
        turn: 0,
        side: Side::Top,
    };

    /// Where a point of the footprint is on the board.
    pub fn point(&self, point: Point) -> Point {
        let x = match self.side {
            Side::Top => point.x,
            Side::Bottom => point.x.saturating_neg(),
        };
        beside(self.at, self.turn, x, point.y)
    }

    /// Where a point of the board is in the footprint.
    pub fn point_in(&self, point: Point) -> Point {
        let x = point.x.saturating_sub(self.at.x);
        let y = point.y.saturating_sub(self.at.y);
        let back = (FULL_TURN - self.turn % FULL_TURN) % FULL_TURN;
        let point = beside(Point::default(), back, x, y);
        match self.side {
            Side::Top => point,
            Side::Bottom => Point {
                x: point.x.saturating_neg(),
                y: point.y,
            },
        }
    }

    pub(crate) fn text(&self, text: &Text) -> Text {
        let mut text = text.turned(self.turn, self.side == Side::Bottom);
        text.at = self.point(text.at);
        text
    }
}

impl From<&Part> for Place {
    fn from(part: &Part) -> Self {
        Place {
            at: part.at,
            turn: part.turn,
            side: part.side,
        }
    }
}

/// The copper of a land on a board.
pub fn land(land: &Land, place: &Place) -> Blob {
    let Size { width, height } = land.size;
    let turned = |points: Vec<Point>, radius: i64| Blob {
        core: (points.into_iter())
            .map(|point| place.point(beside(land.at, land.turn, point.x, point.y)))
            .collect(),
        radius,
    };
    match land.shape {
        LandShape::Rect => {
            let radius = land.corner;
            let (x, y) = (width / 2 - radius, height / 2 - radius);
            turned(box_around(x, y), radius)
        }
        LandShape::Circle if width != height => {
            let widest = width.max(height);
            let points = Contour::circle(Point::default(), widest / 2).points();
            let part = |value: i64, of: i64| (value as f64 * of as f64 / widest as f64) as i64;
            let points = points.into_iter().map(|point| Point {
                x: part(point.x, width),
                y: part(point.y, height),
            });
            turned(points.collect(), 0)
        }
        LandShape::Circle | LandShape::Oval => {
            let radius = width.min(height) / 2;
            turned(box_around(width / 2 - radius, height / 2 - radius), radius)
        }
        LandShape::Polygon => turned(land.outline.points(), 0),
    }
}

/// The corners of a rectangle around the origin, or the ends of the line or
/// the point that it is if it is flat.
fn box_around(x: i64, y: i64) -> Vec<Point> {
    let corners = match (x.max(0), y.max(0)) {
        (0, 0) => vec![(0, 0)],
        (x, 0) => vec![(-x, 0), (x, 0)],
        (0, y) => vec![(0, -y), (0, y)],
        (x, y) => vec![(-x, -y), (x, -y), (x, y), (-x, y)],
    };
    (corners.into_iter()).map(|(x, y)| Point { x, y }).collect()
}

/// What a drill takes away on a board. `at` and `turn` are those in the
/// footprint.
pub fn drill(at: Point, turn: u32, size: Size, place: &Place) -> Blob {
    let slot = Land {
        shape: LandShape::Oval,
        at,
        turn,
        size,
        ..Land::default()
    };
    land(&slot, place)
}

/// Everything that is shown of a footprint that is placed: first what is
/// printed, then the lands and holes, and last their numbers.
pub fn footprint_marks(footprint: &Footprint, place: &Place) -> Vec<Mark> {
    let mut marks: Vec<Mark> = Vec::new();
    marks.extend((footprint.keepout.iter()).map(|area| courtyard_mark(area, place)));
    marks.extend((footprint.ink.iter()).map(|ink| ink_mark(ink, place)));
    let mut numbers = Vec::new();
    for land in &footprint.lands {
        let mut found = land_marks(land, place);
        numbers.extend(found.pop());
        marks.append(&mut found);
    }
    marks.extend((footprint.holes.iter()).map(|hole| hole_mark(hole, place)));
    marks.append(&mut numbers);
    marks
}

/// The copper of a land, its hole, and last its number.
pub(crate) fn land_marks(pad: &Land, place: &Place) -> Vec<Mark> {
    let copper = land(pad, place);
    let area = copper.area();
    let film = match pad.kind {
        LandKind::Smd => Film::Copper(place.side.into()),
        LandKind::Back => Film::Copper(place.side.other().into()),
        LandKind::Thru => Film::Thru,
    };
    let mut marks = vec![Mark {
        film,
        figure: Figure::Blob(copper),
    }];
    marks.extend(pad.drill.map(|size| Mark {
        film: Film::Drill,
        figure: Figure::Blob(drill(pad.at, pad.turn, size, place)),
    }));
    let layer = match film {
        Film::Copper(layer) => Some(layer),
        _ => None,
    };
    marks.push(number_mark(&pad.number, area, Film::Number(layer)));
    marks
}

/// The number of a land, as large as fits into it, along its longer side.
pub(crate) fn number_mark(number: &str, area: Area, film: Film) -> Mark {
    let (width, height) = (area.to.x - area.from.x, area.to.y - area.from.y);
    let (long, short) = (width.max(height), width.min(height));
    let letters = number.chars().count().max(1) as i64;
    let text = Text {
        text: number.to_string(),
        at: Point {
            x: area.from.x + width / 2,
            y: area.from.y + height / 2,
        },
        size: (short / 2).min(long / letters).max(1),
        turn: if height > width && letters > 1 {
            90_000
        } else {
            0
        },
        ..Text::default()
    };
    Mark {
        film,
        figure: Figure::Text(text),
    }
}

/// A track as it is shown.
pub fn track_mark(track: &Track) -> Mark {
    Mark {
        film: Film::Copper(track.layer),
        figure: Figure::Blob(Blob::line(track.from, track.to, track.width)),
    }
}

pub(crate) fn hole_mark(hole: &Hole, place: &Place) -> Mark {
    Mark {
        film: Film::Drill,
        figure: Figure::Blob(drill(hole.at, hole.turn, hole.drill, place)),
    }
}

pub(crate) fn courtyard_mark(area: &Contour, place: &Place) -> Mark {
    Mark {
        film: Film::Courtyard(place.side),
        figure: Figure::Path {
            points: area.map(|point| place.point(point)).points(),
            closed: true,
            filled: false,
            width: THIN,
        },
    }
}

pub(crate) fn ink_mark(ink: &Ink, place: &Place) -> Mark {
    let film = Film::Ink(place.side);
    let figure = ink_figure(ink, place);
    Mark { film, figure }
}

/// What a pen drew, on a board.
pub(crate) fn ink_figure(ink: &Ink, place: &Place) -> Figure {
    let width = ink.width;
    match &ink.shape {
        InkShape::Line { from, to } => {
            Figure::Blob(Blob::line(place.point(*from), place.point(*to), width))
        }
        InkShape::Arc { from, over, to } => Figure::Path {
            points: arc_points(place.point(*from), place.point(*over), place.point(*to)),
            closed: false,
            filled: false,
            width,
        },
        InkShape::Circle {
            at,
            radius,
            filled: true,
        } => Figure::Blob(Blob::dot(place.point(*at), radius + width / 2)),
        InkShape::Circle { at, radius, .. } => Figure::Path {
            points: Contour::circle(place.point(*at), *radius).points(),
            closed: true,
            filled: false,
            width,
        },
        InkShape::Polygon { contour, filled } => Figure::Path {
            points: contour.map(|point| place.point(point)).points(),
            closed: true,
            filled: *filled,
            width,
        },
        InkShape::Text(text) => Figure::Letters {
            text: place.text(text),
            width,
            side: place.side,
        },
    }
}
