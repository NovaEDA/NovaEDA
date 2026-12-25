//! Straight ways that go out to their sides and come back, to be longer.

use std::cmp::min;

use nova_core::Point;

use super::lanes::{Lanes, straightened};
use super::line::long;
use super::route::delta;
use super::walk::heading;

/// How much of a corner is cut off, in parts of how far the bends are apart.
/// Two lines side by side can go around it with this.
const CUT: (i64, i64) = (3, 10);

/// A straight way as if it went to the right, with what is on its right side
/// below it. Slanted ways are counted in steps of one along both axes, so that
/// everything next to them stays on whole nanometers.
#[derive(Debug, Clone, Copy)]
pub(super) struct Frame {
    from: Point,
    way: [f64; 2],
    /// How long a step is.
    pub unit: f64,
    /// Over how many steps it goes.
    pub long: i64,
}

impl Frame {
    pub(super) fn new(from: Point, to: Point) -> Self {
        let (way, long) = (delta(from, to), long(from, to));
        let part = |length: i64| length as f64 / long.max(1) as f64;
        let way = [part(way.x), part(way.y)];
        Frame {
            from,
            way,
            unit: way[0].hypot(way[1]).max(1.0),
            long,
        }
    }

    /// Where a point next to the way is on the board.
    pub(super) fn at(&self, point: Point) -> Point {
        let ([x, y], [along, aside]) = (self.way, [point.x as f64, point.y as f64]);
        Point {
            x: self.from.x + (along * x - aside * y).round() as i64,
            y: self.from.y + (along * y + aside * x).round() as i64,
        }
    }

    /// Where a point of the board is next to the way.
    pub(super) fn beside(&self, point: Point) -> Point {
        let ([x, y], to) = (self.way, delta(self.from, point));
        let (to_x, to_y) = (to.x as f64, to.y as f64);
        let whole = self.unit * self.unit;
        Point {
            x: ((to_x * x + to_y * y) / whole).round() as i64,
            y: ((to_y * x - to_x * y) / whole).round() as i64,
        }
    }

    /// The same way farther to its right side.
    pub(super) fn moved(self, aside: i64) -> Self {
        let from = self.at(Point { x: 0, y: aside });
        Frame { from, ..self }
    }

    /// How many steps a length is.
    pub(super) fn steps(&self, length: i64) -> i64 {
        (length as f64 / self.unit).ceil() as i64
    }
}

/// A place where a way goes out to one side, and then comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Bump {
    /// Where it goes out.
    pub at: i64,
    /// Whether it goes to the right side.
    pub is_right: bool,
    /// How far it can go out.
    pub most: i64,
}

/// How ways are bent.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bends {
    /// How far the ways out and back are from each other.
    pub apart: i64,
    /// Where two lines are around the way, if it is the middle between two.
    pub lanes: Option<Lanes>,
}

impl Bends {
    /// How far before the way out a bend begins.
    pub(super) fn cut(&self) -> i64 {
        self.apart * CUT.0 / CUT.1
    }

    /// The corners of a way that is bent in some places, no farther out than
    /// `height`.
    pub(super) fn way(&self, long: i64, bumps: &[Bump], height: i64) -> Vec<Point> {
        let mut raw = vec![Point::default()];
        for bump in bumps {
            // So that it can be halved.
            let high = min(bump.most, height) / 2 * 2;
            if high <= 0 {
                continue;
            }
            let y = if bump.is_right { high } else { -high };
            let start = Point { x: bump.at, y: 0 };
            // On the other side it goes on without a corner.
            if raw.len() > 1 && raw.last() == Some(&start) {
                raw.pop();
            } else {
                raw.push(start);
            }
            let end = bump.at + self.apart;
            raw.extend([(bump.at, y), (end, y), (end, 0)].map(|(x, y)| Point { x, y }));
        }
        raw.push(Point { x: long, y: 0 });
        let count = raw.len();
        let mut points = vec![raw[0]];
        for at in 1..count - 1 {
            let [before, here, after] = [raw[at - 1], raw[at], raw[at + 1]];
            // Only the first and the last part have a corner at one end alone.
            let room = |from: Point, to: Point, is_end: bool| {
                long_of(from, to) / if is_end { 1 } else { 2 }
            };
            let cut =
                self.cut()
                    .min(room(before, here, at == 1))
                    .min(room(here, after, at == count - 2));
            points.push(toward(here, before, cut));
            points.push(toward(here, after, cut));
        }
        points.push(raw[count - 1]);
        straightened(points)
    }

