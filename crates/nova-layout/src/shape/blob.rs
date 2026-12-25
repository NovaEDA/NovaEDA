//! The one form that copper, holes and ink have.

use nova_core::{Area, Point, distance_to_line, is_inside};

/// Everything that is no further than a radius from a point, a line or a
/// filled polygon: a round pad is a point with a radius, a track is a line
/// with one, and a pad with round corners is a rectangle with one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Blob {
    /// One point, the two ends of a line, or the corners of a polygon.
    pub core: Vec<Point>,
    /// How far the blob goes beyond that, in nanometers.
    pub radius: i64,
}

/// What is between two blobs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap {
    /// How far their edges are apart. It is negative if the blobs overlap, but
    /// then does not say how much a polygon is inside of the other blob.
    pub width: f64,
    /// The middle of the narrowest place.
    pub at: Point,
}

impl Blob {
    /// A filled circle.
    pub fn dot(at: Point, radius: i64) -> Self {
        Blob {
            core: vec![at],
            radius,
        }
    }

    /// A line of a width with round ends.
    pub fn line(from: Point, to: Point, width: i64) -> Self {
        Blob {
            core: if from == to {
                vec![from]
            } else {
                vec![from, to]
            },
            radius: width / 2,
        }
    }

    /// A filled polygon.
    pub fn polygon(corners: Vec<Point>) -> Self {
        Blob {
            core: corners,
            radius: 0,
        }
    }

    /// The rectangle around it.
    pub fn area(&self) -> Area {
        grown(
            Area::around(self.core.iter().copied()).unwrap_or_default(),
            self.radius,
        )
    }

    /// The middle of the rectangle around it.
    pub fn middle(&self) -> Point {
        let Area { from, to } = self.area();
        Point {
            x: from.x + (to.x - from.x) / 2,
            y: from.y + (to.y - from.y) / 2,
        }
    }

    /// The blob that goes further by so much everywhere.
    pub fn inflated(&self, by: i64) -> Self {
        Blob {
            core: self.core.clone(),
            radius: self.radius.saturating_add(by),
        }
    }

    /// How far a point is from it, which is nothing for one that is inside.
    pub fn distance(&self, point: Point) -> f64 {
        if self.core.len() > 2 && is_inside(point, &self.core) {
            return 0.0;
        }
        let sides = self.sides();
        let nearest = sides.map(|(from, to)| distance_to_line(point, from, to));
        let nearest = nearest.fold(f64::INFINITY, f64::min);
        (nearest - self.radius as f64).max(0.0)
    }

    /// The point in the middle of a line that is nearest to another one.
    pub(crate) fn nearest_of_line(&self, point: Point) -> Point {
        let Some((from, to)) = self.sides().next() else {
            return point;
        };
        let (x, y) = nearest_on_line(point, from, to);
        Point {
            x: x.round() as i64,
            y: y.round() as i64,
        }
    }

    /// The straight lines that the core is made of. A point is one that goes
    /// nowhere.
    pub(crate) fn sides(&self) -> impl Iterator<Item = (Point, Point)> + Clone {
        let core = &self.core;
        let count = if core.len() < 3 { 1 } else { core.len() };
        let ends = move |at: usize| Some((*core.get(at)?, core[(at + 1) % core.len()]));
        (0..count).filter_map(ends)
    }

    /// The narrowest place between two blobs.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::Point;
    /// use nova_layout::Blob;
    ///
    /// let dot = Blob::dot(Point { x: 0, y: 0 }, 10);
    /// let line = Blob::line(Point { x: 50, y: -9 }, Point { x: 50, y: 9 }, 20);
    /// let gap = dot.gap(&line);
    /// assert_eq!((gap.width, gap.at), (30.0, Point { x: 25, y: 0 }));
    /// ```
    pub fn gap(&self, other: &Blob) -> Gap {
        let radii = self.radius as f64 + other.radius as f64;
        let (away, a, b) = self.nearest(other);
        // From the edge of the one half of the way to that of the other.
        let along = match away {
            0.0 => 0.0,
            _ => ((self.radius as f64 + (away - radii) / 2.0) / away).clamp(0.0, 1.0),
        };
        let at = |a: f64, b: f64| (a + (b - a) * along).round() as i64;
        Gap {
            width: away - radii,
            at: Point {
                x: at(a.0, b.0),
                y: at(a.1, b.1),
            },
        }
    }

