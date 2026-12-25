//! Two lines side by side: where they are next to the middle between them, and
//! how they come together from two places.

use std::f64::consts::SQRT_2;

use nova_core::Point;

use super::route::{bend, delta};
use super::walk::{corners_of, heading, length, turned};

/// After how much more straight way two lines can come together, in widths of
/// what is between their middles. The first that has room is taken.
const LATER: [i64; 7] = [0, 1, 2, 4, 8, 16, 32];

/// How much two lines side by side are apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Lanes {
    /// How far each is from the middle.
    pub away: i64,
    /// The same along both axes, where they go halfway between.
    slanted: i64,
}

/// One step in a direction, which is given in eighths of a turn.
fn step(heading: u8) -> Point {
    let (x, y) = [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ][usize::from(heading % 8)];
    Point { x, y }
}

fn is_slanted(heading: u8) -> bool {
    heading % 2 == 1
}

fn moved(at: Point, way: Point, count: i64) -> Point {
    Point {
        x: at.x + way.x * count,
        y: at.y + way.y * count,
    }
}

/// How many steps a length is in a direction.
fn steps(length: i64, heading: u8) -> i64 {
    match is_slanted(heading) {
        true => (length as f64 / SQRT_2).ceil() as i64,
        false => length,
    }
}

/// Where two lines cross that go through these points in these directions.
fn crossing(one: (Point, u8), two: (Point, u8)) -> Option<Point> {
    let (way, other) = (step(one.1), step(two.1));
    let across = |a: Point, b: Point| a.x * b.y - a.y * b.x;
    let turn = across(way, other);
    // All points here are so that it comes out even.
    (turn != 0).then(|| moved(one.0, way, across(delta(one.0, two.0), other) / turn))
}

/// The same way without points on it that are no corners.
pub(super) fn straightened(line: Vec<Point>) -> Vec<Point> {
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

/// Both lines next to a way.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Beside {
    pub lines: [Vec<Point>; 2],
    /// Whether every part of both goes on as the way does. On the inner side of
    /// corners there may be no room for that.
    pub is_even: bool,
}

impl Lanes {
    /// Lines whose middles are this far from each other.
    pub(super) fn new(apart: i64) -> Self {
        Lanes {
            away: (apart + 1) / 2,
            slanted: (apart as f64 / SQRT_2 / 2.0).ceil() as i64,
        }
    }

    /// Where both lines are when they go on in a direction and the middle is at
    /// this point.
    pub(super) fn at(self, middle: Point, heading: u8) -> [Point; 2] {
        let Point { x, y } = step(heading);
        let away = match is_slanted(heading) {
            true => self.slanted,
            false => self.away,
        };
        [(y, -x), (-y, x)].map(|(x, y)| moved(middle, Point { x, y }, away))
    }

    /// The point from which they can turn after they came to this one.
    pub(super) fn beyond(self, at: Point, heading: u8) -> Point {
        moved(at, step(heading), steps(self.away, heading) + 1)
    }

    /// Both lines next to a way. There are none next to one that turns back or
    /// leads nowhere.
    pub(super) fn beside(self, way: &[Point]) -> Option<Beside> {
        // Where it goes straight on there is no corner.
        let mut corners: Vec<Point> = Vec::new();
        let mut headings: Vec<u8> = Vec::new();
        for point in way {
            let Some(last) = corners.last_mut() else {
                corners.push(*point);
                continue;
            };
            let Some(heading) = heading(*last, *point) else {
                continue;
            };
            match headings.last() {
                Some(before) if *before == heading => *last = *point,
                Some(before) if turned(*before, heading) == 4 => return None,
                _ => {
                    corners.push(*point);
                    headings.push(heading);
                }
            }
        }
        let (first, last) = (*headings.first()?, *headings.last()?);
        let ends = [
            self.at(corners[0], first),
            self.at(corners[corners.len() - 1], last),
        ];
        let mut is_even = true;
        let mut lines = [Vec::new(), Vec::new()];
        for (lane, line) in lines.iter_mut().enumerate() {
            line.push(ends[0][lane]);
            for (corner, headings) in corners[1..].iter().zip(headings.windows(2)) {
                let [before, after] = [headings[0], headings[1]];
                let [one, two] = [before, after].map(|heading| self.at(*corner, heading)[lane]);
                line.push(crossing((one, before), (two, after))?);
            }
            line.push(ends[1][lane]);
            let parts = line.windows(2).zip(&headings);
            is_even &= parts
                .into_iter()
                .all(|(part, own)| heading(part[0], part[1]) == Some(*own));
        }
        Some(Beside { lines, is_even })
    }
}

/// How two lines come from two places to where they go on side by side.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Gate {
    /// The ways of both from their places to there.
    pub lines: [Vec<Point>; 2],
    /// Where the middle between them is there.
    pub at: Point,
    /// In which direction they go on.
    pub heading: u8,
    /// On which side the first one is then.
    pub lane: usize,
    /// How long the way is, with its corners.
    pub cost: i64,
}

impl Gate {
    /// The point from which they can turn.
    pub(super) fn beyond(&self, lanes: Lanes) -> Point {
        lanes.beyond(self.at, self.heading)
    }
}

