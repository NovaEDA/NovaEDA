//! Putting a Nova design together from what an importer finds.

pub(super) mod board;
pub(super) mod page;
pub(super) mod schematic;

use std::collections::HashSet;

use nova_core::{Corner, Id, Point, Shape};

use super::curves::Spot;

/// A position in millimeters, where `y` grows downward as in Nova.
pub(super) fn point((x, y): Spot) -> Point {
    Point {
        x: length(x),
        y: length(y),
    }
}

/// Millimeters in nanometers.
pub(super) fn length(millimeters: f64) -> i64 {
    (millimeters * 1e6).round() as i64
}

/// A number of degrees in millidegrees below a full turn.
pub(super) fn millidegrees(degrees: f64) -> u32 {
    ((degrees * 1000.0).round() as i64).rem_euclid(360_000) as u32
}

/// Hands out IDs, each once.
#[derive(Debug, Default)]
pub(super) struct Ids(HashSet<Id>);

impl Ids {
    /// The ID the file gives, or a new one if it gives none or it is taken.
    pub(super) fn take(&mut self, wanted: Option<&str>) -> Id {
        let wanted = wanted.and_then(|text| Id::parse_str(text).ok());
        match wanted.filter(|id| self.0.insert(*id)) {
            Some(id) => id,
            None => {
                let id = Id::new_v4();
                self.0.insert(id);
                id
            }
        }
    }
}

/// What cannot be taken over, and why.
pub(super) type Loss = (&'static str, &'static str);

pub(super) const VIA: Loss = ("via", "a Nova board has no vias yet");
pub(super) const ZONE: Loss = ("zone", "a Nova board has no copper areas yet");
pub(super) const INNER_TRACK: Loss = (
    "track",
    "on inner layers, which a Nova board does not have yet",
);
pub(super) const HOLE: Loss = ("hole", "a Nova footprint has only the holes of its pins");
pub(super) const BOARD_TEXT: Loss = ("text", "a Nova board has none");
pub(super) const BOARD_DRAWING: Loss = ("drawing", "a Nova board has only its outline");
pub(super) const SHEET_TEXT: Loss = ("text", "a Nova schematic has only parts and nets");
pub(super) const SHEET_DRAWING: Loss = ("drawing", "a Nova schematic has only parts and nets");

/// Said if a part has a mark that it is not to be fitted.
pub(super) const NOT_FITTED: &str =
    "some parts are marked as not to be fitted; Nova has no such mark";

/// How many bytes may still be copied from one place of a file to many.
///
/// Every use of a symbol takes a copy of it, and every label one of the name
/// of its net. Without a limit a small file could fill the memory that way.
#[derive(Debug)]
pub(super) struct Room(usize);

impl Default for Room {
    fn default() -> Self {
        Room(100_000_000)
    }
}

impl Room {
    /// Takes room for `count` things of `size` bytes each. If there is too
    /// little left, the error says so.
    pub(super) fn take(&mut self, count: usize, size: usize) -> Result<(), &'static str> {
        let left = (count.checked_mul(size)).and_then(|bytes| self.0.checked_sub(bytes));
        self.0 = left.ok_or("the design is too large, as it uses the same things too often")?;
        Ok(())
    }

    pub(super) fn take_shapes(&mut self, shapes: &[Shape]) -> Result<(), &'static str> {
        self.take(shapes.len(), size_of::<Shape>())?;
        for shape in shapes {
            match shape {
                Shape::Pin(pin) => {
                    self.take_texts([&pin.number, pin.name.as_deref().unwrap_or_default()])?;
                }
                Shape::Text(text) => self.take_texts([text.text.as_str()])?,
                Shape::Polygon { contour, .. } => {
                    self.take(contour.corners.len(), size_of::<Corner>())?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub(super) fn take_texts<'t>(
        &mut self,
        texts: impl IntoIterator<Item = &'t str>,
    ) -> Result<(), &'static str> {
        (texts.into_iter()).try_for_each(|text| self.take(1, size_of::<String>() + text.len()))
    }
}

/// What the user is to know about the import.
#[derive(Debug, Default)]
pub(super) struct Notes {
    /// What was left out, why, and how often.
    counted: Vec<(&'static str, &'static str, usize)>,
    said: Vec<String>,
}

impl Notes {
    /// Counts something that has no place in a Nova design.
    pub(super) fn left_out(&mut self, (what, why): Loss) {
        match (self.counted.iter_mut()).find(|(w, y, _)| (*w, *y) == (what, why)) {
            Some((_, _, count)) => *count += 1,
            None => self.counted.push((what, why, 1)),
        }
    }

    pub(super) fn say(&mut self, note: impl Into<String>) {
        let note = note.into();
        if !self.said.contains(&note) {
            self.said.push(note);
        }
    }

    pub(super) fn finish(self) -> Vec<String> {
        let counted = self.counted.into_iter().map(|(what, why, count)| {
            let s = if count == 1 { "" } else { "s" };
            format!("left out {count} {what}{s}: {why}")
        });
        counted.chain(self.said).collect()
    }
}

/// The name, or the name with a number that makes it new.
pub(super) fn unused(names: &mut HashSet<String>, name: &str) -> String {
    let name = if name.is_empty() { "unnamed" } else { name };
    let mut candidate = name.to_string();
    let mut number = 1;
    while !names.insert(candidate.clone()) {
        number += 1;
        candidate = format!("{name}_{number}");
    }
    candidate
}

/// Text on one line, without characters that no file holds.
pub(super) fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// The number of a pin or a land, which a Nova file has without quotes.
pub(super) fn clean_number(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '(' | ')' | '"' => '_',
            _ if c.is_whitespace() || c.is_control() => '_',
            _ => c,
        })
        .collect()
}
