//! Finding what is near a place without looking at everything.

use std::cell::Cell;

use nova_core::{Area, Point, parallel};

use super::grown;

/// How many boxes are put together to a larger one.
const FAN: usize = 8;

/// Rectangles, each around something that is known by its number, in a tree
/// of larger and larger ones.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Tree {
    /// The numbers in the order of the lowest boxes.
    order: Vec<u32>,
    /// The boxes level by level, the lowest one first.
    levels: Vec<Vec<Area>>,
}

impl Tree {
    /// A tree of these rectangles, which are numbered from zero.
    pub(crate) fn new(areas: &[Area]) -> Self {
        let mut order: Vec<(Point, u32)> = (areas.iter().zip(0..))
            .map(|(Area { from, to }, number)| {
                let middle = Point {
                    x: from.x / 2 + to.x / 2,
                    y: from.y / 2 + to.y / 2,
                };
                (middle, number)
            })
            .collect();
        // First into columns, then each of them from the top down.
        parallel::sort_by(&mut order, |a, b| a.0.x.cmp(&b.0.x));
        let boxes = areas.len().div_ceil(FAN);
        let columns = (boxes as f64).sqrt().ceil().max(1.0) as usize;
        for column in order.chunks_mut((boxes.div_ceil(columns) * FAN).max(1)) {
            column.sort_unstable_by_key(|(middle, _)| middle.y);
        }
        let order: Vec<u32> = order.into_iter().map(|(_, number)| number).collect();
        let mut levels = vec![order.iter().map(|number| areas[*number as usize]).collect()];
        while let Some(last) = levels.last().filter(|last: &&Vec<Area>| last.len() > FAN) {
            let next = last.chunks(FAN).map(around).collect();
            levels.push(next);
        }
        Tree { order, levels }
    }

    /// The rectangle around all of them, if there are any.
    pub(crate) fn area(&self) -> Option<Area> {
        let level = self.levels.last().filter(|level| !level.is_empty())?;
        Some(around(level))
    }

    /// Calls `found` with the number of every rectangle that touches `area`.
    pub(crate) fn near(&self, area: &Area, found: impl FnMut(usize)) {
        self.search(|around| touches(around, area), found);
    }

    /// Calls `found` with the number of every rectangle that may be within
    /// `beyond` of a straight line. One that goes across a board has much
    /// around it that is not near.
    pub(crate) fn near_line(&self, from: Point, to: Point, beyond: i64, found: impl FnMut(usize)) {
        let area = grown(Area::around([from, to]).unwrap_or_default(), beyond);
        let (x, y) = ((to.x - from.x) as f64, (to.y - from.y) as f64);
        let most = 2.0 * beyond as f64 * x.hypot(y);
        let is_by = |around: &Area| {
            let middle = |a: i64, b: i64, start: i64| (a - start) as f64 + (b - start) as f64;
            let across = middle(around.from.y, around.to.y, from.y) * x
                - middle(around.from.x, around.to.x, from.x) * y;
            let (width, height) = (around.to.x - around.from.x, around.to.y - around.from.y);
            across.abs() <= most + width as f64 * y.abs() + height as f64 * x.abs()
        };
        self.search(|around| touches(around, &area) && is_by(around), found);
    }

    /// Goes from a point to the left, and calls `found` with the number of
    /// every rectangle on the way. It says how far to go on from then, so that
    /// what is further left is not looked at.
    pub(crate) fn left_of(&self, point: Point, mut found: impl FnMut(usize) -> i64) {
        let last = Cell::new(i64::MIN);
        let is_on = |around: &Area| {
            around.from.x <= point.x
                && around.to.x >= last.get()
                && around.from.y <= point.y
                && point.y <= around.to.y
        };
        self.search(is_on, |number| last.set(found(number)));
    }

    fn search(&self, is_near: impl Fn(&Area) -> bool, mut found: impl FnMut(usize)) {
        let top = self.levels.len().saturating_sub(1);
        let mut open: Vec<(usize, usize)> = Vec::new();
        if let Some(level) = self.levels.last() {
            open.extend((0..level.len()).map(|at| (top, at)));
        }
        while let Some((level, at)) = open.pop() {
            if !is_near(&self.levels[level][at]) {
                continue;
            }
            match level.checked_sub(1) {
                None => found(self.order[at] as usize),
                Some(below) => {
                    let end = (at * FAN + FAN).min(self.levels[below].len());
                    open.extend((at * FAN..end).map(|at| (below, at)));
                }
            }
        }
    }
}

/// Whether two rectangles have a point in common.
pub(crate) fn touches(a: &Area, b: &Area) -> bool {
    a.from.x <= b.to.x && b.from.x <= a.to.x && a.from.y <= b.to.y && b.from.y <= a.to.y
}

fn around(areas: &[Area]) -> Area {
    let points = areas.iter().flat_map(|area| [area.from, area.to]);
    Area::around(points).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use nova_core::Contour;

    use super::*;
    use crate::Blob;
    use crate::shape::clip::tests::Dice;

    #[test]
    fn everything_near_is_found_once() {
        let mut dice = Dice(7);
        for count in [0, 1, 8, 9, 65, 700] {
            let mut area = |most: i64| {
                let from = Point {
                    x: dice.roll(1000),
                    y: dice.roll(1000),
                };
                Area {
                    from,
                    to: Point {
                        x: from.x + dice.roll(most),
                        y: from.y + dice.roll(most),
                    },
                }
            };
            let areas: Vec<Area> = (0..count).map(|_| area(60)).collect();
            let tree = Tree::new(&areas);
            for _ in 0..50 {
                let place = area(200);
                let mut found = Vec::new();
                tree.near(&place, |number| found.push(number));
                found.sort_unstable();
                let all = (0..count).filter(|number| touches(&areas[*number], &place));
                assert!(all.eq(found), "{count} {place:?}");

                let (from, to) = (place.from, place.to);
                let mut found = Vec::new();
                tree.near_line(from, to, 20, |number| found.push(number));
                let line = Blob::line(from, to, 0);
                for (number, area) in areas.iter().enumerate() {
                    let corners = Contour::rectangle(area.from, area.to).points();
                    let gap = Blob::polygon(corners).gap(&line).width;
                    let is_found = found.contains(&number);
                    // Those at the corners are found though they are not near.
                    assert!(is_found || gap > 20.0, "{gap}");
                    assert!(!is_found || gap < 60.0, "{gap}");
                }
            }
        }
    }
}
