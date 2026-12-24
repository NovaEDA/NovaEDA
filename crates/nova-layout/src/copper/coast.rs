//! Which of many islands something is on.

use std::collections::BTreeMap;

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
        let ray = Area {
            from: Point {
                x: i64::MIN,
                y: point.y,
            },
            to: point,
        };
        // A line from the outside to the point crosses the edge of the island
        // that it is on an odd number of times.
        let mut crossed: BTreeMap<u32, bool> = BTreeMap::new();
        self.tree.near(&ray, |side| {
            let (a, b, island) = self.sides[side];
            if (a.y > point.y) == (b.y > point.y) {
                return;
            }
            let part = (point.y - a.y) as f64 / (b.y - a.y) as f64;
            if a.x as f64 + (b.x - a.x) as f64 * part <= point.x as f64 {
                *crossed.entry(island).or_default() ^= true;
            }
        });
        let found = crossed.into_iter().find(|(_, is_odd)| *is_odd);
        found.map(|(island, _)| island)
    }

    /// The islands that a blob touches, in their order.
    pub(crate) fn touched(&self, blob: &Blob) -> Vec<u32> {
        let inside = blob.core.first().and_then(|point| self.island_at(*point));
        let mut found: Vec<u32> = inside.into_iter().collect();
        self.sides_near(blob, 0, |island, gap| {
            if gap <= 0.0 {
                found.push(island);
            }
        });
        found.sort_unstable();
        found.dedup();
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
