//! The shortest way around what is in the way.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

use nova_core::Point;

use super::route::{bend, delta};
use crate::Blob;

/// How many ways are tried before it is given up, unless less is allowed.
const MOST_TRIES: usize = 6_000;

/// Around how many things in the way it is looked from one point.
pub(super) const MOST_HURDLES: usize = 12;

/// How much longer a way may be for one corner less, in nanometers.
const CORNER: i64 = 50_000;

/// What a turn by so many eighths counts, in corners. Sharp ones are hard to
/// etch.
const TURNS: [i64; 5] = [0, 1, 4, 12, 24];

/// Eight corners around something that is in the way. Between two that follow
/// each other a track can go along the grid or halfway between.
pub(super) type Hurdle = [Point; 8];

/// The corners that are at least `away` from everything of a convex blob.
pub(super) fn corners_around(blob: &Blob, away: i64) -> Hurdle {
    let beyond = blob.radius.saturating_add(away);
    let slanted = (beyond as f64 * std::f64::consts::SQRT_2).ceil() as i64;
    let most = |of: &dyn Fn(&Point) -> i64, more: i64| {
        let most = blob.core.iter().map(of).max();
        most.unwrap_or_default() + more
    };
    let (right, left) = (most(&|p| p.x, beyond), most(&|p| -p.x, beyond));
    let (down, up) = (most(&|p| p.y, beyond), most(&|p| -p.y, beyond));
    let right_down = most(&|p| p.x + p.y, slanted);
    let left_down = most(&|p| p.y - p.x, slanted);
    let left_up = most(&|p| -p.x - p.y, slanted);
    let right_up = most(&|p| p.x - p.y, slanted);
    [
        (right, right_down - right),
        (right_down - down, down),
        (down - left_down, down),
        (-left, left_down - left),
        (-left, left - left_up),
        (up - left_up, -up),
        (right_up - up, -up),
        (right, right - right_up),
    ]
    .map(|(x, y)| Point { x, y })
}

/// How far along a line it goes into what the corners are around, and how far
/// along it comes out: from 0 at the beginning to 1 at the end.
pub(super) fn span_in(hurdle: &Hurdle, from: Point, to: Point) -> Option<(f64, f64)> {
    let way = delta(from, to);
    let (mut first, mut last) = (0.0_f64, 1.0_f64);
    for (number, corner) in hurdle.iter().enumerate() {
        let side = delta(*corner, hurdle[(number + 1) % hurdle.len()]);
        let own = delta(*corner, from);
        let across = |of: Point| side.x as f64 * of.y as f64 - side.y as f64 * of.x as f64;
        // How far inside of this side the line begins, and how much further it
        // goes in until its end.
        let (inside, more) = (across(own), across(way));
        if more == 0.0 {
            if inside < 0.0 {
                return None;
            }
            continue;
        }
        let meets = -inside / more;
        match more > 0.0 {
            true => first = first.max(meets),
            false => last = last.min(meets),
        }
    }
    (first <= last).then_some((first, last))
}

/// The point on the lines between the corners that is nearest to another one.
fn nearest_of(hurdle: &Hurdle, at: Point) -> impl Iterator<Item = Point> {
    (0..hurdle.len()).map(move |number| {
        let (from, to) = (hurdle[number], hurdle[(number + 1) % hurdle.len()]);
        let way = delta(from, to);
        let long = way.x.abs().max(way.y.abs());
        let (x, y) = (way.x.signum(), way.y.signum());
        let own = delta(from, at);
        let along = (own.x * x + own.y * y) / (x.abs() + y.abs()).max(1);
        let along = along.clamp(0, long);
        Point {
            x: from.x + along * x,
            y: from.y + along * y,
        }
    })
}

/// A part of a way: to a point, with a bend before it or without one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Leg {
    pub bend: Option<Point>,
    pub to: Point,
}

/// How long the way to a point is along the grid and halfway between.
pub(super) fn length(from: Point, to: Point) -> i64 {
    let Point { x, y } = delta(from, to);
    let (long, short) = (x.abs().max(y.abs()), x.abs().min(y.abs()));
    long + (short as f64 * (std::f64::consts::SQRT_2 - 1.0)) as i64
}

/// The way from one point to another, in eighths of a turn.
pub(super) fn heading(from: Point, to: Point) -> Option<u8> {
    let Point { x, y } = delta(from, to);
    Some(match (x.signum(), y.signum()) {
        (1, 0) => 0,
        (1, 1) => 1,
        (0, 1) => 2,
        (-1, 1) => 3,
        (-1, 0) => 4,
        (-1, -1) => 5,
        (0, -1) => 6,
        (1, -1) => 7,
        _ => return None,
    })
}

/// How far apart two directions are, in eighths of a turn.
pub(super) fn turned(before: u8, after: u8) -> u8 {
    let turned = before.abs_diff(after);
    turned.min(8 - turned)
}

