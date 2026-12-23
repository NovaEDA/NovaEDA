//! What differs between two states of a design, and putting the changes of two
//! people together.
//!
//! Objects are told apart by their id, not by where they stand in a file. So a
//! symbol that was moved is one change, and two people who each changed a part
//! of the design get both changes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::reference::{natural_cmp, split_reference};
use crate::units::{Point, format_deg, format_mm};
use crate::{
    Area, Board, Id, Label, LabelKind, NoConnect, Part, PlacedSymbol, Schematic, Side, Track, Wire,
};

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
    /// The object, or `None` for the outline of the board.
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

/// Finds what differs between two schematics: symbols first, then wires, labels
/// and no-connect marks, each by name.
pub fn diff_schematics(old: &Schematic, new: &Schematic) -> Vec<Change> {
    let mut changes = Vec::new();
    diff_maps(&old.symbols, &new.symbols, &mut changes);
    diff_maps(&old.wires, &new.wires, &mut changes);
    diff_maps(&old.labels, &new.labels, &mut changes);
    diff_maps(&old.no_connects, &new.no_connects, &mut changes);
    changes
}

/// Finds what differs between two boards: the outline first, then parts and
/// tracks, each by name.
pub fn diff_boards(old: &Board, new: &Board) -> Vec<Change> {
    let mut changes = Vec::new();
    changes.extend(change(None, old.outline.as_ref(), new.outline.as_ref()));
    diff_maps(&old.parts, &new.parts, &mut changes);
    diff_maps(&old.tracks, &new.tracks, &mut changes);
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

fn change<T: Compared>(id: Option<Id>, old: Option<&T>, new: Option<&T>) -> Option<Change> {
    let kind = match (old, new) {
        (None, Some(_)) => ChangeKind::Added,
        (Some(_), None) => ChangeKind::Removed,
        (Some(old), Some(new)) if old != new => ChangeKind::Changed,
        _ => return None,
    };
    let properties = |object: Option<&T>| object.map(T::properties).unwrap_or_default();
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

/// The value that has the changes of both sides, unless they differ.
fn pick<'a, T: PartialEq>(base: &T, ours: &'a T, theirs: &'a T) -> Option<&'a T> {
    if ours == theirs || theirs == base {
        Some(ours)
    } else if ours == base {
        Some(theirs)
    } else {
        None
    }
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

/// The name of a property and its value, if it has one.
type Property = (&'static str, Option<String>);

/// An object that can be compared and merged.
trait Compared: Clone + PartialEq {
    /// The property that is a part of the name.
    const NAMED_BY: Option<&'static str> = None;

    /// What to call it, such as `symbol R1`.
    fn name(&self) -> String;

    /// All properties, always in the same order and number.
    fn properties(&self) -> Vec<Property>;

    /// This object with the changes that `theirs` made to `base`. What cannot
    /// be merged is told in `messages`. `base` is `None` if both sides added
    /// the object.
    fn merge(&self, base: Option<&Self>, theirs: &Self, messages: &mut Vec<String>) -> Self {
        let _ = (base, theirs);
        messages.push("it is different in ours and theirs".to_string());
        self.clone()
    }
}

/// Merges one property and tells if it cannot be.
fn merge_property<T: Clone + PartialEq>(
    name: &str,
    base: Option<&T>,
    ours: &T,
    theirs: &T,
    text: impl Fn(&T) -> String,
    messages: &mut Vec<String>,
) -> T {
    // Without a base, a property that is not the same on both sides was set
    // differently by each.
    let picked = match base {
        Some(base) => pick(base, ours, theirs),
        None => (ours == theirs).then_some(ours),
    };
    if picked.is_none() {
        let was = base.map_or(String::new(), |base| format!(", was {}", text(base)));
        messages.push(format!(
            "{name} is {} in ours and {} in theirs{was}",
            text(ours),
            text(theirs)
        ));
    }
    picked.unwrap_or(ours).clone()
}

/// Merges where an object is and how it is turned.
fn merge_placement<T: Copy + PartialEq>(
    base: Option<T>,
    ours: T,
    theirs: T,
    messages: &mut Vec<String>,
) -> T {
    let picked = match base {
        Some(base) => pick(&base, &ours, &theirs).copied(),
        None => (ours == theirs).then_some(ours),
    };
    picked.unwrap_or_else(|| {
        messages.push("it is placed differently in ours and theirs".to_string());
        ours
    })
}

fn point_text(point: Point) -> String {
    format!("{} {}", format_mm(point.x), format_mm(point.y))
}

fn optional_text(text: &Option<String>) -> String {
    text.clone().unwrap_or_else(|| "none".to_string())
}

fn kind_text(kind: LabelKind) -> &'static str {
    match kind {
        LabelKind::Signal => "signal",
        LabelKind::Power => "power",
        LabelKind::Ground => "ground",
    }
}

fn side_text(side: Side) -> &'static str {
    match side {
        Side::Top => "top",
        Side::Bottom => "bottom",
    }
}

impl Compared for PlacedSymbol {
    const NAMED_BY: Option<&'static str> = Some("reference");

    fn name(&self) -> String {
        format!("symbol {}", self.reference)
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("reference", Some(self.reference.clone())),
            ("library", self.lib.clone()),
            ("value", Some(self.value.clone())),
            ("footprint", self.footprint.clone()),
            ("at", Some(point_text(self.at))),
            ("turn", Some(format_deg(self.turn))),
            ("flip", self.flip.then(|| "yes".to_string())),
        ]
    }

    fn merge(&self, base: Option<&Self>, theirs: &Self, messages: &mut Vec<String>) -> Self {
        let placement = |symbol: &Self| (symbol.at, symbol.turn, symbol.flip);
        let reference = merge_property(
            "reference",
            base.map(|base| &base.reference),
            &self.reference,
            &theirs.reference,
            String::clone,
            messages,
        );
        let lib = merge_property(
            "library",
            base.map(|base| &base.lib),
            &self.lib,
            &theirs.lib,
            optional_text,
            messages,
        );
        let value = merge_property(
            "value",
            base.map(|base| &base.value),
            &self.value,
            &theirs.value,
            String::clone,
            messages,
        );
        let footprint = merge_property(
            "footprint",
            base.map(|base| &base.footprint),
            &self.footprint,
            &theirs.footprint,
            optional_text,
            messages,
        );
        let (at, turn, flip) = merge_placement(
            base.map(placement),
            placement(self),
            placement(theirs),
            messages,
        );
        PlacedSymbol {
            lib,
            reference,
            value,
            footprint,
            at,
            turn,
            flip,
        }
    }
}

impl Compared for Wire {
    fn name(&self) -> String {
        "wire".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("from", Some(point_text(self.from))),
            ("to", Some(point_text(self.to))),
        ]
    }
}

