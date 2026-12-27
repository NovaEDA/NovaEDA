//! Things that are repeated in columns and rows, or around a point.

use crate::{Point, beside};

/// A full turn in millidegrees.
const FULL_TURN: u64 = 360_000;

/// How something is repeated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Array {
    /// In columns and rows, each so far from the one before.
    Grid {
        /// How many there are side by side.
        columns: usize,
        /// How many there are one below the other.
        rows: usize,
        /// How far a column and a row are from the next.
        pitch: Point,
    },
    /// Around a point.
    Circle {
        /// The point.
        center: Point,
        /// How many there are, the first one included.
        count: usize,
        /// How far each is from the one before, counter-clockwise in
        /// millidegrees. `None` spreads them evenly over the full circle.
        step: Option<u32>,
        /// Whether they turn along, so that all look the same from the middle.
        turns: bool,
    },
}

/// How one of the things that are repeated lies, compared with the first one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shift {
    /// It is so far away.
    Move(Point),
    /// It is turned about a point, counter-clockwise in millidegrees.
    Turn(Point, u32),
}

impl Array {
    /// How many there are, the first one included.
    pub fn count(&self) -> usize {
        match *self {
            Array::Grid { columns, rows, .. } => columns.saturating_mul(rows),
            Array::Circle { count, .. } => count,
        }
    }

    /// How each of them lies, row by row or counter-clockwise, beginning with
    /// the first one, whose middle is at `at`.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Array, Point, Shift};
    ///
    /// let array = Array::Grid {
    ///     columns: 2,
    ///     rows: 1,
    ///     pitch: Point { x: 100, y: 0 },
    /// };
    /// let shifts: Vec<Shift> = array.shifts(Point::default()).collect();
    /// let moves = [0, 100].map(|x| Shift::Move(Point { x, y: 0 }));
    /// assert_eq!(shifts, moves);
    /// ```
    pub fn shifts(&self, at: Point) -> impl Iterator<Item = Shift> + use<> {
        let array = *self;
        (0..array.count()).map(move |number| match array {
            Array::Grid { columns, pitch, .. } => {
                let times = |pitch: i64, times: usize| {
                    pitch.saturating_mul(i64::try_from(times).unwrap_or(i64::MAX))
                };
                Shift::Move(Point {
                    x: times(pitch.x, number % columns),
                    y: times(pitch.y, number / columns),
                })
            }
            Array::Circle {
                center,
                count,
                step,
                turns,
            } => {
                let (number, count) = (number as u128, count as u128);
                let turn = match step {
                    Some(step) => number * u128::from(step) % u128::from(FULL_TURN),
                    // Each is as near as it can be, so that no error adds up.
                    None => (number * u128::from(FULL_TURN) + count / 2) / count,
                };
                let turn = turn as u32;
                if turns {
                    return Shift::Turn(center, turn);
                }
                let from = |a: i64, b: i64| a.saturating_sub(b);
                let there = beside(center, turn, from(at.x, center.x), from(at.y, center.y));
                Shift::Move(Point {
                    x: from(there.x, at.x),
                    y: from(there.y, at.y),
                })
            }
        })
    }
}

impl Shift {
    /// Where a point is in the one that lies so.
    pub fn point(self, point: Point) -> Point {
        match self {
            Shift::Move(by) => Point {
                x: point.x.saturating_add(by.x),
                y: point.y.saturating_add(by.y),
            },
            Shift::Turn(center, turn) => {
                let x = point.x.saturating_sub(center.x);
                beside(center, turn, x, point.y.saturating_sub(center.y))
            }
        }
    }

    /// How far it is turned, in millidegrees.
    pub fn turn(self) -> u32 {
        match self {
            Shift::Move(_) => 0,
            Shift::Turn(_, turn) => turn,
        }
    }
}