/// What it counts to go on in another direction.
pub(super) fn corners_of(before: Option<u8>, after: Option<u8>) -> i64 {
    let (Some(before), Some(after)) = (before, after) else {
        return 0;
    };
    TURNS[usize::from(turned(before, after))] * CORNER
}

/// What the corners of a leg count, and the direction in which it ends.
fn corners(from: Point, leg: Leg, before: Option<u8>) -> (i64, Option<u8>) {
    let corner = leg.bend.unwrap_or(leg.to);
    let first = heading(from, corner);
    let last = heading(corner, leg.to).or(first);
    (corners_of(before, first) + corners_of(first, last), last)
}

/// A place that can be reached.
struct Node {
    at: Point,
    cost: i64,
    heading: Option<u8>,
    before: usize,
    bend: Option<Point>,
}

/// Looks for a way. `probe` returns what is in the way of a line through some
/// points, the nearest first, and nothing if a track can go there.
pub(super) struct Walk<'p> {
    pub probe: &'p dyn Fn(&[Point]) -> Vec<Hurdle>,
    /// Whether a leg first goes along the grid, if both ways are as good.
    pub straight_first: bool,
    /// The direction in which the track comes to where it begins.
    pub heading: Option<u8>,
    /// The direction in which it goes on from where it ends.
    pub ending: Option<u8>,
    /// How many ways are tried before it is given up.
    pub most: usize,
    /// How many were tried.
    pub tries: usize,
}

impl<'p> Walk<'p> {
    pub(super) fn new(probe: &'p dyn Fn(&[Point]) -> Vec<Hurdle>) -> Self {
        Walk {
            probe,
            straight_first: true,
            heading: None,
            ending: None,
            most: MOST_TRIES,
            tries: 0,
        }
    }

    /// The best leg from one point to another with what its corners count, or
    /// what is in the way of it. `after` is how it goes on from there, if that
    /// is known.
    fn leg(
        &mut self,
        from: Point,
        to: Point,
        [before, after]: [Option<u8>; 2],
    ) -> Result<(i64, Leg, Option<u8>), Vec<Hurdle>> {
        let bends = [self.straight_first, !self.straight_first];
        let [first, second] = bends.map(|straight_first| bend(from, to, straight_first));
        let mut legs = vec![first];
        if second != first {
            legs.push(second);
        }
        let mut legs: Vec<_> = (legs.into_iter())
            .map(|bend| {
                let leg = Leg { bend, to };
                let (cost, heading) = corners(from, leg, before);
                (cost + corners_of(heading, after), leg, heading)
            })
            .collect();
        legs.sort_by_key(|(cost, ..)| *cost);
        let mut hurdles = Vec::new();
        for (cost, leg, heading) in legs {
            let points = [Some(from), leg.bend, Some(to)];
            let points: Vec<Point> = points.into_iter().flatten().collect();
            let found = (self.probe)(&points);
            // Where there is much it takes longer to look.
            self.tries += 1 + found.len() / 4;
            if found.is_empty() {
                return Ok((cost, leg, heading));
            }
            hurdles.extend(found.into_iter().take(1));
        }
        Err(hurdles)
    }

    /// The point nearest to another one that a track can end at.
    pub(super) fn nearest(&mut self, at: Point) -> Option<Point> {
        let mut open: VecDeque<Hurdle> = (self.probe)(&[at]).into();
        if open.is_empty() {
            return Some(at);
        }
        open.truncate(MOST_HURDLES);
        let mut met: HashSet<Hurdle> = open.iter().copied().collect();
        let mut best: Option<(i64, Point)> = None;
        while let Some(hurdle) = open.pop_front() {
            for point in nearest_of(&hurdle, at).chain(hurdle) {
                let away = length(at, point);
                if best.is_some_and(|(best, _)| best <= away) {
                    continue;
                }
                let found = (self.probe)(&[point]);
                if found.is_empty() {
                    best = Some((away, point));
                }
                for hurdle in found {
                    if met.len() < MOST_HURDLES && met.insert(hurdle) {
                        open.push_back(hurdle);
                    }
                }
            }
        }
        best.map(|(_, point)| point)
    }