impl Compared for Label {
    const NAMED_BY: Option<&'static str> = Some("name");

    fn name(&self) -> String {
        format!("label {}", self.name)
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("name", Some(self.name.clone())),
            ("kind", Some(kind_text(self.kind).to_string())),
            ("at", Some(point_text(self.at))),
        ]
    }

    fn merge(&self, base: Option<&Self>, theirs: &Self, messages: &mut Vec<String>) -> Self {
        let name = merge_property(
            "name",
            base.map(|base| &base.name),
            &self.name,
            &theirs.name,
            String::clone,
            messages,
        );
        let kind = merge_property(
            "kind",
            base.map(|base| &base.kind),
            &self.kind,
            &theirs.kind,
            |kind| kind_text(*kind).to_string(),
            messages,
        );
        let at = merge_placement(base.map(|base| base.at), self.at, theirs.at, messages);
        Label { name, kind, at }
    }
}

impl Compared for NoConnect {
    fn name(&self) -> String {
        "no-connect".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        vec![("at", Some(point_text(self.at)))]
    }
}

impl Compared for Area {
    fn name(&self) -> String {
        "outline".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("from", Some(point_text(self.from))),
            ("to", Some(point_text(self.to))),
        ]
    }
}

impl Compared for Part {
    const NAMED_BY: Option<&'static str> = Some("reference");

    fn name(&self) -> String {
        format!("part {}", self.reference)
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("reference", Some(self.reference.clone())),
            ("symbol", self.symbol.map(|id| id.to_string())),
            ("footprint", self.footprint.clone()),
            ("at", Some(point_text(self.at))),
            ("turn", Some(format_deg(self.turn))),
            ("side", Some(side_text(self.side).to_string())),
        ]
    }

    fn merge(&self, base: Option<&Self>, theirs: &Self, messages: &mut Vec<String>) -> Self {
        let placement = |part: &Self| (part.at, part.turn, part.side);
        let reference = merge_property(
            "reference",
            base.map(|base| &base.reference),
            &self.reference,
            &theirs.reference,
            String::clone,
            messages,
        );
        let symbol = merge_property(
            "symbol",
            base.map(|base| &base.symbol),
            &self.symbol,
            &theirs.symbol,
            |id| id.map_or("none".to_string(), |id| id.to_string()),
            messages,
        );
        let footprint = merge_property(
            "footprint",
            base.map(|base| &base.footprint),
            &self.footprint,
            &theirs.footprint,
            optional_text,
            messages,
        );
        let (at, turn, side) = merge_placement(
            base.map(placement),
            placement(self),
            placement(theirs),
            messages,
        );
        Part {
            symbol,
            footprint,
            reference,
            at,
            turn,
            side,
        }
    }
}

impl Compared for Track {
    fn name(&self) -> String {
        "track".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("from", Some(point_text(self.from))),
            ("to", Some(point_text(self.to))),
            ("width", Some(format_mm(self.width))),
            ("side", Some(side_text(self.side).to_string())),
        ]
    }
}
