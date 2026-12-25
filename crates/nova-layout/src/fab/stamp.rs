//! Pads and holes as the forms that the formats of factories have a name for.

use nova_core::Point;

use crate::shape::Clip;
use crate::{Blob, Island};

/// A half and a quarter of a turn, in millidegrees.
const HALF: u32 = 180_000;
const QUARTER: u32 = 90_000;

/// The corners of a turned form are rounded, so its size is known only to this.
const STEP: i64 = 10;

/// How far the straight pieces that stand for round ones are from these.
const ERROR: f64 = 1_000.0;

/// A form around the origin, before it is turned.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Shape {
    /// A circle of a width.
    Round(i64),
    /// A lying line with round ends. It is wider than it is high.
    Long {
        /// How long it is with its ends.
        width: i64,
        /// How thick it is.
        height: i64,
    },
    /// A rectangle.
    Rect {
        /// From left to right.
        width: i64,
        /// From top to bottom.
        height: i64,
        /// The radius of its corners, or zero.
        corner: i64,
    },
    /// Any other form.
    Odd(Vec<Island>),
}

/// A form at a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Stamp {
    /// The form.
    pub shape: Shape,
    /// Where its middle is.
    pub at: Point,
    /// Its turn in millidegrees, counter-clockwise as seen from the front.
    pub turn: u32,
}

impl Stamp {
    /// Finds what the form of a blob is called.
    pub fn new(blob: &Blob) -> Self {
        let mut corners = blob.core.clone();
        corners.dedup();
        while corners.len() > 1 && corners.first() == corners.last() {
            corners.pop();
        }
        let wide = 2 * blob.radius;
        match corners[..] {
            [at] => Stamp {
                shape: Shape::Round(wide),
                at,
                turn: 0,
            },
            [a, b] => {
                let (length, turn) = way(a, b);
                Stamp {
                    shape: Shape::Long {
                        width: length + wide,
                        height: wide,
                    },
                    at: between(a, b),
                    turn: turn % HALF,
                }
            }
            [a, b, c, d] if is_rectangle([a, b, c, d]) => {
                let ((width, turn), (height, _)) = (way(a, b), way(b, c));
                let (width, height) = match turn % HALF >= QUARTER {
                    true => (height, width),
                    false => (width, height),
                };
                Stamp {
                    shape: Shape::Rect {
                        width: width + wide,
                        height: height + wide,
                        corner: blob.radius,
                    },
                    at: between(a, c),
                    turn: turn % QUARTER,
                }
            }
            _ => odd(blob),
        }
    }
}

/// Whether there is nothing of a blob to be seen.
pub(super) fn is_nothing(blob: &Blob) -> bool {
    blob.core.is_empty() || (blob.radius <= 0 && blob.core.len() < 3)
}

fn odd(blob: &Blob) -> Stamp {
    let at = blob.middle();
    Stamp {
        shape: Shape::Odd(covered(blob, at)),
        at,
        turn: 0,
    }
}

/// What a blob covers, seen from a point.
pub(super) fn covered(blob: &Blob, from: Point) -> Vec<Island> {
    let mut clip = Clip::default();
    for mut line in blob.outlines(ERROR, false) {
        for point in &mut line {
            point.x -= from.x;
            point.y -= from.y;
        }
        clip.add_around(0, &line);
    }
    clip.islands(|counts| counts[0] != 0)
}

/// How long the way from one point to another is, and where it goes to.
fn way(from: Point, to: Point) -> (i64, u32) {
    let (x, y) = (to.x - from.x, to.y - from.y);
    let length = match x == 0 || y == 0 {
        true => x.abs() + y.abs(),
        false => ((x as f64).hypot(y as f64) / STEP as f64).round() as i64 * STEP,
    };
    let turn = (-y as f64).atan2(x as f64).to_degrees() * 1_000.0;
    (length, turn.round().rem_euclid(360_000.0) as u32)
}

