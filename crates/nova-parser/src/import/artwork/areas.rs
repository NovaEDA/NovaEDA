//! What is filled of lines that are inside of each other.

use nova_core::{Area, Contour, Point, is_inside};

/// Which places inside of several lines are filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rule {
    /// Those that not as many lines go around to the right as to the left.
    NonZero,
    /// Those inside of one line, of three, and so on.
    EvenOdd,
}

/// How much is still done for a drawing. Lines that are inside of each other
/// in the thousands could take hours otherwise.
#[derive(Debug)]
pub(super) struct Effort(u64);

impl Default for Effort {
    fn default() -> Self {
        Effort(1_000_000_000)
    }
}

impl Effort {
    fn spend(&mut self, count: usize) -> Result<(), String> {
        let left = self.0.checked_sub(count as u64);
        self.0 = left.ok_or("too many of its lines are inside of each other")?;
        Ok(())
    }
}

/// How many points of a line tell where it is. More of them do not tell more.
const MOST_POINTS: usize = 15;

/// A closed line with what is asked of it often.
struct Ring {
    contour: Contour,
    points: Vec<Point>,
    area: Area,
    /// How large it is, more than zero if it goes around clockwise.
    size: f64,
}

impl Ring {
    fn new(contour: Contour) -> Ring {
        let points = contour.points();
        let area = Area::around(points.iter().copied()).unwrap_or_default();
        let size = size_of_ring(&points, area.from);
        Ring {
            contour,
            points,
            area,
            size,
        }
    }

    /// Whether the other one is inside of it.
    fn holds(&self, other: &Ring, effort: &mut Effort) -> Result<bool, String> {
        effort.spend(1)?;
        let is_around = self.area.from.x <= other.area.from.x
            && self.area.from.y <= other.area.from.y
            && self.area.to.x >= other.area.to.x
            && self.area.to.y >= other.area.to.y;
        if !is_around || self.size.abs() <= other.size.abs() {
            return Ok(false);
        }
        effort.spend(MOST_POINTS.min(other.points.len()) * self.points.len())?;
        Ok(self.has_most(&other.points))
    }

    /// Whether most of some points are inside. Single ones may be on the line.
    fn has_most(&self, points: &[Point]) -> bool {
        let step = points.len().div_ceil(MOST_POINTS).max(1);
        let points = points.iter().step_by(step);
        let count = points.len();
        let inside = points.filter(|point| is_inside(**point, &self.points));
        2 * inside.count() > count
    }
}

/// How large the area in a closed line is, counted from a point near it. It is
/// less than zero if the line goes around counter-clockwise.
fn size_of_ring(points: &[Point], origin: Point) -> f64 {
    let place = |point: &Point| {
        let part = |a: i64, b: i64| (i128::from(a) - i128::from(b)) as f64;
        (part(point.x, origin.x), part(point.y, origin.y))
    };
    let nexts = points.iter().cycle().skip(1);
    let ends = points.iter().zip(nexts);
    let sizes = ends.map(|(a, b)| {
        let (a, b) = (place(a), place(b));
        a.0 * b.1 - a.1 * b.0
    });
    sizes.sum::<f64>() / 2.0
}

/// An area with holes in it.
pub(super) struct Surface {
    edge: Ring,
    holes: Vec<Ring>,
}

