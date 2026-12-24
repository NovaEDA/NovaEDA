//! Numbering the references of the symbols on a schematic.

use std::collections::HashMap;

use crate::reference::FreeReferences;
use crate::{Command, Id, Object, Part, PlacedSymbol, Project, Renaming, whole};

/// The references to give to the symbols that have no number yet, such as
/// `R?`, or with `all` to every symbol. A symbol on a sheet that is used
/// several times has none either as long as it is only called as the first of
/// its copies. Only the ones that change are returned; the project is not changed. The IDs are those of the [whole
/// design](whole()), as a symbol has a reference for each time its sheet is
/// used.
///
/// Symbols are numbered sheet by sheet in reading order, top to bottom and then
/// left to right, each with the lowest number free for its prefix. The prefix is that
/// of the library symbol, or else the start of the present reference, or `U`.
///
/// # Examples
///
/// ```
/// use nova_core::{Project, annotate};
///
/// assert!(annotate(&Project::default(), false).is_empty());
/// ```
pub fn annotate(project: &Project, all: bool) -> Vec<(Id, String)> {
    let renaming = Renaming::new(&project.schematic);
    let unnumbered = |id: Id, symbol: &PlacedSymbol| {
        let is_open = symbol.reference.is_empty() || symbol.reference.ends_with('?');
        all || is_open || renaming.is_copy(id)
    };
    let whole = whole(&project.schematic);
    let symbols = &whole.schematic.symbols;
    let numbered = symbols
        .iter()
        .filter(|(id, symbol)| !unnumbered(**id, symbol));
    let mut free = FreeReferences::new(numbered.map(|(_, symbol)| symbol.reference.as_str()));
    let mut waiting: Vec<_> = (symbols.iter())
        .filter(|(id, symbol)| unnumbered(**id, symbol))
        .collect();
    let sheets = whole.schematic.sheets.iter().enumerate();
    let places: HashMap<Id, usize> = sheets.map(|(place, sheet)| (sheet.id, place)).collect();
    waiting.sort_by_key(|(id, symbol)| {
        let place = places.get(&symbol.sheet).copied().unwrap_or(usize::MAX);
        (place, symbol.at.y, symbol.at.x, **id)
    });

    // Many parts share a symbol, which is then resolved once.
    let mut prefixes: HashMap<&str, Option<String>> = HashMap::new();
    let mut changes = Vec::new();
    for (id, symbol) in waiting {
        let from_library = symbol.lib.as_deref().and_then(|lib| {
            let prefix =
                (prefixes.entry(lib)).or_insert_with(|| project.libraries.symbol(lib)?.prefix);
            prefix.as_deref()
        });
        let reference = free.take(from_library.unwrap_or_else(|| prefix_of(&symbol.reference)));
        if reference != symbol.reference {
            changes.push((*id, reference));
        }
    }
    changes
}

/// The commands that number the symbols as [`annotate`] says, and rename the
/// parts on the board that stand for them. Run them with
/// [`History::execute_group`](crate::History::execute_group).
///
/// # Examples
///
/// ```
/// use nova_core::{Project, annotation_commands};
///
/// assert!(annotation_commands(&Project::default(), false).is_empty());
/// ```
pub fn annotation_commands(project: &Project, all: bool) -> Vec<Command> {
    let mut parts_of: HashMap<Id, Vec<(Id, &Part)>> = HashMap::new();
    for (part_id, part) in &project.board.parts {
        if let Some(symbol) = part.symbol {
            parts_of.entry(symbol).or_default().push((*part_id, part));
        }
    }
    let mut renaming = Renaming::new(&project.schematic);
    let mut commands = Vec::new();
    for (id, reference) in annotate(project, all) {
        renaming.set(id, &reference);
        for (part_id, part) in parts_of.remove(&id).unwrap_or_default() {
            let mut renamed = part.clone();
            renamed.reference.clone_from(&reference);
            commands.push(Command::Replace(part_id, Object::Part(renamed)));
        }
    }
    let mut all = renaming.commands();
    all.append(&mut commands);
    all
}

/// The letters a reference starts with, or `U` if there are none.
fn prefix_of(reference: &str) -> &str {
    match reference.trim_end_matches(|c: char| c == '?' || c.is_ascii_digit()) {
        "" => "U",
        start => start,
    }
}