    /// How far the cores are apart, and the point of each that is nearest to
    /// the other.
    fn nearest(&self, other: &Blob) -> (f64, Spot, Spot) {
        for (outer, inner) in [(self, other), (other, self)] {
            if let Some(&first) = inner.core.first()
                && outer.core.len() > 2
                && is_inside(first, &outer.core)
            {
                return (0.0, spot(first), spot(first));
            }
        }
        let mut best = (f64::INFINITY, (0.0, 0.0), (0.0, 0.0));
        for a in self.sides() {
            for b in other.sides() {
                if at_least(a, b) >= best.0 {
                    continue;
                }
                let found = between_lines(a, b);
                if found.0 < best.0 {
                    best = found;
                }
                if best.0 == 0.0 {
                    return best;
                }
            }
        }
        best
    }

    /// How far the edge of a hole is inside of this blob, where it is nearest
    /// to that of the blob. It is negative if the hole goes beyond. The core
    /// of a hole is a point or a line.
    pub(crate) fn margin(&self, hole: &Blob) -> f64 {
        let is_in = |point: &Point| self.core.len() > 2 && is_inside(*point, &self.core);
        let nearest = |a: (Point, Point)| {
            let sides = self.sides().map(|side| between_lines(a, side).0);
            sides.fold(f64::INFINITY, f64::min)
        };
        let core = hole.core.iter();
        let depth = match hole.core.iter().all(is_in) {
            // A corner of the edge can be nearest to the middle of the line.
            true => hole.sides().map(nearest).fold(f64::INFINITY, f64::min),
            false => (core.filter(|point| !is_in(point)))
                .map(|point| -nearest((*point, *point)))
                .fold(0.0, f64::min),
        };
        depth + self.radius as f64 - hole.radius as f64
    }

    /// Whether a straight line between any two points of it stays inside.
    pub fn is_convex(&self) -> bool {
        self.core.len() < 3 || is_convex(&self.core)
    }

    /// Closed lines whose insides together are the blob. Straight pieces stand
    /// for what is round, none further than `error` from it: outside of it if
    /// `beyond`, and else inside.
    pub fn outlines(&self, error: f64, beyond: bool) -> Vec<Vec<Point>> {
        if self.radius <= 0 {
            return vec![self.core.clone()];
        }
        if self.is_convex() {
            return vec![around(&self.core, self.radius, error, beyond)];
        }
        let sides = self.sides();
        let sides = sides.map(|(from, to)| around(&[from, to], self.radius, error, beyond));
        std::iter::once(self.core.clone()).chain(sides).collect()
    }
}

type Spot = (f64, f64);

fn spot(point: Point) -> Spot {
    (point.x as f64, point.y as f64)
}

/// How far two lines are apart at least, which is known at once.
fn at_least(a: (Point, Point), b: (Point, Point)) -> f64 {
    let apart = |a: (i64, i64), b: (i64, i64)| {
        let (a, b) = ((a.0.min(a.1), a.0.max(a.1)), (b.0.min(b.1), b.0.max(b.1)));
        let gap = (b.0 as f64 - a.1 as f64).max(a.0 as f64 - b.1 as f64);
        gap.max(0.0)
    };
    let x = apart((a.0.x, a.1.x), (b.0.x, b.1.x));
    let y = apart((a.0.y, a.1.y), (b.0.y, b.1.y));
    x.max(y)
}

/// The area that goes further by so much on every side.
pub(crate) fn grown(area: Area, by: i64) -> Area {
    Area {
        from: Point {
            x: area.from.x.saturating_sub(by),
            y: area.from.y.saturating_sub(by),
        },
        to: Point {
            x: area.to.x.saturating_add(by),
            y: area.to.y.saturating_add(by),
        },
    }
}

/// How far two straight lines are apart, and where they are nearest.
fn between_lines(a: (Point, Point), b: (Point, Point)) -> (f64, Spot, Spot) {
    if let Some(at) = crossing(a, b) {
        return (0.0, at, at);
    }
    // Without a crossing an end of one of them is nearest.
    let mut best = (f64::INFINITY, (0.0, 0.0), (0.0, 0.0));
    let mut consider = |point: Point, (from, to): (Point, Point), swap: bool| {
        let other = nearest_on_line(point, from, to);
        let own = spot(point);
        let away = (own.0 - other.0).hypot(own.1 - other.1);
        if away < best.0 {
            best = if swap {
                (away, other, own)
            } else {
                (away, own, other)
            };
        }
    };
    consider(a.0, b, false);
    consider(a.1, b, false);
    consider(b.0, a, true);
    consider(b.1, a, true);
    best
}

