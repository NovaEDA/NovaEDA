//! The forms that Gerber files define themselves, out of simple ones whose
//! sizes can be worked out from others.

use std::collections::HashMap;

use nova_core::{Point, beside};

use super::{Allowance, TOO_MUCH, length, together};
use crate::{Blob, Island};

/// How far sums can be inside of each other.
const DEEPEST: usize = 50;

/// The most pieces that one form may be made of.
const MOST_PIECES: usize = 10_000;

/// The statements that define a form.
pub(super) type Macro = Vec<String>;

/// Simple forms, each with whether it is there and not taken away.
pub(super) type Pieces = Vec<(bool, Blob)>;

/// What a form is made of: pieces that are there, or if there are holes the
/// areas that are left.
#[derive(Debug, Clone, Default)]
pub(super) struct Stamp {
    pub(super) blobs: Vec<Blob>,
    pub(super) islands: Vec<Island>,
}

impl Stamp {
    /// Puts together pieces, of which some are taken away from those before.
    pub(super) fn new(pieces: Pieces, allowance: &Allowance) -> Result<Self, String> {
        if pieces.iter().all(|(is_there, _)| *is_there) {
            let blobs = pieces.into_iter().map(|(_, blob)| blob).collect();
            let islands = Vec::new();
            return Ok(Stamp { blobs, islands });
        }
        let lines = |(is_there, blob): (bool, Blob)| (is_there, blob.outlines(1_000.0, false));
        let islands = together(pieces.into_iter().map(lines), allowance).ok_or(TOO_MUCH)?;
        let blobs = Vec::new();
        Ok(Stamp { blobs, islands })
    }
}

/// Makes the pieces of a macro with these sizes. `unit` is how many nanometers
/// one has. The error says which statement is wrong.
pub(super) fn stamp(
    own: &Macro,
    sizes: &[f64],
    unit: f64,
    allowance: &Allowance,
) -> Result<Pieces, String> {
    let mut known: HashMap<usize, f64> = (sizes.iter().enumerate())
        .map(|(at, size)| (at + 1, *size))
        .collect();
    let mut pieces = Vec::new();
    for statement in own {
        // Those that begin with a zero are for people.
        if statement.is_empty() || statement.starts_with('0') {
            continue;
        }
        if pieces.len() > MOST_PIECES {
            return Err(TOO_MUCH.to_string());
        }
        let wrong = || match allowance.is_spent() {
            true => TOO_MUCH.to_string(),
            false => format!("{statement} makes no sense"),
        };
        if let Some((name, sum)) = statement.split_once('=') {
            let name = name.trim().strip_prefix('$');
            let name = name.and_then(|name| name.parse().ok()).ok_or_else(wrong)?;
            let value = value(sum, &known).ok_or_else(wrong)?;
            known.insert(name, value);
            continue;
        }
        let values = statement.split(',').map(|part| value(part, &known));
        let values: Vec<f64> = values.collect::<Option<_>>().ok_or_else(wrong)?;
        primitive(&values, unit, &mut pieces, allowance).ok_or_else(wrong)?;
    }
    Ok(pieces)
}

