//! Putting the changes of two people together.

use std::collections::{BTreeMap, BTreeSet};

use super::objects::{Compared, pick};
use crate::reference::split_reference;
use crate::{Board, Id, Schematic};

/// The result of a merge.
#[derive(Debug, Clone, PartialEq)]
pub struct Merged<T> {
    /// The design with the changes of both sides. Where they conflict it has
    /// what ours has.
    pub design: T,
    /// What a person has to look at. The merge is done if there is none.
    pub conflicts: Vec<Conflict>,
}

/// An object that both sides changed in ways that do not go together.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    /// The object, or `None` for the outline and the set-up of the board.
    pub id: Option<Id>,
    /// What both sides did, for people.
    pub message: String,
}

/// Puts the changes that two sides made to `base` together.
///
/// Two sides may change different properties of one object. Where a symbol is,
/// how it is turned and whether it is flipped count as one property, since a
/// mix would put its pins where neither side had them.
///
/// It is a conflict if both sides
///
/// - changed one property in different ways. The design has that of `ours`,
/// - deleted and changed an object. The design still has it, changed,
/// - gave a reference such as `R5` to different symbols. The design has both,
/// - placed the same unit of a part. The design has both.
///
/// It is one too if a side placed a unit of a symbol that the other deleted.
///
/// The names, the paper and the order of the sheets are one property, and so are
/// the list of the variants, that of the simulations, the layout of the bill of
/// materials, the title block and how bad it is to be against the electrical
/// rules.
pub fn merge_schematics(
    base: &Schematic,
    ours: &Schematic,
    theirs: &Schematic,
) -> Merged<Schematic> {
    let mut conflicts = Vec::new();
    let found = &mut conflicts;
    let sheets = [&base.sheets, &ours.sheets, &theirs.sheets];
    let variants = [&base.variants, &ours.variants, &theirs.variants];
    let simulations = [&base.simulations, &ours.simulations, &theirs.simulations];
    let levels = [&base.levels, &ours.levels, &theirs.levels];
    let boms = [&base.bom, &ours.bom, &theirs.bom];
    let headings = [&base.heading, &ours.heading, &theirs.heading];
    let design = Schematic {
        sheets: whole(sheets, "sheets: they are", found),
        variants: whole(variants, "variants: they are", found),
        simulations: whole(simulations, "simulations: they are", found),
        symbols: merge_maps(&base.symbols, &ours.symbols, &theirs.symbols, found),
        units: merge_maps(&base.units, &ours.units, &theirs.units, found),
        wires: merge_maps(&base.wires, &ours.wires, &theirs.wires, found),
        buses: merge_maps(&base.buses, &ours.buses, &theirs.buses, found),
        labels: merge_maps(&base.labels, &ours.labels, &theirs.labels, found),
        no_connects: merge_maps(
            &base.no_connects,
            &ours.no_connects,
            &theirs.no_connects,
            found,
        ),
        blocks: merge_maps(&base.blocks, &ours.blocks, &theirs.blocks, found),
        sketches: merge_maps(&base.sketches, &ours.sketches, &theirs.sketches, found),
        groups: merge_maps(&base.groups, &ours.groups, &theirs.groups, found),
        exceptions: merge_maps(
            &base.exceptions,
            &ours.exceptions,
            &theirs.exceptions,
            found,
        ),
        levels: whole(levels, "severities: they are", found),
        bom: whole(boms, "bill of materials: it is", found),
        heading: whole(headings, "title block: it is", found),
    };
    shared_references(ours, theirs, &design, &mut conflicts);
    shared_units(ours, theirs, &design, &mut conflicts);
    Merged { design, conflicts }
}

/// Puts the changes that two sides made to `base` together, as
/// [`merge_schematics`] does. The outline is one property, and so are the
/// number of layers and the rules.
pub fn merge_boards(base: &Board, ours: &Board, theirs: &Board) -> Merged<Board> {
    let sides = [base, ours, theirs];
    let mut conflicts = Vec::new();
    let found = &mut conflicts;
    let design = Board {
        layers: whole(sides.map(|board| &board.layers), "layers: they are", found),
        rules: whole(sides.map(|board| &board.rules), "rules: they are", found),
        outline: whole(sides.map(|board| &board.outline), "outline: it is", found),
        cuts: merge_maps(&base.cuts, &ours.cuts, &theirs.cuts, found),
        parts: merge_maps(&base.parts, &ours.parts, &theirs.parts, found),
        tracks: merge_maps(&base.tracks, &ours.tracks, &theirs.tracks, found),
        vias: merge_maps(&base.vias, &ours.vias, &theirs.vias, found),
        zones: merge_maps(&base.zones, &ours.zones, &theirs.zones, found),
        keepouts: merge_maps(&base.keepouts, &ours.keepouts, &theirs.keepouts, found),
        holes: merge_maps(&base.holes, &ours.holes, &theirs.holes, found),
        drawings: merge_maps(&base.drawings, &ours.drawings, &theirs.drawings, found),
        dimensions: merge_maps(
            &base.dimensions,
            &ours.dimensions,
            &theirs.dimensions,
            found,
        ),
        groups: merge_maps(&base.groups, &ours.groups, &theirs.groups, found),
        exceptions: merge_maps(
            &base.exceptions,
            &ours.exceptions,
            &theirs.exceptions,
            found,
        ),
    };
    Merged { design, conflicts }
}