fn nearest_on_line(point: Point, from: Point, to: Point) -> Spot {
    let ((px, py), (ax, ay), (bx, by)) = (spot(point), spot(from), spot(to));
    let (dx, dy) = (bx - ax, by - ay);
    let squared = dx * dx + dy * dy;
    let along = match squared {
        0.0 => 0.0,
        _ => (((px - ax) * dx + (py - ay) * dy) / squared).clamp(0.0, 1.0),
    };
    (ax + along * dx, ay + along * dy)
}

/// Where two lines cross, each between its ends.
fn crossing(a: (Point, Point), b: (Point, Point)) -> Option<Spot> {
    let ((ax, ay), (bx, by)) = (spot(a.0), spot(a.1));
    let ((cx, cy), (dx, dy)) = (spot(b.0), spot(b.1));
    let (rx, ry, sx, sy) = (bx - ax, by - ay, dx - cx, dy - cy);
    let cross = rx * sy - ry * sx;
    if cross == 0.0 {
        return None;
    }
    let (qx, qy) = (cx - ax, cy - ay);
    let along = (qx * sy - qy * sx) / cross;
    let beside = (qx * ry - qy * rx) / cross;
    ((0.0..=1.0).contains(&along) && (0.0..=1.0).contains(&beside))
        .then_some((ax + along * rx, ay + along * ry))
}

/// Whether a closed line turns the same way at every corner.
fn is_convex(corners: &[Point]) -> bool {
    let count = corners.len();
    let turns = (0..count).map(|at| {
        let [a, b, c] = [0, 1, 2].map(|next| spot(corners[(at + next) % count]));
        (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0)
    });
    let (mut left, mut right) = (false, false);
    for turn in turns {
        left |= turn < 0.0;
        right |= turn > 0.0;
    }
    // A star turns one way too, but goes around more than once.
    !(left && right) && winds_once(corners)
}

/// Whether a line that turns only one way goes around once.
fn winds_once(corners: &[Point]) -> bool {
    let count = corners.len();
    let sides = (0..count).map(|at| {
        let (a, b) = (spot(corners[at]), spot(corners[(at + 1) % count]));
        b.0 - a.0
    });
    let ways: Vec<bool> = sides.filter(|x| *x != 0.0).map(|x| x > 0.0).collect();
    let changes = (0..ways.len()).filter(|&at| ways[at] != ways[(at + 1) % ways.len()]);
    changes.count() <= 2
}