    /// The lines along a way: itself, or both next to it. There are none if
    /// it is too narrow for two.
    pub(super) fn lines(&self, way: Vec<Point>) -> Option<Vec<Vec<Point>>> {
        let Some(lanes) = self.lanes else {
            return Some(vec![way]);
        };
        let beside = lanes.beside(&way).filter(|beside| beside.is_even)?;
        Some(beside.lines.to_vec())
    }
}

fn long_of(from: Point, to: Point) -> i64 {
    long(from, to)
}

/// The point that is this far from one toward another one, along an axis.
fn toward(from: Point, to: Point, far: i64) -> Point {
    let way = delta(from, to);
    Point {
        x: from.x + way.x.signum() * far,
        y: from.y + way.y.signum() * far,
    }
}

/// How much longer a way is than straight on, in steps.
pub(super) fn gain(way: &[Point]) -> f64 {
    let parts = way.windows(2).map(|part| {
        let long = long(part[0], part[1]) as f64;
        match heading(part[0], part[1]) {
            Some(heading) if heading % 2 == 1 => long * std::f64::consts::SQRT_2,
            _ => long,
        }
    });
    let straight = way.first().zip(way.last());
    let straight = straight.map_or(0, |(first, last)| last.x - first.x);
    parts.sum::<f64>() - straight as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: i64, y: i64) -> Point {
        Point { x, y }
    }

    const BENDS: Bends = Bends {
        apart: 1_000,
        lanes: None,
    };

    fn bump(at: i64, is_right: bool) -> Bump {
        Bump {
            at,
            is_right,
            most: 5_000,
        }
    }

    #[test]
    fn a_frame_leads_there_and_back() {
        for to in [point(900, 100), point(700, 700), point(100, -900)] {
            let frame = Frame::new(point(100, 100), to);
            for next in [point(5, 0), point(20, 30), point(0, -40)] {
                assert_eq!(frame.beside(frame.at(next)), next);
            }
            assert_eq!(frame.at(point(frame.long, 0)), to);
        }
        let down = Frame::new(point(0, 0), point(0, 50));
        assert_eq!(down.at(point(10, 3)), point(-3, 10));
        assert_eq!(down.moved(3).at(point(10, 0)), point(-3, 10));
    }

    #[test]
    fn a_way_goes_out_and_comes_back() {
        let way = BENDS.way(9_000, &[bump(2_000, true)], 2_000);
        let wanted = [
            (0, 0),
            (1_700, 0),
            (2_000, 300),
            (2_000, 1_700),
            (2_300, 2_000),
            (2_700, 2_000),
            (3_000, 1_700),
            (3_000, 300),
            (3_300, 0),
            (9_000, 0),
        ];
        assert_eq!(way, wanted.map(|(x, y)| point(x, y)));
        // Without the corners it would be twice the height.
        let corners = 4.0 * 300.0 * (2.0 - std::f64::consts::SQRT_2);
        assert!((gain(&way) - (4_000.0 - corners)).abs() < 0.001);
    }

    #[test]
    fn bends_to_both_sides_go_on_from_each_other() {
        let bumps = [bump(2_000, true), bump(3_000, false)];
        let way = BENDS.way(9_000, &bumps, 2_000);
        assert!(way.contains(&point(3_000, 1_700)));
        assert!(way.contains(&point(3_000, -1_700)));
        assert!(!way.iter().any(|at| at.x == 3_000 && at.y.abs() < 1_700));
    }

    #[test]
    fn a_higher_way_is_longer() {
        let bumps = [bump(2_000, true), bump(3_000, false), bump(5_000, false)];
        let mut before = 0.0;
        for height in (0..4_000).step_by(50) {
            let way = BENDS.way(9_000, &bumps, height);
            assert!(gain(&way) >= before);
            assert!(
                way.windows(2)
                    .all(|part| heading(part[0], part[1]).is_some())
            );
            before = gain(&way);
        }
        let low = BENDS.way(9_000, &bumps[..1], 100);
        assert_eq!(low.len(), 6);
    }
}
