//! What the curves and surfaces have in common that are pulled by points.

use super::space::Place;
use crate::model::{ModelError, broken};
use crate::vector::{minus, times};

/// The highest degree. Files have no higher ones than this.
const HIGHEST: usize = 25;

/// Between which numbers how many of the points pull.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Knots {
    degree: usize,
    /// Each as often as it counts.
    all: Vec<f64>,
}

/// How much each of some points pulls.
pub(super) struct Basis {
    /// The first of them.
    pub first: usize,
    /// How many there are.
    count: usize,
    /// How much, and how that changes.
    all: [[f64; 2]; HIGHEST + 1],
}

impl Basis {
    pub(super) fn parts(&self) -> &[[f64; 2]] {
        &self.all[..self.count]
    }
}

impl Knots {
    /// From different numbers, and how often each of them counts, for this
    /// many points.
    pub(super) fn new(
        degree: usize,
        values: &[f64],
        counts: &[usize],
        points: usize,
    ) -> Result<Self, ModelError> {
        Knots::check_size(degree, points)?;
        let sum = (counts.iter()).try_fold(0usize, |sum, count| sum.checked_add(*count));
        if values.len() != counts.len() || sum != Some(points + degree + 1) {
            return Err(broken("a spline has not as many points as it needs"));
        }
        let all = values.iter().zip(counts);
        let all = all.flat_map(|(value, count)| std::iter::repeat_n(*value, *count));
        Knots::check(degree, all.collect(), points)
    }

    /// With the same distance everywhere. If the curve is held at its ends, it
    /// begins and ends at a point.
    pub(super) fn even(degree: usize, points: usize, is_held: bool) -> Result<Self, ModelError> {
        Knots::check_size(degree, points)?;
        let last = (points - degree) as f64;
        let all = (0..=points + degree).map(|number| {
            let at = number as f64 - degree as f64;
            let at = if is_held { at.clamp(0.0, last) } else { at };
            at / last
        });
        Knots::check(degree, all.collect(), points)
    }

    /// With pieces that each have their own points.
    pub(super) fn pieces(degree: usize, points: usize) -> Result<Self, ModelError> {
        Knots::check_size(degree, points)?;
        let last = (points - 1) / degree;
        let all = (0..=points + degree)
            .map(|number| (number.saturating_sub(1) / degree).min(last) as f64);
        Knots::check(degree, all.collect(), points)
    }

    /// Checks the degree, which a file can say to be any number, before there
    /// is something made that is as large.
    fn check_size(degree: usize, points: usize) -> Result<(), ModelError> {
        match (1..=HIGHEST).contains(&degree) && points > degree {
            true => Ok(()),
            false => Err(broken("a spline that cannot be drawn")),
        }
    }

    fn check(degree: usize, all: Vec<f64>, points: usize) -> Result<Self, ModelError> {
        match all.is_sorted() && all[degree] < all[points] {
            true => Ok(Knots { degree, all }),
            false => Err(broken("a spline that cannot be drawn")),
        }
    }

    /// How many points pull at each place.
    pub(super) fn weight(&self) -> usize {
        self.degree + 1
    }

    pub(super) fn range(&self) -> [f64; 2] {
        let points = self.all.len() - self.degree - 1;
        [self.all[self.degree], self.all[points]]
    }

    /// The different ones between the first and the last.
    pub(super) fn inner(&self) -> Vec<f64> {
        let [low, high] = self.range();
        let inner = self.all.iter().copied();
        let mut inner: Vec<f64> = inner.filter(|t| low < *t && *t < high).collect();
        inner.dedup();
        inner
    }

    /// Where a curve has to be cut between two numbers, of which the first can
    /// be the greater one: at the inner ones, and where `refine` says between
    /// them. One that is closed goes on after its end.
    pub(super) fn cuts(
        &self,
        [from, to]: [f64; 2],
        is_closed: bool,
        refine: impl Fn([f64; 2], &mut Vec<f64>),
    ) -> Vec<f64> {
        let [low, high] = self.range();
        let all = high - low;
        let turns: &[f64] = if is_closed { &[-1.0, 0.0, 1.0] } else { &[0.0] };
        let ends: Vec<f64> = match is_closed {
            true => vec![low],
            false => Vec::new(),
        };
        let inner: Vec<f64> = self.inner().into_iter().chain(ends).collect();
        let starts = turns
            .iter()
            .flat_map(|turn| inner.iter().map(move |t| t + turn * all));
        let (first, last) = (from.min(to), from.max(to));
        let mut starts: Vec<f64> = starts.filter(|t| first < *t && *t < last).collect();
        starts.extend([from, to]);
        starts.sort_by(f64::total_cmp);
        if from > to {
            starts.reverse();
        }
        let mut cuts = Vec::new();
        for (number, pair) in starts.windows(2).enumerate() {
            if number > 0 {
                cuts.push(pair[0]);
            }
            refine([pair[0], pair[1]], &mut cuts);
        }
        cuts
    }

