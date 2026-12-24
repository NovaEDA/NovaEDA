//! Helpers for finding out what is joined to what.

use std::collections::HashSet;

use crate::{Point, Wire};

/// Things, numbered from 0, that are put into groups step by step.
///
/// # Examples
///
/// ```
/// use nova_core::Groups;
///
/// let mut groups = Groups::new(3);
/// groups.join(0, 2);
/// assert_eq!(groups.of(0), groups.of(2));
/// assert_ne!(groups.of(0), groups.of(1));
/// ```
#[derive(Debug, Clone)]
pub struct Groups {
    /// For each thing another one of its group, or itself.
    parents: Vec<usize>,
}

impl Groups {
    /// Each of `count` things in a group of its own.
    pub fn new(count: usize) -> Self {
        Groups {
            parents: (0..count).collect(),
        }
    }

    /// Adds a thing in a group of its own and returns its number.
    pub fn add(&mut self) -> usize {
        self.parents.push(self.parents.len());
        self.parents.len() - 1
    }

    /// The thing that stands for the group of `item`. It is the same for all
    /// of the group until something else is joined to it.
    pub fn of(&mut self, mut item: usize) -> usize {
        while self.parents[item] != item {
            self.parents[item] = self.parents[self.parents[item]];
            item = self.parents[item];
        }
        item
    }

    /// Makes the groups of two things one.
    pub fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.of(a), self.of(b));
        self.parents[b] = a;
    }

    /// Joins what touches on one sheet. `wires` come with their numbers among
    /// the things, and `others` are more things with the points they are at.
    ///
    /// Things at the same point are joined, and a wire with all that lies or
    /// ends on it. Wires that only cross are not.
    pub fn join_touching(
        &mut self,
        wires: &[(usize, Wire)],
        others: impl IntoIterator<Item = (Point, usize)>,
    ) {
        self.join_beside(wires, &[], others);
    }

    /// As [`Groups::join_touching`], on a sheet with these buses. Wires that
    /// end at one point of a bus are not joined by that.
    pub(crate) fn join_beside(
        &mut self,
        wires: &[(usize, Wire)],
        buses: &[Wire],
        others: impl IntoIterator<Item = (Point, usize)>,
    ) {
        let mut on_buses: HashSet<Point> = HashSet::new();
        if !buses.is_empty() {
            let ends = wires.iter().flat_map(|(_, wire)| [wire.from, wire.to]);
            let ends = PointIndex::new(ends.map(|end| (end, ())));
            for bus in buses {
                on_buses.extend(ends.on(bus).map(|(end, ())| end));
            }
        }
        let wire_ends = (wires.iter())
            .flat_map(|(number, wire)| [(wire.from, *number), (wire.to, *number)])
            .filter(|(end, _)| !on_buses.contains(end));
        let mut ends: Vec<(Point, usize)> = wire_ends.chain(others).collect();
        // One thing for each point is enough, as the others are joined to it.
        ends.sort_unstable_by_key(|(point, _)| (point.x, point.y));
        ends.dedup_by(|(point, item), (first_point, first)| {
            let is_same = point == first_point;
            if is_same {
                self.join(*first, *item);
            }
            is_same
        });
        let ends = PointIndex::new(ends);
        for (number, wire) in wires {
            for (_, other) in ends.on(wire) {
                self.join(*number, other);
            }
        }
    }
}

/// Points, each with something that is there, to look up by wire.
///
/// # Examples
///
/// ```
/// use nova_core::{FIRST_SHEET, Point, PointIndex, Wire};
///
/// let index = PointIndex::new([(Point { x: 1, y: 0 }, "a"), (Point { x: 1, y: 5 }, "b")]);
/// let (from, to) = (Point { x: 0, y: 0 }, Point { x: 9, y: 0 });
/// let wire = Wire { sheet: FIRST_SHEET, from, to };
/// let found: Vec<_> = index.on(&wire).collect();
/// assert_eq!(found, [(Point { x: 1, y: 0 }, "a")]);
/// ```
#[derive(Debug, Clone)]
pub struct PointIndex<T> {
    /// The points by `x`, then `y`.
    by_x: Vec<(Point, T)>,
    /// The points by `y`, then `x`, for wires that are level. By `x` alone
    /// they would have to pass everything above and below them.
    by_y: Vec<(Point, T)>,
}

impl<T: Copy> PointIndex<T> {
    /// An index of these points. The same point may be there several times.
    pub fn new(points: impl IntoIterator<Item = (Point, T)>) -> Self {
        let mut by_x: Vec<(Point, T)> = points.into_iter().collect();
        by_x.sort_by_key(|(point, _)| (point.x, point.y));
        let mut by_y = by_x.clone();
        by_y.sort_by_key(|(point, _)| (point.y, point.x));
        PointIndex { by_x, by_y }
    }

    /// All that lies on the wire, its ends included.
    pub fn on(&self, wire: &Wire) -> impl Iterator<Item = (Point, T)> {
        let wire = *wire;
        let (a, b) = (wire.from, wire.to);
        let (left, right) = (a.x.min(b.x), a.x.max(b.x));
        let (top, bottom) = (a.y.min(b.y), a.y.max(b.y));
        let between = if top == bottom {
            let start = (self.by_y).partition_point(|(p, _)| (p.y, p.x) < (top, left));
            let count = self.by_y[start..].partition_point(|(p, _)| (p.y, p.x) <= (top, right));
            &self.by_y[start..start + count]
        } else {
            let start = (self.by_x).partition_point(|(p, _)| (p.x, p.y) < (left, top));
            let count = self.by_x[start..].partition_point(|(p, _)| (p.x, p.y) <= (right, bottom));
            &self.by_x[start..start + count]
        };
        (between.iter().copied()).filter(move |(point, _)| wire.contains(*point))
    }
}
