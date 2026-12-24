//! Distances and places of points.

use crate::units::Point;

/// The nearest point of a grid that has the origin on it. A grid of nothing
/// leaves every point where it is.
///
/// # Examples
///
/// ```
/// use nova_core::{Point, snap};
///
/// assert_eq!(snap(Point { x: 7, y: -4 }, 5), Point { x: 5, y: -5 });
/// ```
pub fn snap(point: Point, grid: i64) -> Point {
    if grid <= 0 {
        return point;
    }
    let round = |value: i64| {
        (value.saturating_add(grid / 2))
            .div_euclid(grid)
            .saturating_mul(grid)
    };
    Point {
        x: round(point.x),
        y: round(point.y),
    }
}

/// How far two points are apart.
pub fn distance(a: Point, b: Point) -> f64 {
    let (x, y) = (a.x.abs_diff(b.x) as f64, a.y.abs_diff(b.y) as f64);
    x.hypot(y)
}

/// How far a point is from the straight line between two others.
///
/// # Examples
///
/// ```
/// use nova_core::{Point, distance_to_line};
///
/// let (from, to) = (Point { x: 0, y: 0 }, Point { x: 10, y: 0 });
/// assert_eq!(distance_to_line(Point { x: 5, y: 3 }, from, to), 3.0);
/// // The line ends there.
/// assert_eq!(distance_to_line(Point { x: 14, y: 3 }, from, to), 5.0);
/// ```
pub fn distance_to_line(point: Point, from: Point, to: Point) -> f64 {
    let part = |a: i64, b: i64| (i128::from(a) - i128::from(b)) as f64;
    let (dx, dy) = (part(to.x, from.x), part(to.y, from.y));
    let (px, py) = (part(point.x, from.x), part(point.y, from.y));
    let squared = dx * dx + dy * dy;
    let along = match squared {
        0.0 => 0.0,
        _ => ((px * dx + py * dy) / squared).clamp(0.0, 1.0),
    };
    (px - along * dx).hypot(py - along * dy)
}

/// Whether a point is inside the closed line through `corners`.
///
/// # Examples
///
/// ```
/// use nova_core::{Point, is_inside};
///
/// let corners = [(0, 0), (9, 0), (0, 9)].map(|(x, y)| Point { x, y });
/// assert!(is_inside(Point { x: 2, y: 2 }, &corners));
/// assert!(!is_inside(Point { x: 7, y: 7 }, &corners));
/// ```
pub fn is_inside(point: Point, corners: &[Point]) -> bool {
    let (x, y) = (point.x as f64, point.y as f64);
    let ends = corners.iter().zip(corners.iter().cycle().skip(1));
    let crossed = ends.filter(|(a, b)| {
        (a.y > point.y) != (b.y > point.y) && {
            let (ax, ay, bx, by) = (a.x as f64, a.y as f64, b.x as f64, b.y as f64);
            x < ax + (y - ay) / (by - ay) * (bx - ax)
        }
    });
    crossed.count() % 2 == 1
}