fn primitive(values: &[f64], unit: f64, pieces: &mut Pieces, allowance: &Allowance) -> Option<()> {
    let (code, values) = values.split_first()?;
    let own = Primitive { values, unit };
    let (of, or_none) = (|at| own.of(at), |at| own.or_none(at));
    let is_there = of(0)? != 0.0;
    match *code as i64 {
        1 => {
            let at = own.place(of(2)?, of(3)?, or_none(4))?;
            pieces.push((is_there, own.dot(at, of(1)?)?));
        }
        2 | 20 => {
            let (width, x, y) = (of(1)?, of(2)?, of(3)?);
            let (dx, dy) = (of(4)? - x, of(5)? - y);
            let long = dx.hypot(dy);
            if long > 0.0 {
                let (ax, ay) = (dy / long * width / 2.0, -dx / long * width / 2.0);
                let (tx, ty) = (x + dx, y + dy);
                let corners = [
                    (x + ax, y + ay),
                    (tx + ax, ty + ay),
                    (tx - ax, ty - ay),
                    (x - ax, y - ay),
                ];
                pieces.push((is_there, own.polygon(&corners, or_none(6))?));
            }
        }
        21 => {
            let corners = around(of(3)?, of(4)?, of(1)?, of(2)?);
            pieces.push((is_there, own.polygon(&corners, or_none(5))?));
        }
        22 => {
            let (width, height) = (of(1)?, of(2)?);
            let middle = (of(3)? + width / 2.0, of(4)? + height / 2.0);
            let corners = around(middle.0, middle.1, width, height);
            pieces.push((is_there, own.polygon(&corners, or_none(5))?));
        }
        4 => {
            // The first corner comes again at the end, and then the turn.
            let count = of(1)? as usize;
            let end = count.checked_add(1)?.checked_mul(2)?.checked_add(2)?;
            let places = values.get(2..end)?;
            let corners: Vec<(f64, f64)> = places.chunks(2).map(|at| (at[0], at[1])).collect();
            let corners = corners.get(..count)?;
            pieces.push((is_there, own.polygon(corners, or_none(end))?));
        }
        5 => {
            let count = of(1)? as usize;
            if !(3..=12).contains(&count) {
                return None;
            }
            let corners = regular(count, of(2)?, of(3)?, of(4)?, 0.0);
            pieces.push((is_there, own.polygon(&corners, or_none(5))?));
        }
        6 => own.rings(pieces)?,
        7 => own.thermal(pieces, allowance)?,
        _ => return None,
    }
    Some(())
}

/// The corners of a rectangle around a point.
fn around(x: f64, y: f64, width: f64, height: f64) -> [(f64, f64); 4] {
    let (w, h) = (width / 2.0, height / 2.0);
    [
        (x - w, y - h),
        (x + w, y - h),
        (x + w, y + h),
        (x - w, y + h),
    ]
}

/// The numbers of a simple form, of which each kind has its own.
struct Primitive<'v> {
    values: &'v [f64],
    /// How many nanometers one of them is.
    unit: f64,
}

impl Primitive<'_> {
    fn of(&self, at: usize) -> Option<f64> {
        self.values.get(at).copied()
    }

    fn or_none(&self, at: usize) -> f64 {
        self.of(at).unwrap_or(0.0)
    }

    fn nm(&self, value: f64) -> Option<i64> {
        length(value * self.unit)
    }

    /// A place in the file, where `y` grows upward, after a turn.
    fn place(&self, x: f64, y: f64, turn: f64) -> Option<Point> {
        let turn = (turn.rem_euclid(360.0) * 1000.0).round() as u32;
        Some(beside(Point::default(), turn, self.nm(x)?, self.nm(-y)?))
    }

    fn dot(&self, at: Point, width: f64) -> Option<Blob> {
        Some(Blob::dot(at, self.nm(width / 2.0)?))
    }

    fn polygon(&self, corners: &[(f64, f64)], turn: f64) -> Option<Blob> {
        let corners = corners.iter().map(|(x, y)| self.place(*x, *y, turn));
        Some(Blob::polygon(corners.collect::<Option<_>>()?))
    }

    /// Rings inside of each other with a cross.
    fn rings(&self, pieces: &mut Pieces) -> Option<()> {
        let of = |at| self.of(at);
        let (x, y, turn) = (of(0)?, of(1)?, self.or_none(8));
        let (mut wide, ring, gap) = (of(2)?, of(3)?, of(4)?);
        let at = self.place(x, y, turn)?;
        for _ in 0..(of(5)? as usize).min(100) {
            if wide <= 0.0 {
                break;
            }
            pieces.push((true, self.dot(at, wide)?));
            let inner = wide - 2.0 * ring;
            if inner <= 0.0 {
                break;
            }
            pieces.push((false, self.dot(at, inner)?));
            wide = inner - 2.0 * gap;
        }
        let (thin, long) = (of(6)?, of(7)?);
        for (width, height) in [(long, thin), (thin, long)] {
            if thin > 0.0 {
                let corners = around(x, y, width, height);
                pieces.push((true, self.polygon(&corners, turn)?));
            }
        }
        Some(())
    }

    /// A ring with four gaps.
    fn thermal(&self, pieces: &mut Pieces, allowance: &Allowance) -> Option<()> {
        let of = |at| self.of(at);
        let (x, y, turn) = (of(0)?, of(1)?, self.or_none(5));
        let (outer, inner, gap) = (of(2)?, of(3)?, of(4)?);
        let at = self.place(x, y, turn)?;
        // By itself, as what is taken away must not take from others.
        let mut own = vec![(true, self.dot(at, outer)?), (false, self.dot(at, inner)?)];
        for (width, height) in [(outer, gap), (gap, outer)] {
            let corners = around(x, y, width, height);
            own.push((false, self.polygon(&corners, turn)?));
        }
        for island in Stamp::new(own, allowance).ok()?.islands {
            pieces.push((true, Blob::polygon(super::super::one_line(&island))));
        }
        Some(())
    }
}

