//! Putting a Nova board and its footprints together.

use std::collections::{HashMap, HashSet};

use nova_core::{Area, Board, Footprint, Id, Ink, Project, Side, Track};

use super::{Ids, Notes, clean, point, unused};
use crate::import::curves::Spot;

/// The footprints that are used, each once.
#[derive(Default)]
pub(crate) struct Footprints {
    all: Vec<Footprint>,
    /// Where those of one name in the other program are, such as
    /// `Resistor_SMD:R_0603`.
    known: HashMap<String, Vec<usize>>,
    names: HashSet<String>,
}

impl Footprints {
    /// The Nova name of the first footprint that the other program calls
    /// `full_name`.
    pub(crate) fn name_of(&self, full_name: &str) -> Option<&str> {
        let index = *self.known.get(full_name)?.first()?;
        Some(&self.all[index].name)
    }

    /// Adds a footprint, unless the same is there. Returns its name, which is
    /// the one it has or, if a different one has that, a numbered one.
    pub(crate) fn add(&mut self, full_name: &str, mut footprint: Footprint) -> String {
        let name = clean(&footprint.name).replace('/', "_");
        let known = self.known.entry(full_name.to_string()).or_default();
        for &index in known.iter() {
            footprint.name.clone_from(&self.all[index].name);
            if footprint == self.all[index] {
                return footprint.name;
            }
        }
        footprint.name = unused(&mut self.names, &name);
        known.push(self.all.len());
        self.all.push(footprint.clone());
        footprint.name
    }

    /// All of them by name, as they are when the design is opened again.
    pub(crate) fn finish(mut self) -> Vec<Footprint> {
        self.all.sort_by(|a, b| a.name.cmp(&b.name));
        self.all
    }
}

/// The rectangle around the lines at the edge of the board.
pub(crate) fn outline(edges: &[Vec<Spot>], notes: &mut Notes) -> Option<Area> {
    let corners = bounds(edges.iter().flatten())?;
    if !is_rectangle(edges, corners) {
        notes.say("the outline of the board is not a rectangle; the rectangle around it is taken");
    }
    Some(area(corners))
}

fn area((low, high): (Spot, Spot)) -> Area {
    Area {
        from: point(low),
        to: point(high),
    }
}

/// The area around the spots.
pub(crate) fn area_around(spots: &[Spot]) -> Option<Area> {
    bounds(spots).map(area)
}

fn bounds<'a>(spots: impl IntoIterator<Item = &'a Spot>) -> Option<(Spot, Spot)> {
    spots.into_iter().fold(None, |bounds, &(x, y)| {
        let (low, high) = bounds.unwrap_or(((x, y), (x, y)));
        Some(((low.0.min(x), low.1.min(y)), (high.0.max(x), high.1.max(y))))
    })
}

/// Whether every line runs along the edge of the area.
fn is_rectangle(edges: &[Vec<Spot>], (low, high): (Spot, Spot)) -> bool {
    let is = |a: f64, b: f64| (a - b).abs() < 1e-6;
    (edges.iter().flat_map(|spots| spots.windows(2))).all(|ends| {
        let ((x1, y1), (x2, y2)) = (ends[0], ends[1]);
        (is(x1, x2) && (is(x1, low.0) || is(x1, high.0)))
            || (is(y1, y2) && (is(y1, low.1) || is(y1, high.1)))
    })
}

/// Adds a line of copper over the spots. The first piece gets the ID `wanted`.
pub(crate) fn add_tracks(
    board: &mut Board,
    ids: &mut Ids,
    spots: &[Spot],
    width: i64,
    side: Side,
    mut wanted: Option<&str>,
) {
    for ends in spots.windows(2) {
        let (from, to) = (point(ends[0]), point(ends[1]));
        if from != to {
            let track = Track {
                from,
                to,
                width,
                side,
            };
            board.tracks.insert(ids.take(wanted.take()), track);
        }
    }
}

/// Adds a printed line over the spots.
pub(crate) fn add_ink(ink: &mut Vec<Ink>, spots: &[Spot], width: i64) {
    /// The width of a line that the file gives none.
    const LINE: i64 = 120_000;
    let width = if width > 0 { width } else { LINE };
    for ends in spots.windows(2) {
        let (from, to) = (point(ends[0]), point(ends[1]));
        if from != to {
            ink.push(Ink { from, to, width });
        }
    }
}

/// The size of a land that is turned by a number of millidegrees.
pub(crate) fn turned((width, height): (f64, f64), turn: u32, notes: &mut Notes) -> (f64, f64) {
    match turn % 180_000 {
        0 => (width, height),
        90_000 => (height, width),
        _ => {
            notes.say("some pads are turned by an odd angle; they are straight in Nova");
            (width, height)
        }
    }
}

/// Gives the parts on the board that have no symbol yet the one with the same
/// reference, if there is just one.
pub(crate) fn link_by_reference(project: &mut Project) {
    let mut references: HashMap<&str, Option<Id>> = HashMap::new();
    for (id, symbol) in &project.schematic.symbols {
        (references.entry(&symbol.reference))
            .and_modify(|found| *found = None)
            .or_insert(Some(*id));
    }
    for part in project.board.parts.values_mut() {
        let found = references.get(part.reference.as_str()).copied().flatten();
        part.symbol = part.symbol.or(found);
    }
}
