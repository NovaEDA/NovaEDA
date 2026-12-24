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
    /// The object, or `None` for the outline of the board.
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
/// - gave a reference such as `R5` to different symbols. The design has both.
pub fn merge_schematics(
    base: &Schematic,
    ours: &Schematic,
    theirs: &Schematic,
) -> Merged<Schematic> {
    let mut conflicts = Vec::new();
    let found = &mut conflicts;
    let design = Schematic {
        symbols: merge_maps(&base.symbols, &ours.symbols, &theirs.symbols, found),
        wires: merge_maps(&base.wires, &ours.wires, &theirs.wires, found),
        labels: merge_maps(&base.labels, &ours.labels, &theirs.labels, found),
        no_connects: merge_maps(
            &base.no_connects,
            &ours.no_connects,
            &theirs.no_connects,
            found,
        ),
    };
    shared_references(ours, theirs, &design, &mut conflicts);
    Merged { design, conflicts }
}

/// Puts the changes that two sides made to `base` together, as
/// [`merge_schematics`] does. The outline is one property.
pub fn merge_boards(base: &Board, ours: &Board, theirs: &Board) -> Merged<Board> {
    let mut conflicts = Vec::new();
    let outline = pick(&base.outline, &ours.outline, &theirs.outline);
    if outline.is_none() {
        conflicts.push(Conflict {
            id: None,
            message: "outline: it is different in ours and theirs".to_string(),
        });
    }
    let design = Board {
        outline: *outline.unwrap_or(&ours.outline),
        parts: merge_maps(&base.parts, &ours.parts, &theirs.parts, &mut conflicts),
        tracks: merge_maps(&base.tracks, &ours.tracks, &theirs.tracks, &mut conflicts),
    };
    Merged { design, conflicts }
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