/// The corners of a polygon whose sides are all alike.
pub(super) fn regular(count: usize, x: f64, y: f64, width: f64, turn: f64) -> Vec<(f64, f64)> {
    let corner = |at: usize| {
        let angle = turn.to_radians() + std::f64::consts::TAU * at as f64 / count as f64;
        (x + width / 2.0 * angle.cos(), y + width / 2.0 * angle.sin())
    };
    (0..count).map(corner).collect()
}

/// Works out a sum such as `$1x0.5+(2-$3)/2`.
fn value(sum: &str, known: &HashMap<usize, f64>) -> Option<f64> {
    let letters = sum.chars().filter(|letter| !letter.is_whitespace());
    let mut reader = Sum {
        letters: letters.collect(),
        at: 0,
        known,
    };
    let value = reader.sum(0)?;
    (reader.at == reader.letters.len() && value.is_finite()).then_some(value)
}

struct Sum<'k> {
    letters: Vec<char>,
    at: usize,
    known: &'k HashMap<usize, f64>,
}

impl Sum<'_> {
    fn next_is(&mut self, any: &[char]) -> Option<char> {
        let letter = *self.letters.get(self.at)?;
        any.contains(&letter).then(|| {
            self.at += 1;
            letter
        })
    }

    fn sum(&mut self, depth: usize) -> Option<f64> {
        let mut value = self.product(depth)?;
        while let Some(sign) = self.next_is(&['+', '-']) {
            let other = self.product(depth)?;
            value += if sign == '+' { other } else { -other };
        }
        Some(value)
    }

    fn product(&mut self, depth: usize) -> Option<f64> {
        let mut value = self.single(depth)?;
        while let Some(sign) = self.next_is(&['x', 'X', '/']) {
            let other = self.single(depth)?;
            value = if sign == '/' {
                value / other
            } else {
                value * other
            };
        }
        Some(value)
    }

    fn single(&mut self, depth: usize) -> Option<f64> {
        if depth > DEEPEST {
            return None;
        }
        if let Some(sign) = self.next_is(&['+', '-']) {
            let value = self.single(depth + 1)?;
            return Some(if sign == '-' { -value } else { value });
        }
        if self.next_is(&['(']).is_some() {
            let value = self.sum(depth + 1)?;
            return self.next_is(&[')']).map(|_| value);
        }
        let is_variable = self.next_is(&['$']).is_some();
        let start = self.at;
        let is_digit = |letter: &char| letter.is_ascii_digit() || (!is_variable && *letter == '.');
        while self.letters.get(self.at).is_some_and(is_digit) {
            self.at += 1;
        }
        let digits: String = self.letters[start..self.at].iter().collect();
        match is_variable {
            // One that has no value is nothing.
            true => Some(*self.known.get(&digits.parse().ok()?).unwrap_or(&0.0)),
            false => digits.parse().ok(),
        }
    }
}
