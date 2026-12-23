//! Numbering the references of the symbols on a schematic.

use crate::reference::next_reference;
use crate::{Command, Id, Object, PlacedSymbol, Project};

/// The references to give to the symbols that have no number yet, such as
/// `R?`, or with `all` to every symbol. Only the ones that change are
/// returned; the project is not changed.
///
/// Symbols are numbered in reading order, top to bottom and then left to
/// right, each with the lowest number free for its prefix. The prefix is that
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
    let unnumbered = |symbol: &PlacedSymbol| {
        all || symbol.reference.is_empty() || symbol.reference.ends_with('?')
    };
    let symbols = &project.schematic.symbols;
    let mut used: Vec<String> = (symbols.values())
        .filter(|symbol| !unnumbered(symbol))
        .map(|symbol| symbol.reference.clone())
        .collect();
    let mut waiting: Vec<_> = (symbols.iter())
        .filter(|(_, symbol)| unnumbered(symbol))
        .collect();
    waiting.sort_by_key(|(id, symbol)| (symbol.at.y, symbol.at.x, **id));

    let mut changes = Vec::new();
    for (id, symbol) in waiting {
        let prefix = prefix_of(project, symbol);
        let reference = next_reference(&prefix, used.iter().map(String::as_str));
        used.push(reference.clone());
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
    let mut commands = Vec::new();
    for (id, reference) in annotate(project, all) {
        let Some(symbol) = project.schematic.symbols.get(&id) else {
            continue;
        };
        let mut renamed = symbol.clone();
        renamed.reference.clone_from(&reference);
        commands.push(Command::Replace(id, Object::Symbol(renamed)));
        for (part_id, part) in &project.board.parts {
            if part.symbol == Some(id) {
                let mut renamed = part.clone();
                renamed.reference.clone_from(&reference);
                commands.push(Command::Replace(*part_id, Object::Part(renamed)));
            }
        }
    }
    commands
}

/// The letters a reference of this symbol starts with.
fn prefix_of(project: &Project, symbol: &PlacedSymbol) -> String {
    let library = symbol.lib.as_deref();
    let from_library = library.and_then(|lib| project.libraries.symbol(lib)?.prefix);
    from_library.unwrap_or_else(|| {
        let start = symbol
            .reference
            .trim_end_matches(|c: char| c == '?' || c.is_ascii_digit());
        match start {
            "" => "U".to_string(),
            _ => start.to_string(),
        }
    })
}
