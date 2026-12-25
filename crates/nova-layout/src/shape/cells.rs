//! Finding lines that can meet, for very many short ones.

use nova_core::{Area, Point};

use super::tree::touches;

/// Squares side by side, each with the numbers of the lines through it.
pub(super) struct Cells {
    /// All of the lines are in here. The first square is at its first corner.
    area: Area,
    /// How long their sides are.
    size: f64,
    columns: usize,
    rows: usize,
    /// Where the lines of each one start in `lines`.
    starts: Vec<u32>,
    lines: Vec<u32>,
}

impl Cells {
    /// Squares for these lines, each from its upper to its lower end. There
    /// are some more squares than lines, as lines are often close together.
    pub(super) fn new(lines: &[(Point, Point)]) -> Self {
        let area = Area::around(lines.iter().flat_map(|(from, to)| [*from, *to]));
        let Area { from, to } = area.unwrap_or_default();
        let (width, height) = ((to.x - from.x) as f64, (to.y - from.y) as f64);
        let count = 4.0 * lines.len().max(1) as f64;
        let size = (width * height / count).sqrt();
        let size = size.max(width.max(height) / count).max(1.0);
        let along = |length: f64| (length / size) as usize + 1;
        let mut cells = Cells {
            area: Area { from, to },
            size,
            columns: along(width),
            rows: along(height),
            starts: Vec::new(),
            lines: Vec::new(),
        };
        // Counted first, so that all of them are in one list.
        let mut starts = vec![0u32; cells.columns * cells.rows + 1];
        for line in lines {
            cells.on(*line, |cell| starts[cell + 1] += 1);
        }
        for cell in 1..starts.len() {
            starts[cell] += starts[cell - 1];
        }
        let mut next = starts.clone();
        let mut sorted = vec![0; starts.last().map_or(0, |count| *count as usize)];
        for (number, line) in lines.iter().enumerate() {
            cells.on(*line, |cell| {
                sorted[next[cell] as usize] = number as u32;
                next[cell] += 1;
            });
        }
        (cells.starts, cells.lines) = (starts, sorted);
        cells
    }

    /// Calls `found` with the lines that share a square with this one, which
    /// can be several times with the same one.
    pub(super) fn near(&self, line: (Point, Point), mut found: impl FnMut(usize)) {
        let area = Area::around([line.0, line.1]);
        if !area.is_some_and(|area| touches(&area, &self.area)) {
            return;
        }
        self.on(line, |cell| {
            let lines = self.starts[cell] as usize..self.starts[cell + 1] as usize;
            for other in &self.lines[lines] {
                found(*other as usize);
            }
        });
    }

    /// Calls `found` with every square that a line goes through.
    fn on(&self, (from, to): (Point, Point), mut found: impl FnMut(usize)) {
        let place = |point: Point| {
            let (x, y) = (point.x - self.area.from.x, point.y - self.area.from.y);
            (x as f64, y as f64)
        };
        let (a, b) = (place(from), place(to));
        let index = |at: f64, count: usize| ((at / self.size) as usize).min(count - 1);
        let (first, last) = (index(a.1, self.rows), index(b.1, self.rows));
        let slope = if b.1 > a.1 {
            (b.0 - a.0) / (b.1 - a.1)
        } else {
            0.0
        };
        for row in first..=last {
            let (mut start, mut end) = (a.0, b.0);
            if row > first {
                start = a.0 + slope * (row as f64 * self.size - a.1);
            }
            if row < last {
                end = a.0 + slope * ((row + 1) as f64 * self.size - a.1);
            }
            // A little more, as these are not exact.
            let low = index((start.min(end) - 1.0).max(0.0), self.columns);
            let high = index(start.max(end) + 1.0, self.columns);
            for column in low..=high {
                found(row * self.columns + column);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::clip::tests::{Dice, at};

    #[test]
    fn lines_that_cross_share_a_square() {
        let mut dice = Dice(9);
        for size in [3, 40, 3000] {
            let mut line = || {
                let mut point = || at(dice.roll(size), dice.roll(size * 2));
                let (a, b) = (point(), point());
                if (a.y, a.x) < (b.y, b.x) {
                    (a, b)
                } else {
                    (b, a)
                }
            };
            let lines: Vec<(Point, Point)> = (0..150).map(|_| line()).collect();
            let cells = Cells::new(&lines);
            for (number, a) in lines.iter().enumerate() {
                let mut near = Vec::new();
                cells.near(*a, |other| near.push(other));
                for (other, b) in lines.iter().enumerate() {
                    let gap = crate::Blob::line(a.0, a.1, 0).gap(&crate::Blob::line(b.0, b.1, 0));
                    if gap.width <= 0.0 {
                        assert!(near.contains(&other), "{number} {other} {a:?} {b:?}");
                    }
                }
            }
        }
        // Nothing, one line and a level row of them.
        assert!(Cells::new(&[]).lines.is_empty());
        let row: Vec<(Point, Point)> = (0..50).map(|x| (at(x, 7), at(x + 1, 7))).collect();
        let mut near = 0;
        Cells::new(&row).near(row[3], |_| near += 1);
        assert!((3..20).contains(&near), "{near}");
    }
}