fn between(a: Point, b: Point) -> Point {
    Point {
        x: a.x + (b.x - a.x) / 2,
        y: a.y + (b.y - a.y) / 2,
    }
}

/// Whether four corners, which can be rounded, are those of a rectangle.
fn is_rectangle([a, b, c, d]: [Point; 4]) -> bool {
    let is_even = (a.x + c.x - b.x - d.x).abs() <= 2 && (a.y + c.y - b.y - d.y).abs() <= 2;
    let (across, down) = ((b.x - a.x, b.y - a.y), (c.x - b.x, c.y - b.y));
    let product = across.0 as f64 * down.0 as f64 + across.1 as f64 * down.1 as f64;
    let around = [across.0, across.1, down.0, down.1].map(|part| part.abs() as f64);
    is_even && product.abs() <= 2.0 * around.iter().sum::<f64>()
}

#[cfg(test)]
mod tests {
    use nova_core::Side;

    use super::*;

    fn at(x: i64, y: i64) -> Point {
        Point { x, y }
    }

    #[test]
    fn turned_forms_are_known_again() {
        for turn in [0, 30_000, 90_000, 123_456, 200_001, 359_999] {
            let place = crate::Place {
                at: at(1_000, -2_000),
                turn,
                side: Side::Top,
            };
            let turned = |core: &[Point], radius| {
                Stamp::new(&Blob {
                    core: core.iter().map(|corner| place.point(*corner)).collect(),
                    radius,
                })
            };
            let (x, y) = (1_500_000, 400_000);
            let stamp = turned(&[at(-x, -y), at(x, -y), at(x, y), at(-x, y)], 50_000);
            let is_across = turn % HALF >= QUARTER;
            let (width, height) = match is_across {
                true => (900_000, 3_100_000),
                false => (3_100_000, 900_000),
            };
            let corner = 50_000;
            let shape = Shape::Rect {
                width,
                height,
                corner,
            };
            assert_eq!((stamp.shape, stamp.turn), (shape, turn % QUARTER), "{turn}");
            assert!((stamp.at.x - 1_000).abs() <= 1 && (stamp.at.y + 2_000).abs() <= 1);

            let stamp = turned(&[at(-x, 0), at(x, 0)], 100_000);
            let (width, height) = (3_200_000, 200_000);
            let shape = Shape::Long { width, height };
            assert_eq!((stamp.shape, stamp.turn), (shape, turn % HALF), "{turn}");
        }
    }

    #[test]
    fn a_rectangle_without_a_height_is_a_line() {
        let corners = [at(0, -5), at(0, -5), at(0, 5), at(0, 5)];
        let stamp = Stamp::new(&Blob {
            core: corners.to_vec(),
            radius: 20,
        });
        let (width, height) = (50, 40);
        assert_eq!(stamp.shape, Shape::Long { width, height });
        assert_eq!((stamp.at, stamp.turn), (at(0, 0), 90_000));
    }

    #[test]
    fn what_has_no_name_is_drawn_around() {
        // A square with a corner cut off, and what is around it.
        let core = vec![
            at(0, 0),
            at(90_000, 0),
            at(90_000, 50_000),
            at(50_000, 90_000),
            at(0, 90_000),
        ];
        let stamp = Stamp::new(&Blob {
            core: core.clone(),
            radius: 0,
        });
        assert_eq!(stamp.at, at(45_000, 45_000));
        let Shape::Odd(islands) = stamp.shape else {
            panic!("{stamp:?}");
        };
        assert_eq!((islands.len(), islands[0].outline.len()), (1, 5));
        // Slightly askew it is no rectangle.
        let askew = [at(0, 0), at(90_000, 0), at(90_100, 90_000), at(100, 90_000)];
        let stamp = Stamp::new(&Blob::polygon(askew.to_vec()));
        assert!(matches!(stamp.shape, Shape::Odd(_)));
    }
}
