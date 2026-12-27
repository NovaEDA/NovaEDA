//! The lines of a drawing before it is known how large it is to be.

use nova_core::{Contour, Corner, Ink, InkShape, Point};

use crate::import::curves::Spot;

/// How far the straight pieces of a curve may be from it, in nanometers.
const ERROR: f64 = 5_000.0;

/// A part of a line, from where the one before ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Leg {
    Straight(Spot),
    Round(Turn),
    /// A curve with two control points, to the last of the spots.
    Bent([Spot; 3]),
}

/// A part of an ellipse, or of a circle.
///
/// It goes through `center + u * cos(t) + v * sin(t)`. So it can be stretched
/// and slanted like the spots of a line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Turn {
    pub(super) center: Spot,
    pub(super) u: Spot,
    pub(super) v: Spot,
    pub(super) start: f64,
    pub(super) sweep: f64,
}

impl Turn {
    /// A part of a circle. The angles are in radians and grow from the first
    /// axis to the second one.
    pub(super) fn circle(center: Spot, radius: f64, start: f64, sweep: f64) -> Turn {
        Turn {
            center,
            u: (radius, 0.0),
            v: (0.0, radius),
            start,
            sweep,
        }
    }

    /// The spot a part of the way along it, from `0.0` to `1.0`.
    pub(super) fn at(&self, part: f64) -> Spot {
        let (sin, cos) = (self.start + self.sweep * part).sin_cos();
        (
            self.center.0 + self.u.0 * cos + self.v.0 * sin,
            self.center.1 + self.u.1 * cos + self.v.1 * sin,
        )
    }

    /// Where it is furthest to each side, and then its end.
    fn extremes(&self) -> impl Iterator<Item = Spot> {
        let (across, down) = (self.v.0.atan2(self.u.0), self.v.1.atan2(self.u.1));
        let half = std::f64::consts::PI;
        let angles = [across, across + half, down, down + half];
        let turn = *self;
        let parts = angles.into_iter().filter_map(move |angle| {
            let way = (angle - turn.start) * turn.sweep.signum();
            let part = way.rem_euclid(std::f64::consts::TAU) / turn.sweep.abs();
            (part <= 1.0).then_some(part)
        });
        parts.chain([1.0]).map(move |part| turn.at(part))
    }

    /// The radius, if it is a part of a circle.
    fn radius(&self) -> Option<f64> {
        let (u, v) = (self.u.0.hypot(self.u.1), self.v.0.hypot(self.v.1));
        let slant = (self.u.0 * self.v.0 + self.u.1 * self.v.1).abs();
        let is_round = (u - v).abs() <= u * 1e-6 && slant <= u * v * 1e-6;
        (is_round && u > 0.0).then_some(u)
    }

    fn is_whole(&self) -> bool {
        self.sweep.abs() > std::f64::consts::TAU - 1e-9
    }
}

/// Lines that follow one another without a gap.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Line {
    pub(super) start: Spot,
    pub(super) legs: Vec<Leg>,
    /// Whether it goes back to its start.
    pub(super) is_closed: bool,
}

impl Line {
    pub(super) fn from(start: Spot) -> Line {
        Line {
            start,
            legs: Vec::new(),
            is_closed: false,
        }
    }

    /// Straight pieces from each spot to the next.
    pub(super) fn through(spots: impl IntoIterator<Item = Spot>, is_closed: bool) -> Option<Line> {
        let mut spots = spots.into_iter();
        let start = spots.next()?;
        let legs = spots.map(Leg::Straight).collect();
        Some(Line {
            start,
            legs,
            is_closed,
        })
    }

    /// A line that is a part of a circle or an ellipse.
    pub(super) fn round(turn: Turn) -> Line {
        Line {
            start: turn.at(0.0),
            legs: vec![Leg::Round(turn)],
            is_closed: turn.is_whole(),
        }
    }

    pub(super) fn end(&self) -> Spot {
        self.legs.last().map_or(self.start, |leg| match leg {
            Leg::Straight(to) | Leg::Bent([_, _, to]) => *to,
            Leg::Round(turn) => turn.at(1.0),
        })
    }

