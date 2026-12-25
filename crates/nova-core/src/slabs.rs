//! Cutting what is inside closed lines into pieces that are easy to fill.

use crate::units::Point;

/// A side of a closed line that is not level, from its upper end to its lower
/// one.
#[derive(Debug, Clone, Copy)]
struct Side {
    top: Point,
    bottom: Point,
}

impl Side {
    fn x(&self, y: i64) -> i64 {
        if y <= self.top.y {
            return self.top.x;
        }
        if y >= self.bottom.y {
            return self.bottom.x;
        }
        self.slanted(y as f64).round() as i64
    }

    fn slanted(&self, y: f64) -> f64 {
        let (dx, dy) = (self.bottom.x as f64 - self.top.x as f64, self.height());
        self.top.x as f64 + dx * ((y - self.top.y as f64) / dy)
    }

    fn height(&self) -> f64 {
        self.bottom.y as f64 - self.top.y as f64
    }
}

/// The inside of closed lines as pieces with a level top and bottom, each as
/// its corners from the top left on, clockwise on the screen. What an odd
/// number of the lines is around is inside, so a line within another one is
/// the edge of a hole.
///
/// The lines should not cross; where they do, the pieces are near them only.
///
/// # Examples
///
/// ```
/// use nova_core::{Point, slabs};
///
/// let at = |x, y| Point { x, y };
/// let triangle = [at(0, 0), at(10, 10), at(0, 10)];
/// assert_eq!(slabs(&[triangle]), [[at(0, 0), at(0, 0), at(10, 10), at(0, 10)]]);
/// ```
pub fn slabs<L: AsRef<[Point]>>(lines: &[L]) -> Vec<[Point; 4]> {
    slabs_while(lines, |_| true).unwrap_or_default()
}

/// Cuts like [`slabs`], and gives up as soon as `goes_on` returns `false`. It
/// is told again and again how many sides were looked at since the last time,
/// which can be very many for lines with a lot of corners side by side.
pub fn slabs_while<L: AsRef<[Point]>>(
    lines: &[L],
    mut goes_on: impl FnMut(usize) -> bool,
) -> Option<Vec<[Point; 4]>> {
    let mut sides = Vec::new();
    for line in lines {
        let points = line.as_ref();
        let ends = points.iter().zip(points.iter().cycle().skip(1));
        sides.extend(ends.filter(|(a, b)| a.y != b.y).map(|(a, b)| {
            let (top, bottom) = if a.y < b.y { (*a, *b) } else { (*b, *a) };
            Side { top, bottom }
        }));
    }
    sides.sort_unstable_by_key(|side| (side.top.y, side.top.x));
    let mut levels: Vec<i64> = (sides.iter())
        .flat_map(|side| [side.top.y, side.bottom.y])
        .collect();
    levels.sort_unstable();
    levels.dedup();

    let mut pieces = Vec::new();
    let mut close = |(left, right, from): (usize, usize, i64), to: i64| {
        let [left, right] = [left, right].map(|index: usize| sides[index]);
        let at = |side: Side, y: i64| Point { x: side.x(y), y };
        pieces.push([at(left, from), at(right, from), at(right, to), at(left, to)]);
    };
    // The sides that cross the level, from left to right, and the pieces
    // between them, each with the level it begins at. Which piece begins at a
    // side is also kept with that side, together with the level it was seen at
    // last, so that it need not be looked for.
    let mut crossing: Vec<(f64, usize)> = Vec::new();
    let mut open: Vec<(usize, usize, i64)> = Vec::new();
    let mut begun: Vec<Option<(usize, i64, i64)>> = vec![None; sides.len()];
    let mut next = 0;
    for ends in levels.windows(2) {
        let (from, to) = (ends[0], ends[1]);
        crossing.retain(|(_, index)| sides[*index].bottom.y > from);
        while next < sides.len() && sides[next].top.y == from {
            crossing.push((0.0, next));
            next += 1;
        }
        let middle = (from as f64 + to as f64) / 2.0;
        for (x, index) in &mut crossing {
            *x = sides[*index].slanted(middle);
        }
        crossing.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        // Those that go on between the same sides stay one piece.
        let before = std::mem::take(&mut open);
        for [(_, left), (_, right)] in crossing.as_chunks().0 {
            let (left, right) = (*left, *right);
            let since = match begun[left] {
                Some((same, since, _)) if same == right => since,
                _ => from,
            };
            begun[left] = Some((right, since, from));
            open.push((left, right, since));
        }
        for piece in &before {
            let (left, right, since) = *piece;
            if begun[left] != Some((right, since, from)) {
                close(*piece, from);
            }
        }
        // A piece that ends must not be taken up again further down.
        for (left, ..) in &before {
            if begun[*left].is_some_and(|(_, _, seen)| seen != from) {
                begun[*left] = None;
            }
        }
        if !goes_on(crossing.len() + before.len()) {
            return None;
        }
    }
    if let Some(end) = levels.last() {
        open.into_iter().for_each(|piece| close(piece, *end));
    }
    Some(pieces)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i64, y: i64) -> Point {
        Point { x, y }
    }

    /// Twice the area of all pieces.
    fn doubled(pieces: &[[Point; 4]]) -> i64 {
        let of = |[a, b, c, d]: &[Point; 4]| ((b.x - a.x) + (c.x - d.x)) * (d.y - a.y);
        pieces.iter().map(of).sum()
    }

    #[test]
    fn cutting_is_given_up_when_told_so() {
        // Teeth of which all reach from the top to the bottom.
        let teeth: Vec<Vec<Point>> = (0..100)
            .map(|x| {
                vec![
                    at(10 * x, x),
                    at(10 * x + 5, 1000 + x),
                    at(10 * x, 1000 + x),
                ]
            })
            .collect();
        let mut left = 500;
        let cut = slabs_while(&teeth, |much| {
            left -= i64::try_from(much).unwrap();
            left > 0
        });
        assert!(cut.is_none());
        assert_eq!(slabs_while(&teeth, |_| true).unwrap(), slabs(&teeth));
    }

    #[test]
    fn a_line_with_a_bay_and_a_hole_is_filled_around_them() {
        let outer = vec![at(0, 0), at(40, 0), at(20, 20), at(40, 40), at(0, 40)];
        let hole = vec![at(5, 10), at(5, 30), at(10, 30), at(10, 10)];
        let pieces = slabs(&[outer, hole]);
        assert_eq!(doubled(&pieces), 2 * (1600 - 400 - 100));
        for [a, b, c, d] in &pieces {
            assert!(a.x <= b.x && d.x <= c.x && a.y < d.y, "{pieces:?}");
        }
        // Pieces go on past the corners of others.
        assert!(pieces.len() <= 7, "{pieces:?}");
    }

    #[test]
    fn nothing_is_inside_a_flat_line() {
        assert!(slabs(&[vec![at(0, 0), at(5, 0), at(9, 0)]]).is_empty());
        assert!(slabs::<Vec<Point>>(&[]).is_empty());
        assert!(slabs(&[Vec::<Point>::new()]).is_empty());
    }
}
