//! The layers of a board as the formats list them that have all of it in one.

use std::collections::HashMap;
use std::hash::Hash;

use nova_core::{Layer, Side};

use super::stamp::is_nothing;
use super::{Drilling, Fabrication, Form, Sheet, layer_number};
use crate::Bore;

/// How thick the copper is at most. A design does not say it, and this is what
/// nearly all boards have.
const COPPER: i64 = 35_000;

/// A layer of a board, or what is drilled through some of them at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Level {
    /// What there is a picture of.
    Sheet(Sheet),
    /// What is between two layers of copper, by the number of the lower one.
    Gap(usize),
    /// Holes, by their place in [`Fabrication::drillings`], and whether they
    /// are the slots of these.
    Holes(usize, bool),
}

impl Level {
    /// What it is called, in capital letters.
    pub fn name(self, fab: &Fabrication) -> String {
        match self {
            Level::Sheet(sheet) => sheet_name(sheet, fab.layers),
            Level::Gap(number) => gap_name(number),
            Level::Holes(at, is_slot) => holes_name(&fab.drillings[at], is_slot),
        }
    }
}

/// All layers from the front to the back, and then those that are not at one
/// height.
pub(super) fn levels(fab: &Fabrication) -> Vec<Level> {
    let outer = [Sheet::Paste, Sheet::Ink, Sheet::Mask];
    let mut levels: Vec<Level> = outer.map(|of| Level::Sheet(of(Side::Top))).into();
    for number in 0..fab.layers {
        if number > 0 {
            levels.push(Level::Gap(number));
        }
        levels.push(Level::Sheet(Sheet::Copper(copper_layer(
            number, fab.layers,
        ))));
    }
    levels.extend((outer.iter().rev()).map(|of| Level::Sheet(of(Side::Bottom))));
    if fab.pictures.iter().any(|own| own.sheet == Sheet::Edge) {
        levels.push(Level::Sheet(Sheet::Edge));
    }
    for (at, drilling) in fab.drillings.iter().enumerate() {
        let kinds = [false, true].into_iter();
        let kinds = kinds.filter(|is_slot| of_kind(drilling, *is_slot).next().is_some());
        levels.extend(kinds.map(|is_slot| Level::Holes(at, is_slot)));
    }
    levels
}

/// Whether what is above a layer of copper is a finished board of its own.
/// Those next to the outer layers are pressed on, and then it takes turns.
pub(super) fn is_core(number: usize, layers: usize) -> bool {
    layers < 3 || number.is_multiple_of(2)
}

/// How thick the layers of copper are, and what is above each of them but the
/// first. The copper has its usual thickness, and what is between shares the
/// rest. It is only a proposal, as a design says just how thick the board is.
pub(super) fn thicknesses(fab: &Fabrication) -> (i64, Vec<i64>) {
    let whole = fab.project.board.rules.making.thickness;
    let count = fab.layers as i64;
    let gaps = (count - 1).max(1);
    let copper = COPPER.min(whole / (2 * (count + gaps)));
    let rest = whole - copper * count;
    let gaps = (1..count).map(|own| rest * own / gaps - rest * (own - 1) / gaps);
    (copper, gaps.collect())
}

/// The layer of copper at a place counted from the front.
pub(super) fn copper_layer(number: usize, layers: usize) -> Layer {
    match number {
        0 => Layer::Top,
        _ if number + 1 == layers => Layer::Bottom,
        _ => Layer::Inner(number as u8),
    }
}

pub(super) fn sheet_name(sheet: Sheet, layers: usize) -> String {
    let of = |what: &str, side: Side| match side {
        Side::Top => format!("{what}TOP"),
        Side::Bottom => format!("{what}BOTTOM"),
    };
    match sheet {
        Sheet::Copper(layer) => match layer.side() {
            Some(side) => of("", side),
            None => format!("INNER{}", layer_number(layer, layers)),
        },
        Sheet::Mask(side) => of("MASK_", side),
        Sheet::Paste(side) => of("PASTE_", side),
        Sheet::Ink(side) => of("PRINT_", side),
        Sheet::Edge => "OUTLINE".to_string(),
    }
}

pub(super) fn gap_name(number: usize) -> String {
    format!("DIELECTRIC_{number}")
}

pub(super) fn holes_name(drilling: &Drilling, is_slot: bool) -> String {
    let what = if is_slot { "SLOT" } else { "DRILL" };
    let end = if drilling.is_plated { "" } else { "_UNPLATED" };
    format!("{what}_{}-{}{end}", drilling.from + 1, drilling.to + 1)
}

/// The holes that are slots, or those that are round.
pub(super) fn of_kind(drilling: &Drilling, is_slot: bool) -> impl Iterator<Item = &Bore> {
    let bores = drilling.bores.iter();
    bores.filter(move |bore| (diameter(bore).is_none()) == is_slot)
}

/// How wide a round hole is.
pub(super) fn diameter(bore: &Bore) -> Option<i64> {
    let is_round = bore.blob.core.windows(2).all(|ends| ends[0] == ends[1]);
    is_round.then_some(2 * bore.blob.radius)
}

/// Whether there is something of a form to be seen.
pub(super) fn is_there(form: &Form) -> bool {
    match form {
        Form::Flash(blob) => !is_nothing(blob),
        Form::Line { points, .. } => !points.is_empty(),
        Form::Area(island) => island.outline.len() > 2,
        Form::Around { contour, .. } => !contour.corners.is_empty(),
    }
}

/// Things that are listed once and then only named.
pub(super) struct Known<T> {
    numbers: HashMap<T, usize>,
    /// The list.
    pub all: Vec<T>,
}

impl<T: Clone + Eq + Hash> Known<T> {
    pub fn new() -> Self {
        Known {
            numbers: HashMap::new(),
            all: Vec::new(),
        }
    }

    /// The place of a thing in the list.
    pub fn number(&mut self, thing: T) -> usize {
        *self.numbers.entry(thing).or_insert_with_key(|thing| {
            self.all.push(thing.clone());
            self.all.len() - 1
        })
    }
}
