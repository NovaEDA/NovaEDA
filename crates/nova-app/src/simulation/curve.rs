//! A curve with any number of points, and the line that shows a part of it.

use nova_sim::Unit;

use super::axis::Range;

/// Of how many values the lowest and the highest are known beforehand.
const CHUNK: usize = 256;

/// The values of something along an axis.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Curve {
    /// Which of the things that were looked at this is of.
    pub trace: usize,
    pub unit: Unit,
    values: Vec<f64>,
    /// The lowest and the highest of each [`CHUNK`] values, so that not all
    /// have to be looked at to draw them.
    chunks: Vec<Option<Range>>,
    /// The lowest and the highest of all.
    pub range: Option<Range>,
}

impl Curve {
    pub(super) fn new(trace: usize, unit: Unit, values: Vec<f64>) -> Self {
        let chunks = values.chunks(CHUNK);
        let chunks: Vec<_> = chunks.map(|part| Range::of(part.iter().copied())).collect();
        let range = chunks.iter().flatten().copied().reduce(Range::with);
        Curve {
            trace,
            unit,
            values,
            chunks,
            range,
        }
    }

    /// The value at a place of the axis, whose values are `along`.
    pub(super) fn at(&self, along: &[f64], place: f64) -> Option<f64> {
        let after = along.partition_point(|known| *known < place);
        let value = |at: usize| self.values.get(at).copied();
        if along.get(after) == Some(&place) {
            return value(after);
        }
        let before = after.checked_sub(1)?;
        let (from, to) = (along[before], *along.get(after)?);
        let part = (place - from) / (to - from);
        let (from, to) = (value(before)?, value(after)?);
        Some(from + part * (to - from))
    }

    /// The lowest and the highest of the values from one up to another.
    fn extremes(&self, from: usize, to: usize) -> Option<Range> {
        let (first, last) = (from.div_ceil(CHUNK), to / CHUNK);
        if first >= last {
            return Range::of(self.values[from..to].iter().copied());
        }
        let edges = [from..first * CHUNK, last * CHUNK..to];
        let edges = edges.map(|part| Range::of(self.values[part].iter().copied()));
        let parts = edges.iter().chain(&self.chunks[first..last]);
        parts.flatten().copied().reduce(Range::with)
    }

    /// The points of a line that looks like the curve in a range of the axis
    /// if that is so many dots wide. Where many values are on one dot it only
    /// goes to the first, the lowest, the highest and the last of them. Where
    /// a value is no number, the line is broken.
    pub(super) fn outline(&self, along: &[f64], range: Range, dots: usize) -> Vec<[f64; 2]> {
        let count = along.len().min(self.values.len());
        let along = &along[..count];
        // With the points beside it, to which the line goes on.
        let first = along.partition_point(|at| *at < range.from);
        let first = first.saturating_sub(1);
        let last = along.partition_point(|at| *at <= range.to);
        let last = (last + 1).min(count);
        let point = |at: usize| [along[at], self.values[at]];
        if last.saturating_sub(first) <= 4 * dots {
            return (first..last).map(point).collect();
        }
        let mut points = Vec::with_capacity(4 * dots);
        let mut from = first;
        for dot in 1..=dots + 1 {
            let end = range.at(dot as f64 / dots as f64);
            let to = match dot > dots {
                true => last,
                false => from + along[from..last].partition_point(|at| *at < end),
            };
            if to - from <= 4 {
                points.extend((from..to).map(point));
            } else {
                let at = along[from + (to - from) / 2];
                points.push(point(from));
                if let Some(Range {
                    from: low,
                    to: high,
                }) = self.extremes(from, to)
                {
                    points.extend([[at, low], [at, high]]);
                }
                points.push(point(to - 1));
            }
            from = to;
        }
        points
    }
}

/// The parts of a line that are inside a box, which goes from one corner to
/// another. The line is broken where a point is no number.
pub(super) fn clipped(points: &[[f64; 2]], low: [f64; 2], high: [f64; 2]) -> Vec<Vec<[f64; 2]>> {
    let mut lines: Vec<Vec<[f64; 2]>> = Vec::new();
    // Whether the last line can go on.
    let mut goes_on = false;
    for pair in points.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let is_there = from.iter().chain(&to).all(|part| part.is_finite());
        let Some((start, end)) = is_there.then(|| clip(from, to, low, high)).flatten() else {
            goes_on = false;
            continue;
        };
        match lines.last_mut().filter(|_| goes_on && start == from) {
            Some(line) => line.push(end),
            None => lines.push(vec![start, end]),
        }
        goes_on = end == to;
    }
    lines
}