/// The gates from two places that go on in a direction, with the first one on
/// this side. The shorter ones come first.
pub(super) fn gates(
    from: [Point; 2],
    lanes: Lanes,
    going: u8,
    lane: usize,
) -> impl Iterator<Item = Gate> {
    let way = step(going);
    let middle = Point {
        x: from[0].x + (from[1].x - from[0].x).div_euclid(2),
        y: from[0].y + (from[1].y - from[0].y).div_euclid(2),
    };
    let between = delta(from[1], from[0]);
    let long = if is_slanted(going) { SQRT_2 } else { 1.0 };
    let along = (between.x * way.x + between.y * way.y).abs() as f64 / long;
    let aside = (between.x * way.y - between.y * way.x).abs() as f64 / long;
    // They go halfway between until they are as near as they should be.
    let least = along / 2.0 + (aside / 2.0 - lanes.away as f64).abs();
    let ways = LATER.into_iter().flat_map(move |later| {
        let length = least.ceil() as i64 + later * 2 * lanes.away;
        let at = moved(middle, way, steps(length, going));
        [true, false].map(|straight_first| (at, straight_first))
    });
    ways.filter_map(move |(at, straight_first)| {
        let places = lanes.at(at, going);
        let to = [places[lane], places[1 - lane]];
        let mut lines = [Vec::new(), Vec::new()];
        let mut costs = [0, 0];
        for (number, line) in lines.iter_mut().enumerate() {
            let (from, to) = (from[number], to[number]);
            let points = [Some(from), bend(from, to, straight_first), Some(to)];
            line.extend(points.into_iter().flatten());
            line.dedup();
            let mut before = None;
            for part in line.windows(2) {
                let own = heading(part[0], part[1])?;
                if turned(own, going) > 1 {
                    return None;
                }
                costs[number] += length(part[0], part[1]) + corners_of(before, Some(own));
                before = Some(own);
            }
            costs[number] += corners_of(before, Some(going));
        }
        Some(Gate {
            lines,
            at,
            heading: going,
            lane,
            // It is better if both are as long.
            cost: (costs[0] + costs[1]) / 2 + (costs[0] - costs[1]).abs(),
        })
    })
}

/// On which sides the first of two places can be when they go on in a
/// direction.
pub(super) fn sides(from: [Point; 2], heading: u8) -> &'static [usize] {
    let way = step(heading);
    let between = delta(from[1], from[0]);
    match (between.x * way.y - between.y * way.x).signum() {
        1 => &[0],
        -1 => &[1],
        _ => &[0, 1],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_core::distance;

    fn point(x: i64, y: i64) -> Point {
        Point { x, y }
    }

    #[test]
    fn lines_stay_as_far_from_the_way_around_corners() {
        let lanes = Lanes::new(400);
        let way = [
            point(0, 0),
            point(5_000, 0),
            point(9_000, 4_000),
            point(9_000, 9_000),
            point(7_000, 11_000),
        ];
        let Beside { lines, is_even } = lanes.beside(&way).unwrap();
        assert!(is_even);
        assert_eq!([lines[0][0], lines[1][0]], [point(0, -200), point(0, 200)]);
        for line in &lines {
            assert_eq!(line.len(), 5);
            for (part, middle) in line.windows(2).zip(way.windows(2)) {
                let own = heading(part[0], part[1]);
                assert_eq!(own, heading(middle[0], middle[1]));
                let way = delta(middle[0], middle[1]);
                let from = delta(middle[0], part[0]);
                let across = (way.x * from.y - way.y * from.x).abs() as f64;
                let away = across / distance(middle[0], middle[1]);
                assert!((200.0..202.0).contains(&away), "{away}");
            }
        }
        // Points on the way are no corners.
        let straight = [way[0], point(1_000, 0), point(1_000, 0), way[1]];
        assert_eq!(lanes.beside(&straight).unwrap().lines[0].len(), 2);
    }

    #[test]
    fn a_way_can_be_too_short_for_two_lines() {
        let lanes = Lanes::new(400);
        let around = [
            point(0, 0),
            point(5_000, 0),
            point(5_100, 100),
            point(5_100, 5_000),
        ];
        assert!(!lanes.beside(&around).unwrap().is_even);
        // To the side and on there is always room.
        let aside = [
            point(0, 0),
            point(5_000, 0),
            point(5_100, 100),
            point(9_000, 100),
        ];
        assert!(lanes.beside(&aside).unwrap().is_even);
        let back = [point(0, 0), point(5_000, 0), point(1_000, 0)];
        assert_eq!(lanes.beside(&back), None);
        assert_eq!(lanes.beside(&[point(0, 0)]), None);
    }

    #[test]
    fn two_lines_come_together() {
        let lanes = Lanes::new(400);
        let from = [point(0, -500), point(0, 500)];
        assert_eq!((sides(from, 0), sides(from, 4)), (&[0][..], &[1][..]));
        assert_eq!(sides(from, 2), [0, 1]);
        let gate = gates(from, lanes, 0, 0).next().unwrap();
        assert_eq!(gate.at, point(300, 0));
        assert_eq!(gate.lines[0], [point(0, -500), point(300, -200)]);
        assert_eq!(gate.lines[1], [point(0, 500), point(300, 200)]);
        // Where they are already side by side they just go on.
        let from = [point(0, -200), point(0, 200)];
        let gate = gates(from, lanes, 0, 0).next().unwrap();
        assert_eq!(
            (gate.at, gate.lines),
            (point(0, 0), from.map(|at| vec![at]))
        );
        for heading in 0..8 {
            for lane in sides(from, heading) {
                for gate in gates(from, lanes, heading, *lane) {
                    let places = lanes.at(gate.at, heading);
                    assert_eq!(gate.lines[0].last(), Some(&places[*lane]));
                    assert_eq!(gate.lines[1].last(), Some(&places[1 - *lane]));
                }
            }
        }
    }
}
