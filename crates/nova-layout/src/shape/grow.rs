//! Moving the edge of an area to its outside or its inside.

use std::f64::consts::PI;

use nova_core::Point;

/// The closed lines `by` further out than those of an area, or further in if
/// it is negative. An area is around places that the lines count up for, as
/// [`Clip`](super::Clip) does.
///
/// The lines go over themselves where the edge does not have room. What they
/// count up for, once they are joined, is the area with its edge moved.
/// Curves are straight pieces no further than `error` from them, and never
/// outside of what they stand for.
pub(crate) fn grow<'l>(
    lines: impl IntoIterator<Item = &'l Vec<Point>>,
    by: f64,
    error: f64,
) -> Vec<Vec<Point>> {
    let step = 2.0 * (1.0 - error / by.abs().max(2.0 * error)).acos();
    let moved = lines.into_iter().map(|line| moved(line, by, step));
    moved.filter(|line| line.len() > 2).collect()
}

fn moved(line: &[Point], by: f64, step: f64) -> Vec<Point> {
    let mut points: Vec<Point> = line.to_vec();
    points.dedup();
    while points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    let count = points.len();
    if count < 3 {
        return Vec::new();
    }
    let spots: Vec<(f64, f64)> = (points.iter())
        .map(|point| (point.x as f64, point.y as f64))
        .collect();
    // The way along each side, and how long it is.
    let ways: Vec<(f64, f64, f64)> = (0..count)
        .map(|at| {
            let (a, b) = (spots[at], spots[(at + 1) % count]);
            let length = (b.0 - a.0).hypot(b.1 - a.1);
            ((b.0 - a.0) / length, (b.1 - a.1) / length, length)
        })
        .collect();
    let mut found = Vec::with_capacity(2 * count);
    for (at, &(x, y)) in spots.iter().enumerate() {
        let (before, after) = (ways[(at + count - 1) % count], ways[at]);
        // Outside is left of the way.
        let mut push = |away: (f64, f64)| {
            found.push(Point {
                x: (x + away.0).round() as i64,
                y: (y + away.1).round() as i64,
            });
        };
        let start = (before.1 * by, -before.0 * by);
        let end = (after.1 * by, -after.0 * by);
        let cross = before.0 * after.1 - before.1 * after.0;
        let dot = before.0 * after.0 + before.1 * after.1;
        let turn = cross.atan2(dot);
        if turn * by > 0.0 || turn.abs() > PI - 1e-9 {
            let turn = if by < 0.0 { -turn.abs() } else { turn.abs() };
            let pieces = (turn.abs() / step).ceil().max(1.0);
            // Further in, the pieces have to stay outside of the curve.
            let reach = match by < 0.0 {
                true => 1.0 / (turn / pieces / 2.0).cos(),
                false => 1.0,
            };
            push(start);
            for piece in 1..pieces as usize {
                let (sin, cos) = (turn * piece as f64 / pieces).sin_cos();
                let (x, y) = (start.0 * reach, start.1 * reach);
                push((x * cos - y * sin, x * sin + y * cos));
            }
            push(end);
            continue;
        }
        // Where the moved sides meet, if that is on both of them.
        let short = (by * (turn / 2.0).tan()).abs();
        if short <= before.2.min(after.2) / 2.0 {
            push((start.0 - before.0 * short, start.1 - before.1 * short));
        } else {
            push(start);
            push((0.0, 0.0));
            push(end);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Blob;
    use crate::shape::clip::tests::{Dice, at, is_on};
    use crate::shape::{Clip, Island};

    fn joined(lines: &[Vec<Point>]) -> Vec<Island> {
        let mut clip = Clip::default();
        lines.iter().for_each(|line| clip.add(0, line));
        clip.islands(|counts| counts[0] > 0)
    }

    /// Islands with their edge moved.
    fn grown(islands: &[Island], by: f64) -> Vec<Island> {
        joined(&grow(islands.iter().flat_map(Island::lines), by, 50.0))
    }

    /// How far a point is from the edge of islands, less than nothing for one
    /// inside.
    fn beyond(islands: &[Island], point: Point) -> f64 {
        let lines = islands.iter().flat_map(Island::lines);
        let sides = lines.flat_map(|line| line.iter().zip(line.iter().cycle().skip(1)));
        let nearest = sides
            .map(|(a, b)| nova_core::distance_to_line(point, *a, *b))
            .fold(f64::INFINITY, f64::min);
        if is_on(islands, point) {
            -nearest
        } else {
            nearest
        }
    }

    #[test]
    fn a_corner_becomes_round_outside_and_stays_sharp_inside() {
        let square = vec![at(0, 0), at(9000, 0), at(9000, 9000), at(0, 9000)];
        let square = joined(&[square]);
        let out = grown(&square, 1000.0);
        let size = 9000.0f64.powi(2) + 4.0 * 9000.0 * 1000.0 + PI * 1000.0f64.powi(2);
        assert!((out[0].size() - size).abs() < 2e5, "{}", out[0].size());
        let inside = grown(&square, -1000.0);
        assert_eq!((inside[0].outline.len(), inside[0].size()), (4, 49e6));
        assert!(grown(&square, -4600.0).is_empty());
    }

    #[test]
    fn a_narrow_place_goes_apart_and_a_narrow_gap_closes() {
        let bell = [(0, 0), (9, 0), (9, 4), (20, 4), (20, 0), (29, 0)];
        let below = [(29, 9), (20, 9), (20, 5), (9, 5), (9, 9), (0, 9)];
        let points = bell
            .iter()
            .chain(&below)
            .map(|(x, y)| at(x * 1000, y * 1000));
        let bell = joined(&[points.collect()]);
        assert_eq!(grown(&bell, -400.0).len(), 1);
        let apart = grown(&bell, -600.0);
        assert_eq!(apart.len(), 2);
        // Grown again, the narrow place is gone and the rest is there.
        assert_eq!(grown(&apart, 600.0).len(), 2);
        // The notches above and below the narrow place close, and what is left
        // of them are holes or nothing.
        let shut = grown(&bell, 5600.0);
        assert_eq!((shut.len(), shut[0].holes.len()), (1, 0));
    }

    #[test]
    fn edges_are_moved_by_as_much_as_they_should() {
        let mut dice = Dice(5);
        for round in 0..60 {
            let mut lines = Vec::new();
            for _ in 0..5 {
                let (x, y) = (dice.roll(40_000), dice.roll(40_000));
                let ends = at(x + dice.roll(30_000), y + dice.roll(30_000));
                let line = Blob::line(at(x, y), ends, 2000 + dice.roll(6000));
                lines.extend(line.outlines(300.0, false));
            }
            let mut clip = Clip::default();
            lines.iter().for_each(|line| clip.add_around(0, line));
            let islands = clip.islands(|counts| counts[0] > 0);
            for by in [-3000.0, -900.0, 900.0, 3000.0] {
                let moved = grown(&islands, by);
                for _ in 0..60 {
                    let point = at(dice.roll(80_000) - 5000, dice.roll(80_000) - 5000);
                    let away = beyond(&islands, point);
                    if (away - by).abs() > 60.0 {
                        let is_in = is_on(&moved, point);
                        assert_eq!(is_in, away < by, "{round}: {by} {point:?} {away}");
                    }
                }
            }
        }
    }
}