/// The value with the changes of both sides, or a conflict.
fn whole<T: Clone + PartialEq>(
    [base, ours, theirs]: [&T; 3],
    message: &str,
    conflicts: &mut Vec<Conflict>,
) -> T {
    let picked = pick(base, ours, theirs);
    if picked.is_none() {
        conflicts.push(Conflict {
            id: None,
            message: format!("{message} different in ours and theirs"),
        });
    }
    picked.unwrap_or(ours).clone()
}

fn merge_maps<T: Compared>(
    base: &BTreeMap<Id, T>,
    ours: &BTreeMap<Id, T>,
    theirs: &BTreeMap<Id, T>,
    conflicts: &mut Vec<Conflict>,
) -> BTreeMap<Id, T> {
    let ids: BTreeSet<Id> = ours.keys().chain(theirs.keys()).copied().collect();
    let mut merged = BTreeMap::new();
    for id in ids {
        let (base, ours, theirs) = (base.get(&id), ours.get(&id), theirs.get(&id));
        if let Some(&picked) = pick(&base, &ours, &theirs) {
            merged.extend(picked.map(|object| (id, object.clone())));
            continue;
        }
        let mut messages = Vec::new();
        let object = match (ours, theirs) {
            (Some(ours), Some(theirs)) => ours.merge(base, theirs, &mut messages),
            (Some(kept), None) => {
                messages.push("changed in ours, deleted in theirs; it is kept".to_string());
                kept.clone()
            }
            (None, Some(kept)) => {
                messages.push("deleted in ours, changed in theirs; it is kept".to_string());
                kept.clone()
            }
            (None, None) => continue,
        };
        let name = base.unwrap_or(&object).name();
        conflicts.extend(messages.into_iter().map(|message| Conflict {
            id: Some(id),
            message: format!("{name}: {message}"),
        }));
        merged.insert(id, object);
    }
    merged
}

/// Finds the units that are placed twice or have no symbol only as both sides
/// are put together.
fn shared_units(
    ours: &Schematic,
    theirs: &Schematic,
    merged: &Schematic,
    conflicts: &mut Vec<Conflict>,
) {
    let has_symbol = |all: &Schematic, id: &Id| {
        let unit = all.units.get(id);
        unit.is_some_and(|unit| all.symbols.contains_key(&unit.symbol))
    };
    let mut placed: BTreeMap<(Id, &str), Id> = BTreeMap::new();
    for (id, unit) in &merged.units {
        let mut report = |message: String| {
            let id = Some(*id);
            conflicts.push(Conflict { id, message });
        };
        let Some(symbol) = merged.symbols.get(&unit.symbol) else {
            if has_symbol(ours, id) || has_symbol(theirs, id) {
                let message = "its symbol was deleted on the other side";
                report(format!("unit {}: {message}", unit.unit));
            }
            continue;
        };
        let known = placed.insert((unit.symbol, &unit.unit), *id);
        let has_both =
            |all: &Schematic, a: &Id| [a, id].iter().all(|id| all.units.contains_key(id));
        if known.is_some_and(|known| !has_both(ours, &known) && !has_both(theirs, &known)) {
            report(format!(
                "unit {} of {}: ours and theirs both placed it",
                unit.unit, symbol.reference
            ));
        }
    }
}

/// Finds the references that neither side used twice, but both together do.
fn shared_references(
    ours: &Schematic,
    theirs: &Schematic,
    merged: &Schematic,
    conflicts: &mut Vec<Conflict>,
) {
    let users = |schematic: &Schematic| {
        let mut users: BTreeMap<String, Vec<Id>> = BTreeMap::new();
        for (id, symbol) in &schematic.symbols {
            if split_reference(&symbol.reference).is_some() {
                let reference = symbol.reference.clone();
                users.entry(reference).or_default().push(*id);
            }
        }
        users
    };
    let (ours, theirs) = (users(ours), users(theirs));
    let is_shared = |users: &BTreeMap<String, Vec<Id>>, reference: &str| {
        users.get(reference).is_some_and(|ids| ids.len() > 1)
    };
    for (reference, ids) in users(merged) {
        if ids.len() > 1 && !is_shared(&ours, &reference) && !is_shared(&theirs, &reference) {
            conflicts.push(Conflict {
                id: ids.first().copied(),
                message: format!(
                    "symbol {reference}: ours and theirs gave this reference to different symbols"
                ),
            });
        }
    }
}