    /// Spots of the line, among them those that are furthest to each side.
    pub(super) fn extremes(&self) -> Vec<Spot> {
        let mut spots = vec![self.start];
        let mut last = self.start;
        for leg in &self.legs {
            match leg {
                Leg::Straight(to) => spots.push(*to),
                Leg::Round(turn) => spots.extend(turn.extremes()),
                Leg::Bent([first, second, to]) => {
                    let all = [last, *first, *second, *to];
                    spots.extend((1..=64).map(|step| bent_at(all, f64::from(step) / 64.0)));
                }
            }
            last = spots.last().copied().unwrap_or(last);
        }
        spots
    }

    /// The line moved, turned, stretched or slanted.
    pub(super) fn placed(&self, by: &Matrix) -> Line {
        let legs = self.legs.iter().map(|leg| match leg {
            Leg::Straight(to) => Leg::Straight(by.spot(*to)),
            Leg::Bent(spots) => Leg::Bent(spots.map(|spot| by.spot(spot))),
            Leg::Round(turn) => Leg::Round(Turn {
                center: by.spot(turn.center),
                u: by.way(turn.u),
                v: by.way(turn.v),
                ..*turn
            }),
        });
        Line {
            start: by.spot(self.start),
            legs: legs.collect(),
            is_closed: self.is_closed,
        }
    }

    /// The circle that the line is, if it is one.
    fn circle(&self) -> Option<(Point, i64)> {
        match self.legs[..] {
            [Leg::Round(turn)] if turn.is_whole() => {
                let radius = turn.radius()?.round() as i64;
                (radius > 0).then_some((point(turn.center), radius))
            }
            _ => None,
        }
    }

    /// The most corners that it can have. It is in nanometers.
    pub(super) fn corner_count(&self) -> usize {
        let mut last = self.start;
        let counts = self.legs.iter().map(|leg| match leg {
            Leg::Straight(to) => {
                last = *to;
                1
            }
            Leg::Round(turn) => {
                last = turn.at(1.0);
                turn_pieces(turn)
            }
            Leg::Bent([first, second, to]) => {
                let all = [last, *first, *second, *to];
                last = *to;
                bent_pieces(all)
            }
        });
        1 + counts.sum::<usize>()
    }

    /// The corners of the line, which is in nanometers. The last one is its
    /// end, unless it is closed.
    pub(super) fn corners(&self) -> Vec<Corner> {
        let mut corners = vec![straight(self.start)];
        let mut last = self.start;
        for leg in &self.legs {
            match leg {
                Leg::Straight(to) => corners.push(straight(*to)),
                Leg::Round(turn) => add_turn(&mut corners, turn),
                Leg::Bent([first, second, to]) => {
                    let all = [last, *first, *second, *to];
                    let count = bent_pieces(all);
                    let parts = (1..=count).map(|step| step as f64 / count as f64);
                    corners.extend(parts.map(|part| straight(bent_at(all, part))));
                }
            }
            last = Line {
                legs: vec![*leg],
                ..Line::from(last)
            }
            .end();
        }
        // Pieces without a length are left out.
        corners.dedup_by(|next, before| {
            let is_same = next.at == before.at && before.over.is_none();
            if is_same {
                before.over = next.over;
            }
            is_same
        });
        if self.is_closed {
            while corners.len() > 1 && corners.first().map(|c| c.at) == corners.last().map(|c| c.at)
            {
                corners.pop();
            }
        }
        corners
    }

    /// The closed line that it is, if it is one that has an inside.
    pub(super) fn contour(&self) -> Option<Contour> {
        if let Some((at, radius)) = self.circle().filter(|_| self.is_closed) {
            return Some(Contour::circle(at, radius));
        }
        let corners = self.corners();
        let is_round = corners.iter().any(|corner| corner.over.is_some());
        let least = if is_round { 2 } else { 3 };
        (self.is_closed && corners.len() >= least).then_some(Contour { corners })
    }

    /// The line as it is drawn with a pen of a width.
    pub(super) fn inks(&self, width: i64) -> Vec<Ink> {
        let ink = |shape| Ink { shape, width };
        if let Some((at, radius)) = self.circle() {
            let filled = false;
            return vec![ink(InkShape::Circle { at, radius, filled })];
        }
        if let Some(contour) = self.contour() {
            let filled = false;
            return vec![ink(InkShape::Polygon { contour, filled })];
        }
        let corners = self.corners();
        let ends = corners.windows(2).map(|ends| (ends[0], ends[1].at));
        let shapes = ends.map(|(Corner { at: from, over }, to)| match over {
            Some(over) => InkShape::Arc { from, over, to },
            None => InkShape::Line { from, to },
        });
        shapes.map(ink).collect()
    }
}

