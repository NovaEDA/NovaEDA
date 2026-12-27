//! What differs between two states of a design.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::objects::{Bus, Compared, ErcLevels, Property, UnitOf};
use super::on_board::{Outline, Setup};
use crate::reference::natural_cmp;
use crate::{Board, Id, Schematic, Sheet};

/// What happened to an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// It is only in the new design.
    Added,
    /// It is only in the old design.
    Removed,
    /// It is in both and not the same.
    Changed,
}

/// One object that is not the same in two designs.
///
/// As text it is a line such as `~ symbol R1: value 330 -> 470`.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// What happened to it.
    pub kind: ChangeKind,
    /// The object, or `None` for what has no ID: the outline and the set-up of
    /// the board, variants, simulations, the bill of materials and the
    /// electrical rules.
    pub id: Option<Id>,
    /// What to call it, such as `symbol R1`. A renamed object has its old
    /// name.
    pub name: String,
    /// Its properties that differ. Those of an added object have no old value
    /// and those of a removed one no new value.
    pub properties: Vec<PropertyChange>,
}

/// A property that is not the same in two designs. The values are written as in
/// the files.
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyChange {
    /// What the property is called.
    pub name: &'static str,
    /// What it was, if it had a value.
    pub old: Option<String>,
    /// What it is, if it has a value.
    pub new: Option<String>,
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = match self.kind {
            ChangeKind::Added => '+',
            ChangeKind::Removed => '-',
            ChangeKind::Changed => '~',
        };
        write!(f, "{sign} {}", self.name)?;
        for (index, property) in self.properties.iter().enumerate() {
            f.write_str(if index == 0 { ": " } else { ", " })?;
            let old = property.old.as_deref().unwrap_or("none");
            let new = property.new.as_deref().unwrap_or("none");
            match self.kind {
                ChangeKind::Added => write!(f, "{} {new}", property.name)?,
                ChangeKind::Removed => write!(f, "{} {old}", property.name)?,
                ChangeKind::Changed => write!(f, "{} {old} -> {new}", property.name)?,
            }
        }
        Ok(())
    }
}

/// Finds what differs between two schematics: sheets first, then symbols and
/// their further units, wires, buses, labels, no-connect marks, blocks, drawings, variants,
/// simulations, the bill of materials, the title block and what is said about
/// the electrical rules, each by name.
pub fn diff_schematics(old: &Schematic, new: &Schematic) -> Vec<Change> {
    let sheets = |schematic: &Schematic| -> BTreeMap<Id, Sheet> {
        let sheets = schematic.sheets.iter();
        sheets.map(|sheet| (sheet.id, sheet.clone())).collect()
    };
    let units = |schematic: &Schematic| -> BTreeMap<Id, UnitOf> {
        let units = schematic.units.iter().map(|(id, unit)| {
            let symbol = schematic.symbols.get(&unit.symbol);
            let reference = symbol.map_or_default(|symbol| symbol.reference.clone());
            let unit = unit.clone();
            (*id, UnitOf { unit, reference })
        });
        units.collect()
    };
    let mut changes = Vec::new();
    diff_maps(&sheets(old), &sheets(new), &mut changes);
    diff_maps(&old.symbols, &new.symbols, &mut changes);
    diff_maps(&units(old), &units(new), &mut changes);
    diff_maps(&old.wires, &new.wires, &mut changes);
    let buses = |all: &Schematic| all.buses.iter().map(|(id, bus)| (*id, Bus(*bus))).collect();
    diff_maps(&buses(old), &buses(new), &mut changes);
    diff_maps(&old.labels, &new.labels, &mut changes);
    diff_maps(&old.no_connects, &new.no_connects, &mut changes);
    diff_maps(&old.blocks, &new.blocks, &mut changes);
    diff_maps(&old.sketches, &new.sketches, &mut changes);
    diff_maps(&old.groups, &new.groups, &mut changes);
    diff_named(&old.variants, &new.variants, &mut changes);
    diff_named(&old.simulations, &new.simulations, &mut changes);
    changes.extend(change(None, Some(&old.bom), Some(&new.bom)));
    changes.extend(change(None, Some(&old.heading), Some(&new.heading)));
    let levels = [&old.levels, &new.levels].map(|levels| ErcLevels(levels.clone()));
    changes.extend(change(None, Some(&levels[0]), Some(&levels[1])));
    diff_maps(&old.exceptions, &new.exceptions, &mut changes);
    changes
}

