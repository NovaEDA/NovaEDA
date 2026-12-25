//! Which of many islands something is on.

use nova_core::{Area, Point};

use crate::Blob;
use crate::shape::{Island, Tree};

/// The lines around islands, so that those near a place are found fast.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Coast {
    /// The ends of each line and the island it belongs to.
    sides: Vec<(Point, Point, u32)>,
    tree: Tree,
}

impl Coast {
    pub(crate) fn new<'i>(islands: impl IntoIterator<Item = &'i Island>) -> Self {
        let mut sides = Vec::new();
        for (number, island) in islands.into_iter().enumerate() {
            for line in island.lines() {
                let ends = line.iter().zip(line.iter().cycle().skip(1));
                sides.extend(ends.map(|(from, to)| (*from, *to, number as u32)));
            }
        }
        let area =
            |(from, to, _): &(Point, Point, u32)| Area::around([*from, *to]).unwrap_or_default();
        let areas: Vec<Area> = sides.iter().map(area).collect();
        Coast {
            tree: Tree::new(&areas),
            sides,
        }
    }

    /// The island that a point is on.
    pub(crate) fn island_at(&self, point: Point) -> Option<u32> {
        // The next line to the left tells, as an island is always on the same
        // side of the way that its lines go.
        let mut next: Option<(f64, &(Point, Point, u32))> = None;
        self.tree.left_of(point, |side| {
            let side = &self.sides[side];
            let (a, b, _) = side;
            let is_across = (a.y > point.y) != (b.y > point.y);
            let part = (point.y - a.y) as f64 / (b.y - a.y) as f64;
            let x = a.x as f64 + (b.x - a.x) as f64 * part;
            if is_across && x <= point.x as f64 {
                let is_next = next.is_none_or(|(last, other)| {
                    // Lines that meet there go apart below.
                    x > last || (x == last && leans_right(other, side))
                });
                if is_next {
                    next = Some((x, side));
                }
            }
            next.map_or(i64::MIN, |(x, _)| x.floor() as i64)
        });
        let (_, (from, to, island)) = next?;
        (to.y < from.y).then_some(*island)
    }

    /// The islands that a blob touches, in their order.
    pub(crate) fn touched(&self, blob: &Blob) -> Vec<u32> {
        let inside = blob.core.first().and_then(|point| self.island_at(*point));
        let mut found: Vec<u32> = inside.into_iter().collect();
        self.tree.near(&blob.area(), |side| {
            let (from, to, island) = self.sides[side];
            if !found.contains(&island) && Blob::line(from, to, 0).gap(blob).width <= 0.0 {
                found.push(island);
            }
        });
        found.sort_unstable();
        found
    }

    /// Calls `found` with an island of each for those that touch.
    pub(crate) fn meet(&self, other: &Coast, mut found: impl FnMut(u32, u32)) {
        // One line of an island is enough to tell whether it is on another.
        for (island, at) in self.starts() {
            if let Some(around) = other.island_at(at) {
                found(island, around);
            }
        }
        for (island, at) in other.starts() {
            if let Some(around) = self.island_at(at) {
                found(around, island);
            }
        }
        let Some(area) = other.tree.area() else {
            return;
        };
        self.tree.near(&area, |side| {
            let (from, to, island) = self.sides[side];
            other.sides_near(&Blob::line(from, to, 0), 0, |around, gap| {
                if gap <= 0.0 {
                    found(island, around);
                }
            });
        });
    }

    /// A point of each island.
    fn starts(&self) -> impl Iterator<Item = (u32, Point)> {
        let islands = self.sides.chunk_by(|a, b| a.2 == b.2);
        islands.map(|sides| (sides[0].2, sides[0].0))
    }

    /// The rectangle around all islands, if there are any.
    pub(crate) fn area(&self) -> Option<Area> {
        self.tree.area()
    }

    /// How far a blob is from the nearest island, which is nothing for one that
    /// touches it. What is further than `beyond` is not looked for.
    pub(crate) fn gap(&self, blob: &Blob, beyond: i64) -> f64 {
        let first = blob.core.first();
        if first.is_some_and(|point| self.island_at(*point).is_some()) {
            return 0.0;
        }
        let mut nearest = f64::INFINITY;
        self.sides_near(blob, beyond, |_, gap| nearest = nearest.min(gap));
        nearest
    }

    /// How near the islands come to those of another coast, and where. What is
    /// further than `beyond` is not looked for.
    pub(crate) fn narrowest(&self, other: &Coast, beyond: i64) -> Option<(f64, Point)> {
        let mut inside = (self.starts().map(|(_, at)| (other, at)))
            .chain(other.starts().map(|(_, at)| (self, at)));
        if let Some((_, at)) = inside.find(|(around, at)| around.island_at(*at).is_some()) {
            return Some((0.0, at));
        }
        let area = crate::shape::grown(other.area()?, beyond);
        let mut nearest: Option<(f64, Point)> = None;
        self.tree.near(&area, |side| {
            let (from, to, _) = self.sides[side];
            let line = Blob::line(from, to, 0);
            other.sides_near(&line, beyond, |_, gap| {
                if nearest.is_none_or(|(known, _)| gap < known) {
                    nearest = Some((gap, line.middle()));
                }
            });
        });
        nearest
    }

    /// Calls `found` with the island and the gap for every line that is near a
    /// blob, up to `beyond`.
    pub(crate) fn sides_near(&self, blob: &Blob, beyond: i64, mut found: impl FnMut(u32, f64)) {
        let area = crate::shape::grown(blob.area(), beyond);
        self.tree.near(&area, |side| {
            let (from, to, island) = self.sides[side];
            found(island, Blob::line(from, to, 0).gap(blob).width);
        });
    }
}

/// Whether the second of two lines, neither of which is level, goes further to
/// the right on its way down than the first.
fn leans_right(first: &(Point, Point, u32), second: &(Point, Point, u32)) -> bool {
    let way = |(a, b, _): &(Point, Point, u32)| {
        let (x, y) = (i128::from(b.x - a.x), i128::from(b.y - a.y));
        if y < 0 { (-x, -y) } else { (x, y) }
    };
    let ((ax, ay), (bx, by)) = (way(first), way(second));
    ax * by < bx * ay
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::Clip;
    use crate::shape::tests::{Dice, at, is_on};

    #[test]
    fn the_island_at_each_point_is_found() {
        let mut dice = Dice(5);
        for _ in 0..40 {
            let mut clip = Clip::default();
            for group in [0, 0, 0, 0, 0, 0, 1, 1, 1, 1] {
                let mut point = || at(dice.roll(30), dice.roll(30));
                clip.add_around(group, &[point(), point(), point()]);
            }
            // Many of these touch at their corners.
            let islands = clip.islands(|counts| counts[0] == 1 && counts[1] == 0);
            let coast = Coast::new(&islands);
            for number in 0..31 * 31 {
                let point = at(number % 31, number / 31);
                let found = coast.island_at(point);
                assert_eq!(found.is_some(), is_on(&islands, point), "{point:?}");
                if let Some(island) = found {
                    assert!(is_on(&islands[island as usize..][..1], point), "{point:?}");
                }
            }
        }
    }
}
