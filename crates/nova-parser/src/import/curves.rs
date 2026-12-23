//! Curves as the straight pieces that Nova draws them with.

use std::f64::consts::PI;

/// A point in the units and directions of the file it is from.
pub(super) type Spot = (f64, f64);

/// The angle one piece of an arc spans at most.
const PIECE: f64 = PI / 8.0;

/// A closed ring of 16 pieces.
pub(super) fn circle(center: Spot, radius: f64) -> Vec<Spot> {
    around(center, radius, 0.0, 2.0 * PI, 16)
}

/// The arc from `start` over `middle` to `end`.
pub(super) fn arc(start: Spot, middle: Spot, end: Spot) -> Vec<Spot> {
    let Some((center, radius)) = circle_through(start, middle, end) else {
        return vec![start, middle, end];
    };
    let angle = |(x, y): Spot| (y - center.1).atan2(x - center.0);
    let turn = |to: Spot| (angle(to) - angle(start)).rem_euclid(2.0 * PI);
    // Toward greater angles, unless the middle is then not passed.
    let mut sweep = turn(end);
    if turn(middle) > sweep {
        sweep -= 2.0 * PI;
    }
    let pieces = ((sweep.abs() / PIECE).ceil() as usize).max(2);
    let mut spots = around(center, radius, angle(start), sweep, pieces);
    // Exactly the ends, which other things may be attached to.
    spots[0] = start;
    spots[pieces] = end;
    spots
}

/// The arc from `start` to `end` that turns by `degrees` on its way,
/// counter-clockwise where `y` grows upward.
pub(super) fn arc_by_angle(start: Spot, end: Spot, degrees: f64) -> Vec<Spot> {
    let half = (degrees / 2.0).to_radians();
    if degrees == 0.0 || half.sin().abs() < 1e-6 {
        return vec![start, end];
    }
    // The middle of the arc is this far to the right of the straight way.
    let (dx, dy) = (end.0 - start.0, end.1 - start.1);
    let bulge = (half / 2.0).tan() / 2.0;
    let middle = (
        (start.0 + end.0) / 2.0 + dy * bulge,
        (start.1 + end.1) / 2.0 - dx * bulge,
    );
    arc(start, middle, end)
}

/// A curve with two control points, in eight pieces.
pub(super) fn bezier([a, b, c, d]: [Spot; 4]) -> Vec<Spot> {
    (0..=8)
        .map(|step| {
            let t = f64::from(step) / 8.0;
            let s = 1.0 - t;
            let mix = |a: f64, b: f64, c: f64, d: f64| {
                s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d
            };
            (mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1))
        })
        .collect()
}

fn around(center: Spot, radius: f64, start: f64, sweep: f64, pieces: usize) -> Vec<Spot> {
    (0..=pieces)
        .map(|piece| {
            let angle = start + sweep * piece as f64 / pieces as f64;
            (
                center.0 + radius * angle.cos(),
                center.1 + radius * angle.sin(),
            )
        })
        .collect()
}

/// The center and radius of the circle through three points, unless they are
/// on one line.
fn circle_through(a: Spot, b: Spot, c: Spot) -> Option<(Spot, f64)> {
    let d = 2.0 * (a.0 * (b.1 - c.1) + b.0 * (c.1 - a.1) + c.0 * (a.1 - b.1));
    if d.abs() < 1e-9 {
        return None;
    }
    let square = |p: Spot| p.0 * p.0 + p.1 * p.1;
    let (a2, b2, c2) = (square(a), square(b), square(c));
    let x = (a2 * (b.1 - c.1) + b2 * (c.1 - a.1) + c2 * (a.1 - b.1)) / d;
    let y = (a2 * (c.0 - b.0) + b2 * (a.0 - c.0) + c2 * (b.0 - a.0)) / d;
    Some(((x, y), (a.0 - x).hypot(a.1 - y)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arc_passes_its_middle() {
        let slant = 0.5_f64.sqrt();
        let spots = arc((1.0, 0.0), (slant, slant), (0.0, 1.0));
        assert_eq!((spots[0], spots[spots.len() - 1]), ((1.0, 0.0), (0.0, 1.0)));
        for (x, y) in &spots {
            assert!((x.hypot(*y) - 1.0).abs() < 1e-9 && *x > -1e-9 && *y > -1e-9);
        }
        // The long way around, over the other side.
        let spots = arc((1.0, 0.0), (-slant, -slant), (0.0, 1.0));
        assert!(spots.iter().any(|(x, y)| *x < -0.5 && *y < -0.5));
        assert!(!spots.iter().any(|(x, y)| *x > 0.1 && *y > 0.1));
    }

    fn near(a: Spot, b: Spot) -> bool {
        (a.0 - b.0).hypot(a.1 - b.1) < 1e-9
    }

    #[test]
    fn an_arc_by_angle_turns_counter_clockwise() {
        // A quarter from the right of the origin to above it.
        let spots = arc_by_angle((1.0, 0.0), (0.0, 1.0), 90.0);
        assert!(
            spots
                .iter()
                .all(|spot| near((spot.0.hypot(spot.1), 0.0), (1.0, 0.0)))
        );
        // The other way the center is on the other side.
        let spots = arc_by_angle((1.0, 0.0), (0.0, 1.0), -90.0);
        assert!(
            (spots.iter()).all(|spot| near(((spot.0 - 1.0).hypot(spot.1 - 1.0), 0.0), (1.0, 0.0)))
        );
        // Three quarters stay on the first circle's other part.
        let spots = arc_by_angle((0.0, 1.0), (1.0, 0.0), 270.0);
        assert!(spots.iter().any(|&spot| spot.0 < -0.9));
        assert!(
            spots
                .iter()
                .all(|spot| near((spot.0.hypot(spot.1), 0.0), (1.0, 0.0)))
        );
    }
}
