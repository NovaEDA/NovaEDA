//! The forms that Gerber files define themselves, out of simple ones whose
//! sizes can be worked out from others.

use std::collections::HashMap;

use nova_core::{Point, beside};

use super::length;
use crate::shape::Clip;
use crate::{Blob, Island};

/// How far sums can be inside of each other.
const DEEPEST: usize = 50;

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
    pub(super) fn new(pieces: Pieces) -> Self {
        if pieces.iter().all(|(is_there, _)| *is_there) {
            let blobs = pieces.into_iter().map(|(_, blob)| blob).collect();
            let islands = Vec::new();
            return Stamp { blobs, islands };
        }
        let mut islands: Vec<Island> = Vec::new();
        for same in pieces.chunk_by(|a, b| a.0 == b.0) {
            let mut clip = Clip::default();
            for line in islands.iter().flat_map(Island::lines) {
                clip.add(0, line);
            }
            for (_, blob) in same {
                for line in blob.outlines(1_000.0, false) {
                    clip.add_around(1, &line);
                }
            }
            let is_there = same[0].0;
            islands = clip.islands(|counts| match is_there {
                true => counts[0] != 0 || counts[1] != 0,
                false => counts[0] != 0 && counts[1] == 0,
            });
        }
        let blobs = Vec::new();
        Stamp { blobs, islands }
    }
}

/// Makes the pieces of a macro with these sizes. `unit` is how many nanometers
/// one has. The error is the statement that makes no sense.
pub(super) fn stamp(own: &Macro, sizes: &[f64], unit: f64) -> Result<Pieces, String> {
    let mut known: HashMap<usize, f64> = (sizes.iter().enumerate())
        .map(|(at, size)| (at + 1, *size))
        .collect();
    let mut pieces = Vec::new();
    for statement in own {
        // Those that begin with a zero are for people.
        if statement.is_empty() || statement.starts_with('0') {
            continue;
        }
        let wrong = || statement.clone();
        if let Some((name, sum)) = statement.split_once('=') {
            let name = name.trim().strip_prefix('$');
            let name = name.and_then(|name| name.parse().ok()).ok_or_else(wrong)?;
            let value = value(sum, &known).ok_or_else(wrong)?;
            known.insert(name, value);
            continue;
        }
        let values = statement.split(',').map(|part| value(part, &known));
        let values: Vec<f64> = values.collect::<Option<_>>().ok_or_else(wrong)?;
        primitive(&values, unit, &mut pieces).ok_or_else(wrong)?;
    }
    Ok(pieces)
}

fn primitive(values: &[f64], unit: f64, pieces: &mut Pieces) -> Option<()> {
    let (code, values) = values.split_first()?;
    let of = |at: usize| values.get(at).copied();
    let or_none = |at: usize| of(at).unwrap_or(0.0);
    let nm = |value: f64| length(value * unit);
    // A place in the file, where `y` grows upward, after a turn.
    let place = |x: f64, y: f64, turn: f64| {
        let turn = (turn.rem_euclid(360.0) * 1000.0).round() as u32;
        Some(beside(Point::default(), turn, nm(x)?, nm(-y)?))
    };
    let polygon = |corners: &[(f64, f64)], turn: f64| {
        let corners = corners.iter().map(|(x, y)| place(*x, *y, turn));
        Some(Blob::polygon(corners.collect::<Option<_>>()?))
    };
    let around = |x: f64, y: f64, width: f64, height: f64| {
        let (w, h) = (width / 2.0, height / 2.0);
        [
            (x - w, y - h),
            (x + w, y - h),
            (x + w, y + h),
            (x - w, y + h),
        ]
    };
    let is_there = of(0)? != 0.0;
    match *code as i64 {
        1 => {
            let at = place(of(2)?, of(3)?, or_none(4))?;
            pieces.push((is_there, Blob::dot(at, nm(of(1)? / 2.0)?)));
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
                pieces.push((is_there, polygon(&corners, or_none(6))?));
            }
        }
        21 => {
            let corners = around(of(3)?, of(4)?, of(1)?, of(2)?);
            pieces.push((is_there, polygon(&corners, or_none(5))?));
        }
        22 => {
            let (width, height) = (of(1)?, of(2)?);
            let middle = (of(3)? + width / 2.0, of(4)? + height / 2.0);
            let corners = around(middle.0, middle.1, width, height);
            pieces.push((is_there, polygon(&corners, or_none(5))?));
        }
        4 => {
            // The first corner comes again at the end, and then the turn.
            let count = of(1)? as usize;
            let end = count.checked_add(1)?.checked_mul(2)?.checked_add(2)?;
            let places = values.get(2..end)?;
            let corners: Vec<(f64, f64)> = places.chunks(2).map(|at| (at[0], at[1])).collect();
            pieces.push((is_there, polygon(corners.get(..count)?, or_none(end))?));
        }
        5 => {
            let count = of(1)? as usize;
            if !(3..=12).contains(&count) {
                return None;
            }
            let corners = regular(count, of(2)?, of(3)?, of(4)?, 0.0);
            pieces.push((is_there, polygon(&corners, or_none(5))?));
        }
        6 => {
            let (x, y, turn) = (of(0)?, of(1)?, or_none(8));
            let (mut wide, ring, gap) = (of(2)?, of(3)?, of(4)?);
            let at = place(x, y, turn)?;
            for _ in 0..(of(5)? as usize).min(100) {
                if wide <= 0.0 {
                    break;
                }
                pieces.push((true, Blob::dot(at, nm(wide / 2.0)?)));
                let inner = wide - 2.0 * ring;
                if inner <= 0.0 {
                    break;
                }
                pieces.push((false, Blob::dot(at, nm(inner / 2.0)?)));
                wide = inner - 2.0 * gap;
            }
            let (thin, long) = (of(6)?, of(7)?);
            for (width, height) in [(long, thin), (thin, long)] {
                if thin > 0.0 {
                    pieces.push((true, polygon(&around(x, y, width, height), turn)?));
                }
            }
        }
        7 => {
            let (x, y, turn) = (of(0)?, of(1)?, or_none(5));
            let (outer, inner, gap) = (of(2)?, of(3)?, of(4)?);
            let at = place(x, y, turn)?;
            // By itself, as what is taken away must not take from others.
            let mut own = vec![
                (true, Blob::dot(at, nm(outer / 2.0)?)),
                (false, Blob::dot(at, nm(inner / 2.0)?)),
            ];
            for (width, height) in [(outer, gap), (gap, outer)] {
                own.push((false, polygon(&around(x, y, width, height), turn)?));
            }
            for island in Stamp::new(own).islands {
                pieces.push((true, Blob::polygon(super::super::one_line(&island))));
            }
        }
        _ => return None,
    }
    Some(())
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
