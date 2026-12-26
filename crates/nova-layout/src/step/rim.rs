//! The lines that a board is cut along, with their round pieces as they are.

use std::collections::HashMap;

use nova_core::{Arc, Area, Board, Contour, Point};

use crate::shape::{Clip, doubled_size};
use crate::{Blob, Bore};

/// How far straight pieces are from the holes that they stand for, in
/// nanometers.
const ERROR: f64 = 2_000.0;

/// A place on the board in millimeters, where `y` grows upward.
pub(super) type Spot = [f64; 2];

/// How a line goes on from a place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Way {
    Straight,
    Round {
        middle: Spot,
        radius: f64,
        /// Whether the middle is to the left.
        is_left: bool,
    },
}

/// A closed line: its corners, and how it goes on from each to the next one.
/// One that is round all the way has a single corner.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Rim(pub Vec<(Spot, Way)>);

/// A flat body without what is cut out of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Plate {
    /// The line around it, to the left of which it is.
    pub outline: Rim,
    /// The lines around the holes in it, to the left of which it is as well.
    pub holes: Vec<Rim>,
}

/// Which place of the design is the origin of the file.
#[derive(Debug, Clone, Copy)]
pub(super) struct Origin(pub Point);

impl Origin {
    pub fn spot(&self, x: f64, y: f64) -> Spot {
        [
            (x - self.0.x as f64) / 1e6,
            // Not the other way around and negative, which could be `-0`.
            (self.0.y as f64 - y) / 1e6,
        ]
    }

    pub fn at(&self, point: Point) -> Spot {
        self.spot(point.x as f64, point.y as f64)
    }
}

impl Rim {
    /// The rectangle between two corners.
    pub fn rectangle([left, low]: Spot, [right, high]: Spot) -> Self {
        let corners = [[left, low], [right, low], [right, high], [left, high]];
        Rim(corners.map(|corner| (corner, Way::Straight)).to_vec())
    }

    fn polygon(points: &[Point], origin: Origin) -> Self {
        let corners = points
            .iter()
            .map(|point| (origin.at(*point), Way::Straight));
        Rim(corners.collect())
    }

    fn contour(contour: &Contour, origin: Origin) -> Self {
        let corners = &contour.corners;
        let mut rim = Rim::default();
        for (index, corner) in corners.iter().enumerate() {
            let from = origin.at(corner.at);
            let next = corners[(index + 1) % corners.len()].at;
            let Some(over) = corner.over else {
                if corner.at != next {
                    rim.0.push((from, Way::Straight));
                }
                continue;
            };
            match Arc::through(corner.at, over, next) {
                Some(arc) => {
                    let way = Way::Round {
                        middle: origin.spot(arc.center.0, arc.center.1),
                        radius: arc.radius / 1e6,
                        // Angles grow clockwise in the design.
                        is_left: arc.sweep < 0.0,
                    };
                    rim.0.push((from, way));
                }
                None => {
                    rim.0.push((from, Way::Straight));
                    rim.0.push((origin.at(over), Way::Straight));
                }
            }
        }
        rim
    }

    /// The line around a hole, if it is a round or a long one.
    fn hole(blob: &Blob, origin: Origin) -> Option<Self> {
        let radius = blob.radius as f64 / 1e6;
        let round = |middle| Way::Round {
            middle,
            radius,
            is_left: true,
        };
        let (a, b) = match blob.core[..] {
            [a] => (a, a),
            [a, b] => (a, b),
            _ => return None,
        };
        if blob.radius <= 0 {
            return None;
        }
        let (a, b) = (origin.at(a), origin.at(b));
        let along = [b[0] - a[0], b[1] - a[1]];
        let length = along[0].hypot(along[1]);
        if length == 0.0 {
            return Some(Rim(vec![([a[0] + radius, a[1]], round(a))]));
        }
        let [x, y] = along.map(|part| part / length * radius);
        Some(Rim(vec![
            ([a[0] + y, a[1] - x], Way::Straight),
            ([b[0] + y, b[1] - x], round(b)),
            ([b[0] - y, b[1] + x], Way::Straight),
            ([a[0] - y, a[1] + x], round(a)),
        ]))
    }

