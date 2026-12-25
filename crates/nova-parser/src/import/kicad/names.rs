//! The names of nets as KiCad writes them.

use super::symbols::without_overbars;
use super::word;
use crate::import::build::clean;
use crate::parser::sexpr::{Node, ParseError};

/// The name of a label, a sheet pin or a net.
pub(super) fn net_name(node: &Node, items: &[Node]) -> Result<String, ParseError> {
    let name = items.first().and_then(word).map(plain_name);
    name.filter(|name| !name.is_empty())
        .ok_or_else(|| node.error("a label needs a name"))
}

/// A name without the marks KiCad writes for some characters.
pub(super) fn plain_name(name: &str) -> String {
    let mut name = clean(name);
    for (mark, character) in [
        ("{slash}", "/"),
        ("{backslash}", "\\"),
        ("{dblquote}", "\""),
        ("{quote}", "'"),
        ("{lt}", "<"),
        ("{gt}", ">"),
        ("{colon}", ":"),
        ("{bar}", "|"),
        ("{comma}", ","),
        ("{space}", " "),
        ("{dollar}", "$"),
        ("{tab}", " "),
        ("{return}", " "),
        ("{brace}", "{"),
    ] {
        if name.contains(mark) {
            name = name.replace(mark, character);
        }
    }
    without_overbars(&name)
}

/// The name that a net of the board has on the schematic. In front of those
/// that are not global KiCad writes the way to their sheet, which starts with
/// a `/`.
pub(super) fn board_net_name(name: &str) -> String {
    plain_name(name.strip_prefix('/').unwrap_or(name))
}

/// The name that something of a sheet has in the whole design.
pub(super) fn scoped(scope: &str, name: &str) -> String {
    match scope {
        "" => name.to_string(),
        _ => format!("{scope}/{name}"),
    }
}