/// The part of a straight line that is inside a box.
fn clip(
    from: [f64; 2],
    to: [f64; 2],
    low: [f64; 2],
    high: [f64; 2],
) -> Option<([f64; 2], [f64; 2])> {
    let (mut start, mut end) = (0.0_f64, 1.0_f64);
    for side in 0..2 {
        let way = to[side] - from[side];
        if way == 0.0 {
            if from[side] < low[side] || from[side] > high[side] {
                return None;
            }
            continue;
        }
        let one = (low[side] - from[side]) / way;
        let other = (high[side] - from[side]) / way;
        start = start.max(one.min(other));
        end = end.min(one.max(other));
    }
    if start > end {
        return None;
    }
    let at = |part: f64| match part {
        0.0 => from,
        1.0 => to,
        _ => [0, 1].map(|side| from[side] + part * (to[side] - from[side])),
    };
    Some((at(start), at(end)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(values: Vec<f64>) -> Curve {
        Curve::new(0, Unit::Volt, values)
    }

    #[test]
    fn a_curve_is_read_between_its_points() {
        let along = [0.0, 1.0, 3.0];
        let curve = curve(vec![0.0, 10.0, 20.0]);
        assert_eq!(curve.at(&along, 1.0), Some(10.0));
        assert_eq!(curve.at(&along, 2.0), Some(15.0));
        assert_eq!(curve.at(&along, 0.0), Some(0.0));
        assert_eq!(curve.at(&along, 3.0), Some(20.0));
        assert_eq!(curve.at(&along, -0.1), None);
        assert_eq!(curve.at(&along, 3.1), None);
    }

    #[test]
    fn a_long_curve_is_drawn_with_few_points_that_miss_nothing() {
        let count = 100_000;
        let along: Vec<f64> = (0..count).map(f64::from).collect();
        let mut values: Vec<f64> = along.iter().map(|at| (at / 50.0).sin()).collect();
        // A single value that is far off.
        values[77_777] = 9.0;
        values[300] = -7.0;
        let curve = curve(values.clone());
        assert_eq!(
            curve.range,
            Some(Range {
                from: -7.0,
                to: 9.0
            })
        );
        let whole = Range {
            from: 0.0,
            to: f64::from(count - 1),
        };
        let points = curve.outline(&along, whole, 500);
        assert!(points.len() <= 4 * 501, "{}", points.len());
        assert_eq!(Range::of(points.iter().map(|[_, y]| *y)), curve.range);
        assert_eq!(points.first(), Some(&[0.0, values[0]]));
        assert_eq!(points.last(), Some(&[whole.to, values[99_999]]));
        assert!(points.is_sorted_by(|[a, _], [b, _]| a <= b));
        // Close up every value is drawn, and the next one on each side.
        let part = Range {
            from: 10.5,
            to: 20.5,
        };
        let points = curve.outline(&along, part, 500);
        assert_eq!(
            (points[0][0], points[11][0], points.len()),
            (10.0, 21.0, 12)
        );
        for (from, to) in [(0, 5), (3, 256), (100, 1000), (256, 512), (0, 100_000)] {
            let expected = Range::of(values[from..to].iter().copied());
            assert_eq!(curve.extremes(from, to), expected, "{from} {to}");
        }
    }

    #[test]
    fn nothing_is_drawn_of_nothing() {
        let whole = Range { from: 0.0, to: 1.0 };
        assert_eq!(curve(vec![]).outline(&[], whole, 10), [[0.0; 2]; 0]);
        assert_eq!(curve(vec![f64::NAN]).range, None);
    }

    #[test]
    fn lines_end_at_the_edge_of_the_box() {
        let clipped = |points: &[[f64; 2]]| clipped(points, [0.0, 0.0], [10.0, 10.0]);
        // Out through the top, and in again.
        let peak = [[0.0, 0.0], [5.0, 20.0], [10.0, 0.0]];
        let parts = clipped(&peak);
        assert_eq!(
            parts,
            [
                vec![[0.0, 0.0], [2.5, 10.0]],
                vec![[7.5, 10.0], [10.0, 0.0]]
            ]
        );
        let inside = [[1.0, 1.0], [2.0, 3.0], [4.0, 1.0]];
        assert_eq!(clipped(&inside), [inside.to_vec()]);
        let broken = [
            [1.0, 1.0],
            [2.0, 2.0],
            [3.0, f64::NAN],
            [4.0, 1.0],
            [5.0, 1.0],
        ];
        assert_eq!(clipped(&broken).len(), 2);
        assert!(clipped(&[[0.0, 11.0], [10.0, 11.0]]).is_empty());
        assert!(clipped(&[[-1.0, 5.0], [-1.0, 6.0]]).is_empty());
    }
}
