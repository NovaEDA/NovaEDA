//! Curves in space, and finding places on them.

use std::f64::consts::PI;

use super::space::{Place, arc_step, even, length, refine};
use super::spline::{Knots, place_of};
use crate::vector::{dot, minus, plus, times};

/// How often a curve may be cut in two.
const DEPTH: usize = 8;

/// Which curve is made of two directions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Conic {
    /// A circle too.
    Ellipse,
    Hyperbola,
    Parabola,
}

/// A curve, on which each place has a number.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Curve {
    Line {
        at: Place,
        along: Place,
    },
    Conic {
        kind: Conic,
        at: Place,
        a: Place,
        b: Place,
    },
    Spline(Spline),
}

/// A curve that is pulled by points, each with a weight as its last number.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Spline {
    knots: Knots,
    points: Vec<[f64; 4]>,
    /// Some places on it, to begin with when one is looked for.
    samples: Vec<(f64, Place)>,
    is_closed: bool,
}

impl Spline {
    /// There have to be as many points as the knots are for.
    pub(super) fn new(knots: Knots, points: Vec<[f64; 4]>) -> Self {
        let mut spline = Spline {
            knots,
            points,
            samples: Vec::new(),
            is_closed: false,
        };
        let samples = spline.knots.samples(4).into_iter();
        spline.samples = samples.map(|t| (t, spline.at(t).0)).collect();
        let size = (spline.samples.iter())
            .map(|(_, place)| length(minus(*place, spline.samples[0].1)))
            .fold(0.0, f64::max);
        let ends = spline.samples.first().zip(spline.samples.last());
        spline.is_closed = ends.is_some_and(|((_, a), (_, b))| length(minus(*a, *b)) < 1e-6 * size);
        spline
    }

    /// The place with a number, and where the curve goes from there.
    fn at(&self, t: f64) -> (Place, Place) {
        let basis = self.knots.basis(t);
        let mut sums = [[0.0; 4]; 2];
        for (point, part) in self.points[basis.first..].iter().zip(basis.parts()) {
            for (sum, part) in sums.iter_mut().zip(part) {
                (sum.iter_mut().zip(point)).for_each(|(sum, value)| *sum += value * part);
            }
        }
        let (place, [along]) = place_of(sums[0], [sums[1]]);
        (place, along)
    }

    fn find(&self, place: Place) -> f64 {
        let far = |(_, at): &&(f64, Place)| length(minus(*at, place));
        let nearest = (self.samples.iter()).min_by(|a, b| far(a).total_cmp(&far(b)));
        let [low, high] = self.knots.range();
        let Some((mut t, _)) = nearest.copied() else {
            return low;
        };
        let mut best = (f64::MAX, t);
        for _ in 0..12 {
            let (at, along) = self.at(t);
            let to = minus(place, at);
            if length(to) < best.0 {
                best = (length(to), t);
            }
            let much = dot(along, along);
            let step = if much > 0.0 {
                dot(to, along) / much
            } else {
                0.0
            };
            let next = (t + step).clamp(low, high);
            if (next - t).abs() < 1e-12 * (high - low) {
                break;
            }
            t = next;
        }
        best.1
    }
}

impl Curve {
    /// How far its numbers go until it is where it began, if it comes back.
    pub(super) fn period(&self) -> Option<f64> {
        match self {
            Curve::Conic {
                kind: Conic::Ellipse,
                ..
            } => Some(2.0 * PI),
            Curve::Spline(spline) if spline.is_closed => {
                let [low, high] = spline.knots.range();
                Some(high - low)
            }
            _ => None,
        }
    }

    /// Where it begins and ends, if it does.
    pub(super) fn range(&self) -> Option<[f64; 2]> {
        match self {
            Curve::Spline(spline) => Some(spline.knots.range()),
            _ => None,
        }
    }