    /// Some numbers, with at least this many in each piece.
    pub(super) fn samples(&self, each: usize) -> Vec<f64> {
        let [low, high] = self.range();
        let mut ends = vec![low];
        ends.extend(self.inner());
        ends.push(high);
        let mut samples: Vec<f64> = (ends.windows(2))
            .flat_map(|pair| {
                let step = (pair[1] - pair[0]) / each as f64;
                (0..each).map(move |number| pair[0] + step * number as f64)
            })
            .collect();
        samples.push(high);
        samples
    }

    /// How much the points pull at a number in the range.
    pub(super) fn basis(&self, t: f64) -> Basis {
        let (degree, knots) = (self.degree, &self.all);
        let points = knots.len() - degree - 1;
        // The last piece that begins before it and has a length.
        let [_, high] = self.range();
        let span = match t < high {
            true => knots.partition_point(|knot| *knot <= t),
            false => knots.partition_point(|knot| *knot < high),
        };
        let span = span.clamp(degree + 1, points) - 1;

        let mut row = [0.0; HIGHEST + 1];
        let mut lower = row;
        row[0] = 1.0;
        for degree in 1..=degree {
            lower = row;
            let mut saved = 0.0;
            for at in 0..degree {
                let (left, right) = (knots[span + 1 + at - degree], knots[span + 1 + at]);
                let part = lower[at] / (right - left);
                row[at] = saved + (right - t) * part;
                saved = (t - left) * part;
            }
            row[degree] = saved;
        }
        let first = span - degree;
        let mut all = [[0.0; 2]; HIGHEST + 1];
        for (at, all) in all.iter_mut().enumerate().take(degree + 1) {
            let part = |lower: f64, from: usize| lower / (knots[from + degree] - knots[from]);
            let before = if at > 0 {
                part(lower[at - 1], first + at)
            } else {
                0.0
            };
            let after = if at < degree {
                part(lower[at], first + at + 1)
            } else {
                0.0
            };
            *all = [row[at], degree as f64 * (before - after)];
        }
        Basis {
            first,
            count: degree + 1,
            all,
        }
    }
}

/// The place of a point with a weight, and how it moves if the point changes
/// so much.
pub(super) fn place_of<const N: usize>(
    [x, y, z, weight]: [f64; 4],
    changes: [[f64; 4]; N],
) -> (Place, [Place; N]) {
    let place = times([x, y, z], 1.0 / weight);
    let changes = changes
        .map(|[x, y, z, change]| times(minus([x, y, z], times(place, change)), 1.0 / weight));
    (place, changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_points_pull_with_one_together() {
        let some = [
            Knots::new(3, &[0.0, 0.5, 2.0], &[4, 2, 4], 6).unwrap(),
            Knots::even(2, 7, true).unwrap(),
            Knots::even(2, 7, false).unwrap(),
            Knots::pieces(3, 7).unwrap(),
        ];
        for knots in some {
            for t in knots.samples(5) {
                let basis = knots.basis(t);
                let sum = |at: usize| basis.parts().iter().map(|part| part[at]).sum::<f64>();
                assert!((sum(0) - 1.0).abs() < 1e-12, "{knots:?} at {t}");
                assert!(sum(1).abs() < 1e-9, "{knots:?} at {t}");
                assert!(basis.parts().iter().all(|part| part[0] >= -1e-12));
            }
        }
    }

    #[test]
    fn wrong_ones_are_refused() {
        assert!(Knots::new(3, &[0.0, 1.0], &[4, 4], 5).is_err());
        assert!(Knots::new(1, &[0.0, 0.0], &[2, 2], 2).is_err());
        assert!(Knots::new(1, &[1.0, 0.0], &[2, 2], 2).is_err());
        assert!(Knots::new(1, &[0.0, 1.0], &[usize::MAX, 2], 2).is_err());
        assert!(Knots::even(0, 3, true).is_err());
        assert!(Knots::even(40, 60, true).is_err());
        assert!(Knots::even(usize::MAX, 3, true).is_err());
        assert!(Knots::pieces(usize::MAX, 3).is_err());
        assert!(Knots::new(usize::MAX, &[0.0, 1.0], &[2, 2], 2).is_err());
        assert!(Knots::pieces(2, 0).is_err());
    }
}
