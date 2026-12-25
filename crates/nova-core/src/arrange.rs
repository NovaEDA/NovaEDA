//! What is done to several things at once: lining them up, spreading them
//! evenly, and selecting all that are alike.

use crate::{Area, Point};

/// How several things are lined up or spread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrangement {
    /// Their left ends are where the leftmost one is.
    Left,
    /// Their middles are one above the other.
    Center,
    /// Their right ends are where the rightmost one is.
    Right,
    /// Their upper ends are where the topmost one is.
    Top,
    /// Their middles are side by side.
    Middle,
    /// Their lower ends are where the lowest one is.
    Bottom,
    /// The gaps between them from left to right are the same. The outer ones
    /// stay where they are.
    Across,
    /// The gaps between them from top to bottom are the same.
    Down,
}

/// What things have in common that are selected together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alike {
    /// The value of parts.
    Value,
    /// The footprint of parts.
    Footprint,
    /// The net that they belong to.
    Net,
}

impl Alike {
    /// Every one of them.
    pub const ALL: [Alike; 3] = [Alike::Value, Alike::Footprint, Alike::Net];
}

impl Arrangement {
    /// Every one of them, those that line up first.
    pub const ALL: [Arrangement; 8] = [
        Arrangement::Left,
        Arrangement::Center,
        Arrangement::Right,
        Arrangement::Top,
        Arrangement::Middle,
        Arrangement::Bottom,
        Arrangement::Across,
        Arrangement::Down,
    ];

    /// How many things it needs to change anything.
    pub fn least(self) -> usize {
        match self {
            Arrangement::Across | Arrangement::Down => 3,
            _ => 2,
        }
    }

    /// What a step that does it begins with.
    pub fn verb(self) -> &'static str {
        match self {
            Arrangement::Across | Arrangement::Down => "Spread",
            _ => "Align",
        }
    }

    /// Whether it moves things to the left and right, and not up and down.
    fn is_sideways(self) -> bool {
        matches!(
            self,
            Arrangement::Left | Arrangement::Center | Arrangement::Right | Arrangement::Across
        )
    }
}

/// How far each of the things in these rectangles is to be moved.
///
/// # Examples
///
/// ```
/// use nova_core::{Area, Arrangement, Point, arrange};
///
/// let area = |x, y| Area {
///     from: Point { x, y },
///     to: Point { x: x + 10, y: y + 10 },
/// };
/// let moves = arrange(&[area(0, 0), area(7, 30)], Arrangement::Left);
/// assert_eq!(moves, [Point { x: 0, y: 0 }, Point { x: -7, y: 0 }]);
/// ```
pub fn arrange(areas: &[Area], how: Arrangement) -> Vec<Point> {
    let is_sideways = how.is_sideways();
    // From where to where each reaches along the way that it is moved.
    let spans = areas.iter().map(|area| match is_sideways {
        true => (area.from.x, area.to.x),
        false => (area.from.y, area.to.y),
    });
    let spans: Vec<(i64, i64)> = spans.collect();
    let low = spans.iter().map(|span| span.0).min().unwrap_or_default();
    let high = spans.iter().map(|span| span.1).max().unwrap_or_default();
    let moves: Vec<i64> = match how {
        _ if areas.len() < how.least() => vec![0; areas.len()],
        Arrangement::Left | Arrangement::Top => spans
            .iter()
            .map(|(from, _)| low.saturating_sub(*from))
            .collect(),
        Arrangement::Right | Arrangement::Bottom => spans
            .iter()
            .map(|(_, to)| high.saturating_sub(*to))
            .collect(),
        Arrangement::Center | Arrangement::Middle => {
            let middle = low.midpoint(high);
            let away = |(from, to): &(i64, i64)| middle.saturating_sub(from.midpoint(*to));
            spans.iter().map(away).collect()
        }
        Arrangement::Across | Arrangement::Down => spread(&spans),
    };
    let point = |by| match is_sideways {
        true => Point { x: by, y: 0 },
        false => Point { x: 0, y: by },
    };
    moves.into_iter().map(point).collect()
}

/// How far each is moved so that the gaps between them are the same. The one
/// that begins first and the one that ends last stay.
fn spread(spans: &[(i64, i64)]) -> Vec<i64> {
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by_key(|&at| (spans[at].0.midpoint(spans[at].1), spans[at], at));
    // As wide numbers, for things at the very ends of what a position can say.
    let wide = |at: usize| (i128::from(spans[at].0), i128::from(spans[at].1));
    let (first, last) = (order[0], order[order.len() - 1]);
    let inner = &order[1..order.len() - 1];
    let filled: i128 = inner.iter().map(|&at| wide(at).1 - wide(at).0).sum();
    let gaps = (order.len() - 1) as i128;
    let room = wide(last).0 - wide(first).1 - filled;
    let mut moves = vec![0; spans.len()];
    let mut end = wide(first).1;
    for (number, &at) in (1_i128..).zip(inner) {
        let from = end + room * number / gaps;
        let (old, to) = wide(at);
        moves[at] = i64::try_from(from - old).unwrap_or_default();
        end += to - old;
    }
    moves
}