    /// The place with a number, and where the curve goes from there.
    pub(super) fn at(&self, t: f64) -> (Place, Place) {
        match self {
            Curve::Line { at, along } => (plus(*at, times(*along, t)), *along),
            Curve::Conic { kind, at, a, b } => {
                let (sin, cos) = t.sin_cos();
                let ([x, y], [dx, dy]) = match kind {
                    Conic::Ellipse => ([cos, sin], [-sin, cos]),
                    Conic::Hyperbola => ([t.cosh(), t.sinh()], [t.sinh(), t.cosh()]),
                    Conic::Parabola => ([t * t, 2.0 * t], [2.0 * t, 2.0]),
                };
                let sum = |x, y| plus(times(*a, x), times(*b, y));
                (plus(*at, sum(x, y)), sum(dx, dy))
            }
            Curve::Spline(spline) => {
                let [low, high] = spline.knots.range();
                let is_inside = !spline.is_closed || (low..=high).contains(&t);
                let t = match is_inside {
                    true => t.clamp(low, high),
                    false => low + (t - low).rem_euclid(high - low),
                };
                spline.at(t)
            }
        }
    }

    /// The number of the place on it that is nearest, or at least near.
    pub(super) fn find(&self, place: Place) -> f64 {
        match self {
            Curve::Line { at, along } => {
                dot(minus(place, *at), *along) / dot(*along, *along).max(f64::MIN_POSITIVE)
            }
            Curve::Conic { kind, at, a, b } => {
                // The two directions are not at a right angle for one that is
                // seen from aside.
                let to = minus(place, *at);
                let (aa, ab, bb) = (dot(*a, *a), dot(*a, *b), dot(*b, *b));
                let (ta, tb) = (dot(to, *a), dot(to, *b));
                let much = (aa * bb - ab * ab).max(f64::MIN_POSITIVE);
                let (x, y) = ((ta * bb - tb * ab) / much, (tb * aa - ta * ab) / much);
                match kind {
                    Conic::Ellipse => y.atan2(x),
                    Conic::Hyperbola => y.asinh(),
                    Conic::Parabola => y / 2.0,
                }
            }
            Curve::Spline(spline) => spline.find(place),
        }
    }

    /// How much there is to do to find a place on it.
    pub(super) fn work(&self) -> usize {
        match self {
            Curve::Spline(spline) => spline.samples.len() + 5 * spline.knots.weight(),
            _ => 1,
        }
    }

    /// How much there is to do to know where a place on it is.
    pub(super) fn place_work(&self) -> usize {
        match self {
            Curve::Spline(spline) => 5 + spline.knots.weight().pow(2),
            _ => 5,
        }
    }

    /// How much there is to do to find out where to cut it.
    pub(super) fn cut_work(&self) -> usize {
        match self {
            Curve::Spline(spline) => spline.samples.len() * spline.knots.weight() * 10,
            _ => 1,
        }
    }

    /// As it is seen along a direction.
    pub(super) fn flat(&self, along: Place) -> Self {
        let much = dot(along, along).max(f64::MIN_POSITIVE);
        let flat = |a: Place| minus(a, times(along, dot(a, along) / much));
        match self {
            Curve::Line { at, along } => Curve::Line {
                at: flat(*at),
                along: flat(*along),
            },
            Curve::Conic { kind, at, a, b } => Curve::Conic {
                kind: *kind,
                at: flat(*at),
                a: flat(*a),
                b: flat(*b),
            },
            Curve::Spline(spline) => {
                let points = spline.points.iter().map(|[x, y, z, weight]| {
                    let [x, y, z] = flat([*x, *y, *z]);
                    [x, y, z, *weight]
                });
                Curve::Spline(Spline::new(spline.knots.clone(), points.collect()))
            }
        }
    }

