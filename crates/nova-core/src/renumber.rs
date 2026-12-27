//! Numbering the parts by where they are on the board, and writing what was
//! changed there on the schematic.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::reference::{FreeReferences, split_reference};
use crate::{Command, Id, Object, Part, Point, Project, Renaming, Side, whole};

/// The way that parts are gone through on a board.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sweep {
    /// Row by row from the top, each from the left.
    #[default]
    Rows,
    /// Column by column from the left, each from the top.
    Columns,
}

/// How to number parts by where they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Renumbering {
    /// The way that the parts of each side are gone through. The back is gone
    /// through as one sees it from behind.
    pub sweep: Sweep,
    /// How far parts of one row or column can be off from the first in it.
    pub together: i64,
    /// The number that those at the front begin with, for each prefix.
    pub front: u32,
    /// The number that those at the back begin with. Without one they go on
    /// from those at the front.
    pub back: Option<u32>,
}

/// The references that parts get if they are numbered by where they are: all
/// of them, or `only` some. Those that change are returned, by the IDs of the
/// parts and in the order of their numbers.
///
/// A number that something else has is passed over. What has no number, such as
/// `LOGO`, stays as it is.
///
/// # Examples
///
/// ```
/// use nova_core::{Id, Part, Point, Project, Renumbering, Sweep, renumber};
///
/// let mut project = Project::default();
/// for (id, reference, x) in [(1, "R1", 20), (2, "R2", 10)] {
///     let part = Part {
///         reference: reference.into(),
///         at: Point { x, y: 0 },
///         ..Part::default()
///     };
///     project.board.parts.insert(Id::from_u128(id), part);
/// }
/// let how = Renumbering { sweep: Sweep::Rows, together: 0, front: 1, back: None };
/// let new = renumber(&project, &how, None);
/// assert_eq!(new[0], (Id::from_u128(2), "R1".to_string()));
/// assert_eq!(new[1], (Id::from_u128(1), "R2".to_string()));
/// ```
pub fn renumber(
    project: &Project,
    how: &Renumbering,
    only: Option<&BTreeSet<Id>>,
) -> Vec<(Id, String)> {
    let whole = whole(&project.schematic);
    let symbols = &whole.schematic.symbols;
    let parts = &project.board.parts;
    let numbered: Vec<(Id, &Part, &str)> = (parts.iter())
        .filter(|(id, _)| only.is_none_or(|only| only.contains(id)))
        .filter_map(|(id, part)| Some((*id, part, prefix_of(&part.reference)?)))
        .collect();

    // What the others are called is not free.
    let ids: HashSet<Id> = numbered.iter().map(|(id, ..)| *id).collect();
    let of_symbols: HashSet<Id> = (numbered.iter())
        .filter_map(|(_, part, _)| part.symbol)
        .collect();
    let others = (symbols.iter())
        .filter(|(id, _)| !of_symbols.contains(id))
        .map(|(_, symbol)| symbol.reference.as_str());
    let loose = (parts.iter())
        .filter(|(id, part)| {
            let is_with = part
                .symbol
                .is_some_and(|symbol| of_symbols.contains(&symbol));
            !ids.contains(id) && !is_with
        })
        .map(|(_, part)| part.reference.as_str());
    let mut free = FreeReferences::new(others.chain(loose));

    let mut called: HashMap<Id, String> = HashMap::new();
    let mut changes = Vec::new();
    for (side, first) in [(Side::Top, Some(how.front)), (Side::Bottom, how.back)] {
        if let Some(first) = first {
            free.begin_at(first);
        }
        let there = numbered.iter().filter(|(_, part, _)| part.side == side);
        for (id, part, prefix) in in_order(there.copied().collect(), side, how) {
            let symbol = part.symbol.filter(|id| symbols.contains_key(id));
            let known = symbol.and_then(|symbol| called.get(&symbol).cloned());
            let reference = known.unwrap_or_else(|| free.take(prefix));
            let on_sheet = symbol.map(|symbol| &symbols[&symbol].reference);
            if reference != part.reference || on_sheet.is_some_and(|now| reference != *now) {
                changes.push((id, reference.clone()));
            }
            if let Some(symbol) = symbol {
                called.insert(symbol, reference);
            }
        }
    }
    changes
}

/// The letters before the number of a reference, if it has one or waits for
/// one, such as `R?`.
fn prefix_of(reference: &str) -> Option<&str> {
    let waiting = || {
        reference
            .strip_suffix('?')
            .filter(|start| !start.is_empty())
    };
    split_reference(reference)
        .map(|(prefix, _)| prefix)
        .or_else(waiting)
}

type Numbered<'a> = (Id, &'a Part, &'a str);

