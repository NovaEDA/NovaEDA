//! Finding what is near a place without looking at everything.

use nova_core::Area;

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
        let middle = |number: &u32| {
            let Area { from, to } = areas[*number as usize];
            (from.x / 2 + to.x / 2, from.y / 2 + to.y / 2)
        };
        let mut order: Vec<u32> = (0..areas.len() as u32).collect();
        // First into columns, then each of them from the top down.
        order.sort_unstable_by_key(|number| middle(number).0);
        let boxes = areas.len().div_ceil(FAN);
        let columns = (boxes as f64).sqrt().ceil().max(1.0) as usize;
        for column in order.chunks_mut((boxes.div_ceil(columns) * FAN).max(1)) {
            column.sort_unstable_by_key(|number| middle(number).1);
        }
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
    pub(crate) fn near(&self, area: &Area, mut found: impl FnMut(usize)) {
        let top = self.levels.len().saturating_sub(1);
        let mut open: Vec<(usize, usize)> = Vec::new();
        if let Some(level) = self.levels.last() {
            open.extend((0..level.len()).map(|at| (top, at)));
        }
        while let Some((level, at)) = open.pop() {
            if !touches(&self.levels[level][at], area) {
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
    use nova_core::Point;

    use super::*;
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
            }
        }
    }
}