/// How many pieces show a part of an ellipse, or of a circle, whose pieces are
/// arcs.
fn turn_pieces(turn: &Turn) -> usize {
    if turn.radius().is_some() {
        // Three points tell what a circle is as long as they are apart.
        return if turn.is_whole() { 2 } else { 1 };
    }
    let size = |way: Spot| way.0.hypot(way.1);
    let radius = size(turn.u).max(size(turn.v)).max(2.0 * ERROR);
    let step = 2.0 * (1.0 - ERROR / radius).acos();
    (turn.sweep.abs() / step).ceil().clamp(1.0, 1000.0) as usize
}

/// Adds the corners of an arc, of which the last one is there already.
fn add_turn(corners: &mut Vec<Corner>, turn: &Turn) {
    let count = turn_pieces(turn);
    for step in 0..count {
        let part = |step: f64| turn.at(step / count as f64);
        if turn.radius().is_some()
            && let Some(last) = corners.last_mut()
        {
            let over = point(part(step as f64 + 0.5));
            let to = point(part(step as f64 + 1.0));
            // One that is hardly longer than a step of the numbers is straight.
            last.over = (over != last.at && over != to).then_some(over);
        }
        corners.push(straight(part(step as f64 + 1.0)));
    }
}

/// How many straight pieces show a curve with two control points.
fn bent_pieces([a, b, c, d]: [Spot; 4]) -> usize {
    let bend = |a: Spot, b: Spot, c: Spot| (a.0 - 2.0 * b.0 + c.0).hypot(a.1 - 2.0 * b.1 + c.1);
    let most = bend(a, b, c).max(bend(b, c, d));
    (0.75 * most / ERROR).sqrt().ceil().clamp(1.0, 1000.0) as usize
}

fn bent_at([a, b, c, d]: [Spot; 4], t: f64) -> Spot {
    let s = 1.0 - t;
    let mix = |a: f64, b: f64, c: f64, d: f64| {
        s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d
    };
    (mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1))
}

/// A spot in nanometers.
fn point((x, y): Spot) -> Point {
    Point {
        x: x.round() as i64,
        y: y.round() as i64,
    }
}

fn straight(at: Spot) -> Corner {
    Corner {
        at: point(at),
        over: None,
    }
}

/// How the spots of a drawing are moved, turned, stretched and slanted.
///
/// It is `[a, b, c, d, e, f]`, which puts `(x, y)` at
/// `(a * x + c * y + e, b * x + d * y + f)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Matrix(pub(super) [f64; 6]);

impl Matrix {
    pub(super) const NONE: Matrix = Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub(super) fn moved(x: f64, y: f64) -> Matrix {
        Matrix([1.0, 0.0, 0.0, 1.0, x, y])
    }

    pub(super) fn scaled(x: f64, y: f64) -> Matrix {
        Matrix([x, 0.0, 0.0, y, 0.0, 0.0])
    }

    /// Turned from the first axis to the second one.
    pub(super) fn turned(degrees: f64) -> Matrix {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Matrix([cos, sin, -sin, cos, 0.0, 0.0])
    }

    /// What `inner` does, and then this one.
    pub(super) fn after(&self, inner: &Matrix) -> Matrix {
        let [a, b, c, d, e, f] = inner.0;
        let ((a, b), (c, d)) = (self.way((a, b)), self.way((c, d)));
        let (e, f) = self.spot((e, f));
        Matrix([a, b, c, d, e, f])
    }

    pub(super) fn spot(&self, spot: Spot) -> Spot {
        let (x, y) = self.way(spot);
        (x + self.0[4], y + self.0[5])
    }

    /// The same for a way from one spot to another.
    pub(super) fn way(&self, (x, y): Spot) -> Spot {
        let [a, b, c, d, ..] = self.0;
        (a * x + c * y, b * x + d * y)
    }

    /// How many times as long a line becomes, in the middle of its directions.
    pub(super) fn growth(&self) -> f64 {
        let [a, b, c, d, ..] = self.0;
        (a * d - b * c).abs().sqrt()
    }
}
