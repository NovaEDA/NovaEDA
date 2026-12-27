//! Putting a Nova design together from what an importer finds.

pub(super) mod blocks;
pub(super) mod board;
pub(super) mod page;
pub(super) mod schematic;
pub(super) mod units;

use std::collections::HashSet;

use nova_core::{Corner, Id, Ink, InkShape, Point, Shape, is_field_name};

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
pub(super) struct Ids {
    used: HashSet<Id>,
    /// All of them as they were handed out.
    given: Vec<Id>,
}

impl Ids {
    /// The ID the file gives, or a new one if it gives none or it is taken.
    pub(super) fn take(&mut self, wanted: Option<&str>) -> Id {
        self.take_id(wanted.and_then(|text| Id::parse_str(text).ok()))
    }

    /// The same for an ID that was read before.
    pub(super) fn take_id(&mut self, wanted: Option<Id>) -> Id {
        let id = wanted.filter(|id| !self.used.contains(id));
        let id = id.unwrap_or_else(Id::new_v4);
        self.used.insert(id);
        self.given.push(id);
        id
    }

    /// All that were handed out so far.
    pub(super) fn given(&self) -> &[Id] {
        &self.given
    }
}

/// What cannot be taken over, and why.
pub(super) type Loss = (&'static str, &'static str);

pub(super) const EMPTY_ZONE: Loss = ("zone", "it has no area, or is on no layer of copper");
pub(super) const MASK_DRAWING: Loss = (
    "drawing",
    "on the solder mask, paste or glue, which Nova makes of the lands",
);
pub(super) const PICTURE: Loss = ("picture", "a Nova design has only lines and texts");
pub(super) const FRAME: Loss = ("frame", "Nova draws none around a sheet");
pub(super) const VARIANT_FOOTPRINT: Loss = (
    "footprint of a variant",
    "the board is the same for all variants",
);
pub(super) const ARROW: Loss = ("arrow", "a Nova board has only dimensions");

pub(super) const FLAG: Loss = (
    "power flag",
    "it says that a net has a supply, but its sheet is used several times, each with another net",
);

/// Said if a part of a board without a schematic is not to be fitted.
pub(super) const NOT_FITTED: &str =
    "some parts are marked as not to be fitted, which in Nova only a schematic can say";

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

    /// Takes room for what is drawn, each with `size` bytes more.
    pub(super) fn take_inks(&mut self, inks: &[Ink], size: usize) -> Result<(), &'static str> {
        self.take(inks.len(), size_of::<Ink>() + size)?;
        for ink in inks {
            match &ink.shape {
                InkShape::Text(text) => self.take(1, text.text.len())?,
                InkShape::Polygon { contour, .. } => {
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
#[derive(Debug, Clone, Default)]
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
    /// Up to here every number is tried.
    const FEW: usize = 100;
    let name = if name.is_empty() { "unnamed" } else { name };
    if names.insert(name.to_string()) {
        return name.to_string();
    }
    let is_taken = |number: usize| names.contains(&format!("{name}_{number}"));
    let number = (2..FEW)
        .find(|number| !is_taken(*number))
        .unwrap_or_else(|| {
            // So many are most likely numbered without a gap.
            let (mut taken, mut free) = (FEW - 1, FEW);
            while is_taken(free) {
                (taken, free) = (free, free * 2);
            }
            while free - taken > 1 {
                let middle = taken + (free - taken) / 2;
                match is_taken(middle) {
                    true => taken = middle,
                    false => free = middle,
                }
            }
            free
        });
    let name = format!("{name}_{number}");
    names.insert(name.clone());
    name
}

/// Text on one line, without characters that no file holds.
pub(super) fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// The name for a field of a part that is called so in the file, if it has a
/// name there. Some are taken.
pub(super) fn field_name(name: &str) -> Option<String> {
    let name = clean(name);
    let is_there = !name.trim().is_empty();
    is_there.then(|| match is_field_name(&name) {
        true => name,
        false => format!("{name} (field)"),
    })
}

/// Text on as many lines as it has, without other characters that no file
/// holds.
pub(super) fn clean_lines(text: &str) -> String {
    let lines = text.trim_end().split('\n');
    let lines = lines.map(|line| clean(line.trim_end_matches('\r')));
    lines.collect::<Vec<_>>().join("\n")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_there_once_and_numbers_go_on() {
        let mut names = HashSet::new();
        let given: Vec<String> = (0..500).map(|_| unused(&mut names, "IO")).collect();
        let first = ["IO", "IO_2", "IO_3"].map(String::from);
        assert_eq!(given[..3], first);
        assert_eq!(given[499], "IO_500");
        assert_eq!(names.len(), 500);
        assert_eq!(unused(&mut names, ""), "unnamed");
    }
}