/// Finds what differs between two boards: how they are set up and their outline
/// first, then what is on them, each kind by name.
pub fn diff_boards(old: &Board, new: &Board) -> Vec<Change> {
    let mut changes = Vec::new();
    changes.extend(change(None, Some(&Setup::of(old)), Some(&Setup::of(new))));
    let outline = |board: &Board| board.outline.clone().map(Outline);
    let outlines = (outline(old), outline(new));
    changes.extend(change(None, outlines.0.as_ref(), outlines.1.as_ref()));
    diff_maps(&old.cuts, &new.cuts, &mut changes);
    diff_maps(&old.parts, &new.parts, &mut changes);
    diff_maps(&old.tracks, &new.tracks, &mut changes);
    diff_maps(&old.vias, &new.vias, &mut changes);
    diff_maps(&old.zones, &new.zones, &mut changes);
    diff_maps(&old.keepouts, &new.keepouts, &mut changes);
    diff_maps(&old.holes, &new.holes, &mut changes);
    diff_maps(&old.drawings, &new.drawings, &mut changes);
    diff_maps(&old.dimensions, &new.dimensions, &mut changes);
    diff_maps(&old.groups, &new.groups, &mut changes);
    diff_maps(&old.exceptions, &new.exceptions, &mut changes);
    changes
}

fn diff_maps<T: Compared>(old: &BTreeMap<Id, T>, new: &BTreeMap<Id, T>, changes: &mut Vec<Change>) {
    let ids: BTreeSet<Id> = old.keys().chain(new.keys()).copied().collect();
    let mut found: Vec<Change> = (ids.into_iter())
        .filter_map(|id| change(Some(id), old.get(&id), new.get(&id)))
        .collect();
    found.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    changes.append(&mut found);
}

/// Compares what has no ID and is known by its name.
fn diff_named<T: Compared>(old: &[T], new: &[T], changes: &mut Vec<Change>) {
    let by_name = |list: &[T]| -> BTreeMap<String, T> {
        list.iter().map(|one| (one.name(), one.clone())).collect()
    };
    let (old, new) = (by_name(old), by_name(new));
    let names: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    let mut found: Vec<Change> = (names.into_iter())
        .filter_map(|name| change(None, old.get(name), new.get(name)))
        .collect();
    found.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    changes.append(&mut found);
}

fn change<T: Compared>(id: Option<Id>, old: Option<&T>, new: Option<&T>) -> Option<Change> {
    let kind = match (old, new) {
        (None, Some(_)) => ChangeKind::Added,
        (Some(_), None) => ChangeKind::Removed,
        (Some(old), Some(new)) if old != new => ChangeKind::Changed,
        _ => return None,
    };
    let properties = |object: Option<&T>| object.map_or_default(T::properties);
    let (before, after) = (properties(old), properties(new));
    let count = before.len().max(after.len());
    let value = |list: &[Property], index: usize| list.get(index).and_then(|(_, v)| v.clone());
    let properties = (0..count)
        .map(|index| PropertyChange {
            name: before.get(index).or(after.get(index)).map_or("", |p| p.0),
            old: value(&before, index),
            new: value(&after, index),
        })
        .filter(|property| property.old != property.new)
        // The name of an added or removed object says it already.
        .filter(|property| kind == ChangeKind::Changed || Some(property.name) != T::NAMED_BY)
        .collect();
    Some(Change {
        kind,
        id,
        name: old.or(new)?.name(),
        properties,
    })
}
