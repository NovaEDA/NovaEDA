//! Filling a zone with lines that go across one another.
//!
//! The copper is poured all over first, and then openings are cut into it. They
//! stay as far from its edge as a line is wide, so that there is a line all
//! around it.

use std::collections::HashSet;

use nova_core::{Area, Hatch, Point};

use crate::Blob;
use crate::shape::{Clip, Island, grow, touches};

/// Copper with more openings than that is filled all over, and so is copper for
/// which more of them would have to be compared with what is connected to it.
const MOST: i128 = 1_000_000;

/// An opening of less than this part of a whole one is not made.
const LEAST: f64 = 0.15;

/// The openings between lines, in rows and columns that are turned around the
/// origin of the board, so that zones beside each other have the same.
struct Openings {
    /// From one opening to the next.
    pitch: f64,
    /// The side of an opening.
    gap: f64,
    sin: f64,
    cos: f64,
}

/// Cuts the openings of a hatch into copper. None is made over a part of any of
/// `solid`, which are what is to be connected to the copper well. `error` is how
/// far straight pieces may be from curves.
pub(super) fn hatched(
    islands: Vec<Island>,
    hatch: &Hatch,
    solid: &[Blob],
    error: f64,
) -> Vec<Island> {
    let points = islands.iter().flat_map(|island| &island.outline).copied();
    let Some(area) = Area::around(points).filter(|_| hatch.gap > 0) else {
        return islands;
    };
    let openings = Openings::new(hatch);
    let [columns, rows] = openings.over(&area);
    if count(columns, rows) > MOST {
        return islands;
    }
    let mut covered = HashSet::new();
    let mut left = MOST;
    for blob in solid.iter().filter(|blob| touches(&blob.area(), &area)) {
        let own = openings.over(&blob.area());
        // It can be far larger than the copper.
        let [columns, rows] = [common(columns, own[0]), common(rows, own[1])];
        left -= count(columns, rows);
        if left < 0 {
            return islands;
        }
        for place in places(columns, rows) {
            let is_open = || {
                let opening = Blob::polygon(openings.at(place));
                opening.gap(blob).width > 0.0
            };
            if !covered.contains(&place) && !is_open() {
                covered.insert(place);
            }
        }
    }
    let mut clip = Clip::default();
    let lines = islands.iter().flat_map(Island::lines);
    let inside = grow(lines, -(hatch.width.max(1) as f64), error);
    inside.iter().for_each(|line| clip.add(COPPER, line));
    for place in places(columns, rows).filter(|place| !covered.contains(place)) {
        let opening = openings.at(place);
        let around = Area::around(opening.iter().copied());
        if around.is_some_and(|around| touches(&around, &area)) {
            clip.add_around(OPEN, &opening);
        }
    }
    let least = LEAST * openings.gap * openings.gap;
    let open = clip.islands(|counts| counts[COPPER] > 0 && counts[OPEN] > 0);

    let mut clip = Clip::default();
    let lines = islands.iter().flat_map(Island::lines);
    lines.for_each(|line| clip.add(COPPER, line));
    let open = open.iter().filter(|opening| opening.size() >= least);
    let lines = open.flat_map(Island::lines);
    lines.for_each(|line| clip.add(OPEN, line));
    clip.islands(|counts| counts[COPPER] > 0 && counts[OPEN] == 0)
}

/// The groups that lines are added to: the copper, and the openings in it.
const COPPER: usize = 0;
const OPEN: usize = 1;

/// How many openings are in these columns and rows.
fn count(columns: (i64, i64), rows: (i64, i64)) -> i128 {
    let [columns, rows] = [columns, rows].map(|(from, to)| {
        let count = i128::from(to) - i128::from(from) + 1;
        count.max(0)
    });
    columns.saturating_mul(rows)
}

/// Those that are in both ranges. There are none if the end is before the
/// beginning.
fn common(one: (i64, i64), other: (i64, i64)) -> (i64, i64) {
    (one.0.max(other.0), one.1.min(other.1))
}

fn places(columns: (i64, i64), rows: (i64, i64)) -> impl Iterator<Item = (i64, i64)> {
    (rows.0..=rows.1).flat_map(move |row| (columns.0..=columns.1).map(move |column| (column, row)))
}

impl Openings {
    fn new(hatch: &Hatch) -> Self {
        let (sin, cos) = (f64::from(hatch.turn) / 1000.0).to_radians().sin_cos();
        Openings {
            pitch: hatch.width.max(1) as f64 + hatch.gap as f64,
            gap: hatch.gap as f64,
            sin,
            cos,
        }
    }

    /// The first and the last column and row of those that can be over an area.
    fn over(&self, area: &Area) -> [(i64, i64); 2] {
        let corners = [
            (area.from.x, area.from.y),
            (area.to.x, area.from.y),
            (area.to.x, area.to.y),
            (area.from.x, area.to.y),
        ];
        // Turned back, as `y` goes down.
        let turned = corners.map(|(x, y)| {
            let (x, y) = (x as f64, y as f64);
            [x * self.cos - y * self.sin, x * self.sin + y * self.cos]
        });
        [0, 1].map(|way| {
            let along = turned.map(|corner| corner[way] / self.pitch);
            let first = along.into_iter().fold(f64::INFINITY, f64::min);
            let last = along.into_iter().fold(f64::NEG_INFINITY, f64::max);
            ((first.floor() - 1.0) as i64, last.ceil() as i64)
        })
    }

    /// The corners of the opening in a column and a row.
    fn at(&self, (column, row): (i64, i64)) -> Vec<Point> {
        let line = (self.pitch - self.gap) / 2.0;
        let from = [column, row].map(|place| place as f64 * self.pitch + line);
        let corners = [
            (0.0, 0.0),
            (self.gap, 0.0),
            (self.gap, self.gap),
            (0.0, self.gap),
        ];
        let corners = corners.map(|(x, y)| {
            let (x, y) = (from[0] + x, from[1] + y);
            Point {
                x: (x * self.cos + y * self.sin).round() as i64,
                y: (y * self.cos - x * self.sin).round() as i64,
            }
        });
        corners.to_vec()
    }
}