impl Surface {
    /// Whether the area in the line is all on it.
    fn holds(&self, ring: &Ring, effort: &mut Effort) -> Result<bool, String> {
        if !self.edge.holds(ring, effort)? {
            return Ok(false);
        }
        for hole in &self.holes {
            if hole.holds(ring, effort)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// One line around it, which goes to each hole and back.
    pub(super) fn contour(self, effort: &mut Effort) -> Result<Contour, String> {
        let mut contour = self.edge.contour;
        let mut count = self.edge.points.len();
        for hole in &self.holes {
            count += hole.points.len();
            effort.spend(count)?;
            contour.cut_out(&hole.contour);
        }
        Ok(contour)
    }
}

/// The areas that are filled if these lines are drawn together.
pub(super) fn surfaces(
    contours: Vec<Contour>,
    rule: Rule,
    effort: &mut Effort,
) -> Result<Vec<Surface>, String> {
    let mut rings: Vec<Ring> = contours.into_iter().map(Ring::new).collect();
    rings.retain(|ring| ring.size != 0.0);
    // Those that others are in come first.
    rings.sort_by(|a, b| b.size.abs().total_cmp(&a.size.abs()));

    let worth = |ring: &Ring| match rule {
        Rule::NonZero => ring.size.signum() as i64,
        Rule::EvenOdd => 1,
    };
    let is_filled = |count: i64| match rule {
        Rule::NonZero => count != 0,
        Rule::EvenOdd => count % 2 != 0,
    };
    // What each line is the edge of: an area, or a hole in one.
    let mut edges: Vec<(bool, bool, Option<usize>)> = Vec::with_capacity(rings.len());
    for (index, ring) in rings.iter().enumerate() {
        let mut around: Vec<usize> = Vec::new();
        for (other, larger) in rings[..index].iter().enumerate() {
            if larger.holds(ring, effort)? {
                around.push(other);
            }
        }
        let outside: i64 = around.iter().map(|other| worth(&rings[*other])).sum();
        let is_in = is_filled(outside + worth(ring));
        let is_area = |other: &usize| edges[*other].1 && !edges[*other].0;
        let of = around.iter().rev().copied().find(is_area);
        edges.push((is_filled(outside), is_in, of));
    }

    let mut surfaces: Vec<Surface> = Vec::new();
    let mut number_of = vec![0; rings.len()];
    for (index, (edge, sides)) in rings.into_iter().zip(edges).enumerate() {
        match sides {
            (false, true, _) => {
                number_of[index] = surfaces.len();
                let holes = Vec::new();
                surfaces.push(Surface { edge, holes });
            }
            (true, false, Some(of)) => surfaces[number_of[of]].holes.push(edge),
            _ => {}
        }
    }
    Ok(surfaces)
}

/// Cuts white areas out of those that they are on. What is white beside of
/// everything else is not seen.
pub(super) fn cut_white(
    below: &mut Vec<Surface>,
    white: Vec<Surface>,
    effort: &mut Effort,
) -> Result<(), String> {
    for Surface { edge, holes } in white {
        let mut on = None;
        for (at, surface) in below.iter().enumerate().rev() {
            if surface.holds(&edge, effort)? {
                on = Some(at);
                break;
            }
        }
        let Some(at) = on else {
            continue;
        };
        let (mut covered, others) = parted(std::mem::take(&mut below[at].holes), &edge, effort)?;
        below[at].holes = others;
        below[at].holes.push(edge);
        // In the holes of what is white, one still sees what is below it.
        for edge in holes {
            let (holes, others) = parted(covered, &edge, effort)?;
            covered = others;
            below.push(Surface { edge, holes });
        }
    }
    Ok(())
}

/// Those that are inside of a line, and the others.
fn parted(
    rings: Vec<Ring>,
    edge: &Ring,
    effort: &mut Effort,
) -> Result<(Vec<Ring>, Vec<Ring>), String> {
    let (mut inside, mut others) = (Vec::new(), Vec::new());
    for ring in rings {
        match edge.holds(&ring, effort)? {
            true => inside.push(ring),
            false => others.push(ring),
        }
    }
    Ok((inside, others))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_inside_of_each_other_are_not_looked_at_for_ever() {
        let circles = (1..=40).map(|radius| Contour::circle(Point::default(), radius * 1_000_000));
        let circles: Vec<Contour> = circles.collect();
        let mut effort = Effort::default();
        let found = surfaces(circles.clone(), Rule::EvenOdd, &mut effort).unwrap();
        // Each area has the next circle as its hole.
        assert_eq!(found.len(), 20);
        assert!(found.iter().all(|surface| surface.holes.len() == 1));
        let mut effort = Effort(1_000);
        assert!(surfaces(circles, Rule::EvenOdd, &mut effort).is_err());
    }
}