/// The edge of all that is no further than `radius` from a point, a line or a
/// convex polygon.
fn around(core: &[Point], radius: i64, error: f64, beyond: bool) -> Vec<Point> {
    use std::f64::consts::{PI, TAU};
    let radius = radius as f64;
    let step = 2.0 * (1.0 - error / radius.max(2.0 * error)).acos();
    // Straight pieces outside of a circle touch it with their middle.
    let reach = |pieces: f64, sweep: f64| match beyond {
        true => radius / (sweep / pieces / 2.0).cos(),
        false => radius,
    };
    let point = |at: Point, reach: f64, angle: f64| Point {
        x: at.x.saturating_add((reach * angle.cos()).round() as i64),
        y: at.y.saturating_add((reach * angle.sin()).round() as i64),
    };
    let mut core = core.to_vec();
    core.dedup();
    if core.len() > 1 && core.first() == core.last() {
        core.pop();
    }
    if let [at] = core[..] {
        let pieces = (TAU / step / 4.0).ceil().clamp(1.0, 64.0) * 4.0;
        let reach = reach(pieces, TAU);
        let turn = if beyond { 0.5 } else { 0.0 };
        let angles = (0..pieces as usize).map(|piece| (piece as f64 + turn) / pieces * TAU);
        return angles.map(|angle| point(at, reach, angle)).collect();
    }
    let count = core.len();
    let doubled: f64 = (0..count)
        .map(|at| (spot(core[at]), spot(core[(at + 1) % count])))
        .map(|(a, b)| a.0 * b.1 - a.1 * b.0)
        .sum();
    if doubled < 0.0 {
        core.reverse();
    }
    // The way away from each side, which is right of it.
    let away = |at: usize| {
        let (a, b) = (spot(core[at % count]), spot(core[(at + 1) % count]));
        (a.0 - b.0).atan2(b.1 - a.1)
    };
    let mut edge = Vec::new();
    for (at, &corner) in core.iter().enumerate() {
        let (start, end) = (away(at + count - 1), away(at));
        let sweep = (end - start).rem_euclid(TAU);
        // Rounding can make a straight corner turn back a little.
        let sweep = if sweep > PI + 1e-6 { 0.0 } else { sweep };
        let pieces = (sweep / step).ceil().clamp(1.0, 128.0);
        if beyond {
            // From side to side, with the corners between them further out.
            let reach = reach(pieces, sweep);
            edge.push(point(corner, radius, start));
            for piece in 0..pieces as usize {
                let angle = start + sweep * (piece as f64 + 0.5) / pieces;
                edge.push(point(corner, reach, angle));
            }
            edge.push(point(corner, radius, end));
        } else {
            for piece in 0..=pieces as usize {
                edge.push(point(corner, radius, start + sweep * piece as f64 / pieces));
            }
        }
    }
    edge.dedup();
    if edge.len() > 1 && edge.first() == edge.last() {
        edge.pop();
    }
    edge
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i64, y: i64) -> Point {
        Point { x, y }
    }

    fn square(from: i64, to: i64) -> Vec<Point> {
        vec![at(from, from), at(to, from), at(to, to), at(from, to)]
    }

    #[test]
    fn gaps_are_from_edge_to_edge() {
        let a = Blob::line(at(0, 0), at(100, 0), 20);
        let gap = a.gap(&Blob::line(at(50, 60), at(50, 160), 40));
        assert_eq!((gap.width, gap.at), (30.0, at(50, 25)));
        // The order does not matter.
        let gap = Blob::line(at(50, 60), at(50, 160), 40).gap(&a);
        assert_eq!((gap.width, gap.at), (30.0, at(50, 25)));
        assert!(a.gap(&Blob::line(at(50, -50), at(50, 50), 2)).width < 0.0);
        let inside = Blob::polygon(square(-500, 500)).gap(&Blob::dot(at(3, 3), 5));
        assert_eq!((inside.width, inside.at), (-5.0, at(3, 3)));
        assert_eq!(Blob::polygon(square(0, 10)).distance(at(13, 14)), 5.0);
        assert_eq!(Blob::polygon(square(0, 10)).distance(at(5, 5)), 0.0);
    }

    /// How far the edge is from what it is to be, at the most.
    fn furthest(blob: &Blob, edge: &[Point]) -> (f64, f64) {
        let core = Blob {
            radius: 0,
            ..blob.clone()
        };
        let mut found = (f64::INFINITY, 0.0f64);
        for (index, from) in edge.iter().enumerate() {
            let to = edge[(index + 1) % edge.len()];
            for part in 0..=10 {
                let on = at(
                    from.x + (to.x - from.x) * part / 10,
                    from.y + (to.y - from.y) * part / 10,
                );
                let off = core.distance(on) - blob.radius as f64;
                found = (found.0.min(off), found.1.max(off));
            }
        }
        found
    }

    #[test]
    fn outlines_stay_on_their_side_of_the_edge() {
        let turned = vec![at(0, 0), at(90_000, 50_000), at(40_000, 140_000)];
        for core in [
            vec![at(5, 5)],
            vec![at(0, 0), at(70_000, 30_000)],
            square(0, 200_000),
            turned.clone(),
            turned.into_iter().rev().collect(),
        ] {
            let blob = Blob {
                core,
                radius: 100_000,
            };
            for beyond in [false, true] {
                let [edge] = &blob.outlines(500.0, beyond)[..] else {
                    panic!("{blob:?} is convex");
                };
                let (low, high) = furthest(&blob, edge);
                let (least, most) = if beyond { (-2.0, 520.0) } else { (-502.0, 2.0) };
                assert!(
                    low >= least && high <= most,
                    "{low} {high} {beyond} {blob:?}"
                );
            }
        }
    }

    #[test]
    fn a_polygon_with_a_notch_is_not_filled_up() {
        let notched = vec![at(0, 0), at(90, 0), at(90, 90), at(45, 20), at(0, 90)];
        assert!(!is_convex(&notched) && is_convex(&square(0, 5)));
        let star = [(0, -10), (6, 8), (-10, -3), (10, -3), (-6, 8)].map(|(x, y)| at(x, y));
        assert!(!is_convex(&star));
        let blob = Blob {
            core: notched,
            radius: 3,
        };
        assert_eq!(blob.outlines(1.0, false).len(), 6);
    }
}