    /// The shortest way from one point to another, if there is one.
    pub(super) fn find(&mut self, from: Point, to: Point) -> Option<Vec<Leg>> {
        if [from, to]
            .iter()
            .any(|end| !(self.probe)(&[*end]).is_empty())
        {
            // There is no need to look for a way.
            return None;
        }
        let mut nodes = vec![Node {
            at: from,
            cost: 0,
            heading: self.heading,
            before: 0,
            bend: None,
        }];
        let mut best = HashMap::from([(from, 0)]);
        let mut open = BinaryHeap::from([(Reverse(length(from, to)), Reverse(0_usize))]);
        while let Some((_, Reverse(number))) = open.pop() {
            let Node {
                at, cost, heading, ..
            } = nodes[number];
            if at == to {
                return Some(self.tightened(from, legs(&nodes, number)));
            }
            if best[&at] < cost {
                continue;
            }
            if self.tries > self.most {
                return None;
            }
            let mut goals = VecDeque::from([to]);
            let mut met: HashSet<Hurdle> = HashSet::new();
            while let Some(goal) = goals.pop_front() {
                let far = cost + length(at, goal);
                if goal == at || best.get(&goal).is_some_and(|best| *best <= far) {
                    continue;
                }
                let after = self.ending.filter(|_| goal == to);
                match self.leg(at, goal, [heading, after]) {
                    Ok((corners, leg, heading)) => {
                        let cost = far + corners;
                        if best.get(&goal).is_none_or(|best| cost < *best) {
                            best.insert(goal, cost);
                            open.push((Reverse(cost + length(goal, to)), Reverse(nodes.len())));
                            nodes.push(Node {
                                at: goal,
                                cost,
                                heading,
                                before: number,
                                bend: leg.bend,
                            });
                        }
                    }
                    Err(hurdles) => {
                        for hurdle in hurdles {
                            if met.len() < MOST_HURDLES && met.insert(hurdle) {
                                goals.extend(hurdle);
                            }
                        }
                    }
                }
            }
        }
        None
    }

    /// The same way with fewer corners, where it can go straight on.
    fn tightened(&mut self, from: Point, mut legs: Vec<Leg>) -> Vec<Leg> {
        let ending = self.ending;
        let cost = |legs: &[Leg]| {
            let (mut at, mut before, mut cost) = (from, self.heading, 0);
            for leg in legs {
                let (corners, heading) = corners(at, *leg, before);
                cost += length(at, leg.to) + corners;
                (at, before) = (leg.to, heading);
            }
            cost + corners_of(before, ending)
        };
        let straight_first = self.straight_first;
        let mut first = 0;
        while first < legs.len() {
            let start = first.checked_sub(1).map_or(from, |before| legs[before].to);
            let shorter = (first + 1..legs.len()).rev().find_map(|last| {
                let to = legs[last].to;
                [straight_first, !straight_first]
                    .into_iter()
                    .find_map(|way| {
                        let leg = Leg {
                            bend: bend(start, to, way),
                            to,
                        };
                        let mut shorter = legs[..first].to_vec();
                        shorter.push(leg);
                        shorter.extend(&legs[last + 1..]);
                        if cost(&shorter) >= cost(&legs) {
                            return None;
                        }
                        let points = [Some(start), leg.bend, Some(to)];
                        let points: Vec<Point> = points.into_iter().flatten().collect();
                        (self.probe)(&points).is_empty().then_some(shorter)
                    })
            });
            match shorter {
                Some(shorter) => legs = shorter,
                None => first += 1,
            }
        }
        legs
    }
}

/// The way to a node.
fn legs(nodes: &[Node], mut number: usize) -> Vec<Leg> {
    let mut legs = Vec::new();
    while number != 0 {
        let node = &nodes[number];
        legs.push(Leg {
            bend: node.bend,
            to: node.at,
        });
        number = node.before;
    }
    legs.reverse();
    legs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_goes_into_the_corners_and_out_again() {
        let corners = corners_around(&Blob::dot(Point { x: 0, y: 0 }, 0), 1_000);
        let span = |from: (i64, i64), to: (i64, i64)| {
            let [from, to] = [from, to].map(|(x, y)| Point { x, y });
            span_in(&corners, from, to)
        };
        assert_eq!(span((-2_000, 0), (2_000, 0)), Some((0.25, 0.75)));
        assert_eq!(span((0, 0), (0, -4_000)), Some((0.0, 0.25)));
        assert_eq!(span((-2_000, 1_001), (2_000, 1_001)), None);
        assert_eq!(span((2_000, 0), (3_000, 0)), None);
        assert_eq!(span((-10, 10), (10, 10)), Some((0.0, 1.0)));
    }

    #[test]
    fn corners_are_far_enough_and_no_further() {
        let blobs = [
            Blob::dot(Point { x: 5, y: -7 }, 1_000),
            Blob::line(Point { x: 0, y: 0 }, Point { x: 9_000, y: 4_000 }, 500),
            Blob::polygon(vec![
                Point { x: 0, y: 0 },
                Point { x: 8_000, y: 0 },
                Point { x: 8_000, y: 3_000 },
            ]),
        ];
        for blob in blobs {
            let corners = corners_around(&blob, 2_000);
            for (number, corner) in corners.iter().enumerate() {
                let next = corners[(number + 1) % 8];
                let side = Blob::line(*corner, next, 0);
                let away = side.gap(&blob).width;
                assert!((1_999.0..2_002.0).contains(&away), "{away} {blob:?}");
                let Point { x, y } = delta(*corner, next);
                assert!(x == 0 || y == 0 || x.abs() == y.abs(), "{corners:?}");
            }
        }
    }
}