/// The parts of a side as they are gone through.
fn in_order<'a>(parts: Vec<Numbered<'a>>, side: Side, how: &Renumbering) -> Vec<Numbered<'a>> {
    let seen = |at: Point| match side {
        Side::Top => at,
        Side::Bottom => Point {
            x: at.x.saturating_neg(),
            y: at.y,
        },
    };
    // How far down a part is and how far along, for rows.
    let places = parts.into_iter().map(|numbered| {
        let at = seen(numbered.1.at);
        match how.sweep {
            Sweep::Rows => (at.y, at.x, numbered),
            Sweep::Columns => (at.x, at.y, numbered),
        }
    });
    let mut places: Vec<_> = places.collect();
    places.sort_by_key(|(line, along, (id, ..))| (*line, *along, *id));
    let mut begin = None;
    for (line, ..) in &mut places {
        let first = *begin.get_or_insert(*line);
        match line.saturating_sub(first) > how.together {
            true => begin = Some(*line),
            false => *line = first,
        }
    }
    places.sort_by_key(|(line, along, (id, ..))| (*line, *along, *id));
    places.into_iter().map(|(_, _, part)| part).collect()
}

/// The commands that give parts other references, by the IDs of the parts, and
/// the symbols that they stand for the same. Run them as one step with
/// [`History::execute_group`](crate::History::execute_group).
///
/// # Examples
///
/// ```
/// use nova_core::{Id, Part, Project, rename_parts};
///
/// let mut project = Project::default();
/// project.board.parts.insert(Id::from_u128(1), Part::default());
/// let commands = rename_parts(&project, &[(Id::from_u128(1), "R1".into())]);
/// assert_eq!(commands.len(), 1);
/// ```
pub fn rename_parts(project: &Project, names: &[(Id, String)]) -> Vec<Command> {
    let (renaming, parts) = renamed(project, names);
    commands(renaming, parts)
}

/// The commands that put a part of the board in the place of what it was. If
/// it has another reference than before, the symbol that it stands for gets the
/// same. With a `value` the symbol gets that too, in the variant that comes with
/// it or else in the design itself.
///
/// # Examples
///
/// ```
/// use nova_core::{Id, Part, PlacedSymbol, Project, change_part};
///
/// let [symbol, part] = [1, 2].map(Id::from_u128);
/// let mut project = Project::default();
/// (project.schematic.symbols).insert(symbol, PlacedSymbol::default());
/// let old = Part { symbol: Some(symbol), ..Part::default() };
/// let new = Part { reference: "R1".into(), ..old.clone() };
/// project.board.parts.insert(part, old);
/// assert_eq!(change_part(&project, part, new, Some(("4k7", None))).len(), 2);
/// ```
pub fn change_part(
    project: &Project,
    id: Id,
    part: Part,
    value: Option<(&str, Option<&str>)>,
) -> Vec<Command> {
    let old = project.board.parts.get(&id);
    let is_renamed = old.is_none_or(|old| old.reference != part.reference);
    let names = is_renamed.then(|| (id, part.reference.clone()));
    let (mut renaming, mut parts) = renamed(project, names.as_slice());
    if let (Some((value, variant)), Some(symbol)) = (value, part.symbol) {
        renaming.change(symbol, |symbol| symbol.set_value_in(variant, value));
    }
    parts.insert(id, part);
    commands(renaming, parts)
}

/// Gives parts and their symbols other references. Several parts can stand for
/// the same symbol, and are then called the same.
fn renamed<'a>(project: &'a Project, names: &[(Id, String)]) -> (Renaming<'a>, BTreeMap<Id, Part>) {
    let parts = &project.board.parts;
    let mut parts_of: HashMap<Id, Vec<Id>> = HashMap::new();
    for (id, part) in parts {
        if let Some(symbol) = part.symbol {
            parts_of.entry(symbol).or_default().push(*id);
        }
    }
    let mut renaming = Renaming::new(&project.schematic);
    let mut new = BTreeMap::new();
    for (id, reference) in names {
        let symbol = parts.get(id).and_then(|part| part.symbol);
        if let Some(symbol) = symbol {
            renaming.set(symbol, reference);
        }
        let same = symbol.and_then(|symbol| parts_of.get(&symbol));
        let same = same.map_or(std::slice::from_ref(id), Vec::as_slice);
        for (id, part) in same.iter().filter_map(|id| Some((*id, parts.get(id)?))) {
            let reference = reference.clone();
            let part = part.clone();
            new.insert(id, Part { reference, ..part });
        }
    }
    (renaming, new)
}

fn commands(renaming: Renaming, parts: BTreeMap<Id, Part>) -> Vec<Command> {
    let mut commands = renaming.commands();
    let parts = parts.into_iter();
    commands.extend(parts.map(|(id, part)| Command::Replace(id, Object::Part(part))));
    commands
}