    /// The corners, each with how it goes on and the next one.
    pub fn steps(&self) -> impl Iterator<Item = (Spot, Way, Spot)> {
        let next = self.0.iter().cycle().skip(1);
        (self.0.iter().zip(next)).map(|((from, way), (to, _))| (*from, *way, *to))
    }

    /// How much is inside of it, which is negative if it goes clockwise.
    fn size(&self) -> f64 {
        let steps = self.steps();
        let sizes = steps.map(|(from, way, to)| {
            let straight = (from[0] * to[1] - from[1] * to[0]) / 2.0;
            let Way::Round {
                middle,
                radius,
                is_left,
            } = way
            else {
                return straight;
            };
            // What is between the arc and the straight line.
            let angle = |spot: Spot| (spot[1] - middle[1]).atan2(spot[0] - middle[0]);
            let (from, to) = if is_left { (from, to) } else { (to, from) };
            let turn = (angle(to) - angle(from)).rem_euclid(std::f64::consts::TAU);
            let turn = if turn == 0.0 {
                std::f64::consts::TAU
            } else {
                turn
            };
            let piece = radius * radius * (turn - turn.sin()) / 2.0;
            straight + if is_left { piece } else { -piece }
        });
        sizes.sum()
    }

    /// The same line the other way around.
    fn reversed(&self) -> Self {
        let steps = self.steps().collect::<Vec<_>>().into_iter().rev();
        let steps = steps.map(|(_, way, to)| match way {
            Way::Straight => (to, way),
            Way::Round {
                middle,
                radius,
                is_left,
            } => {
                let is_left = !is_left;
                let way = Way::Round {
                    middle,
                    radius,
                    is_left,
                };
                (to, way)
            }
        });
        Rim(steps.collect())
    }

    /// The line so that what is inside is to the left of it, or else to the
    /// right.
    fn around(self, is_left: bool) -> Self {
        match (self.size() > 0.0) == is_left {
            true => self,
            false => self.reversed(),
        }
    }
}

/// What tells closed lines apart: how much is inside of one, and between which
/// places it is.
type Key = (u128, Point, Point);

fn key(line: &[Point]) -> Option<Key> {
    let Area { from, to } = Area::around(line.iter().copied())?;
    Some((doubled_size(line).unsigned_abs(), from, to))
}

/// The board without the holes through it, in as many pieces as it has.
///
/// What is where is worked out with straight pieces for what is round. A line
/// that comes out of that as it went in is then taken as it is. One that was
/// cut by another keeps its straight pieces.
pub(super) fn plates(board: &Board, bores: &[&Bore], origin: Origin) -> Vec<Plate> {
    let mut clip = Clip::default();
    let mut known: HashMap<Key, Rim> = HashMap::new();
    for (_, contour) in board.edges() {
        let points = contour.points();
        clip.add_around(0, &points);
        known.extend(key(&points).map(|key| (key, Rim::contour(contour, origin))));
    }
    for bore in bores {
        let lines = bore.blob.outlines(ERROR, false);
        lines.iter().for_each(|line| clip.add_around(1, line));
        if let ([line], Some(rim)) = (&lines[..], Rim::hole(&bore.blob, origin)) {
            known.extend(key(line).map(|key| (key, rim)));
        }
    }
    let rim = |line: &Vec<Point>, is_left: bool| {
        let known = key(line).and_then(|key| known.get(&key));
        let rim = known.cloned();
        rim.unwrap_or_else(|| Rim::polygon(line, origin))
            .around(is_left)
    };
    let islands = clip.islands(|counts| counts[0] % 2 != 0 && counts[1] == 0);
    let plates = islands.iter().map(|island| Plate {
        outline: rim(&island.outline, true),
        holes: island.holes.iter().map(|hole| rim(hole, false)).collect(),
    });
    plates.collect()
}