    /// Where to cut it between two numbers for straight lines to be as good.
    /// The first one can be the greater one.
    pub(super) fn cuts(&self, from: f64, to: f64, fine: f64) -> Vec<f64> {
        let place = |t: f64| self.at(t).0;
        let cut = |pair, cuts: &mut Vec<f64>| refine(&[&place], pair, fine, DEPTH, cuts);
        match self {
            Curve::Line { .. } => Vec::new(),
            Curve::Conic {
                kind: Conic::Ellipse,
                a,
                b,
                ..
            } => {
                let step = arc_step(length(*a).max(length(*b)), fine);
                even(from, to, step).collect()
            }
            Curve::Conic { .. } => {
                let mut cuts = Vec::new();
                cut([from, to], &mut cuts);
                cuts
            }
            Curve::Spline(spline) => spline.knots.cuts([from, to], spline.is_closed, cut),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn knots(degree: usize, points: usize) -> Knots {
        Knots::even(degree, points, true).unwrap()
    }

    #[test]
    fn places_are_found_on_every_kind_of_curve() {
        let (a, b) = ([3.0, 0.0, 1.0], [0.0, 2.0, 0.5]);
        let conic = |kind| Curve::Conic {
            kind,
            at: [1.0, 1.0, 1.0],
            a,
            b,
        };
        let pulls = [[0.0, 0.0], [1.0, 3.0], [4.0, 2.0], [5.0, -1.0], [7.0, 0.0]];
        let points = pulls.map(|[x, y]| [x, y, x * y, 1.0]).to_vec();
        for curve in [
            Curve::Line { at: a, along: b },
            conic(Conic::Ellipse),
            conic(Conic::Hyperbola),
            conic(Conic::Parabola),
            Curve::Spline(Spline::new(knots(3, 5), points)),
        ] {
            for t in [0.0, 0.1, 0.45, 0.9, 1.0] {
                let (place, along) = curve.at(t);
                assert!((curve.find(place) - t).abs() < 1e-6, "{curve:?} at {t}");
                // Where it goes is where it is a little later.
                let next = curve.at((t + 1e-6).min(1.0)).0;
                let before = curve.at((t + 1e-6).min(1.0) - 1e-6).0;
                let moved = times(minus(next, before), 1e6);
                assert!(length(minus(moved, along)) < 1e-3, "{curve:?} at {t}");
            }
        }
    }

    #[test]
    fn a_circle_of_weighted_points_is_round() {
        let half = 0.5f64.sqrt();
        let corner = |x: f64, y: f64| [x * half, y * half, 0.0, half];
        let points = vec![
            [1.0, 0.0, 0.0, 1.0],
            corner(1.0, 1.0),
            [0.0, 1.0, 0.0, 1.0],
            corner(-1.0, 1.0),
            [-1.0, 0.0, 0.0, 1.0],
            corner(-1.0, -1.0),
            [0.0, -1.0, 0.0, 1.0],
            corner(1.0, -1.0),
            [1.0, 0.0, 0.0, 1.0],
        ];
        let knots = Knots::new(2, &[0.0, 1.0, 2.0, 3.0, 4.0], &[3, 2, 2, 2, 3], 9).unwrap();
        let curve = Curve::Spline(Spline::new(knots, points));
        assert_eq!(curve.period(), Some(4.0));
        let cuts = curve.cuts(3.5, 5.5, 0.01);
        assert!(cuts.is_sorted() && cuts.len() > 5);
        for t in cuts {
            assert!((length(curve.at(t).0) - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn what_is_seen_along_a_direction_has_the_same_numbers() {
        let circle = Curve::Conic {
            kind: Conic::Ellipse,
            at: [0.0; 3],
            a: [1.0, 0.0, 0.0],
            b: [0.0, 1.0, 0.0],
        };
        let along = [0.3, 0.2, 1.0];
        let flat = circle.flat(along);
        let place = plus(circle.at(0.7).0, times(along, 5.0));
        let seen = minus(place, times(along, dot(place, along) / dot(along, along)));
        assert!((flat.find(seen) - 0.7).abs() < 1e-9);
    }
}
