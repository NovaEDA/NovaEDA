//! Turning a tree into text.

use super::{FORMAT, FileError, Node, Value};
use crate::utils::parallel;
use crate::utils::text::quote_into;

/// Writes a tree in the fixed layout described in the [module](super) text,
/// ending with a line break.
///
/// Strings are escaped. Atoms are written as given, so an atom that is empty
/// or contains a space, bracket or quote does not read back as one atom.
pub fn write(node: &Node) -> String {
    let mut text = String::new();
    write_node(node, 0, &mut text);
    text.push('\n');
    text
}

/// Items that one thread writes at a time.
const ITEMS_PER_CHUNK: usize = 1_000;

/// The start of a document such as `(schematic (format 1) …)`, for files with
/// many items. Add the items with [`write_line`] or [`write_lines`], then `)`
/// and a line break. The text is the same as [`write()`] gives for the whole tree.
pub(crate) fn document_start(name: &str) -> String {
    format!("({name}\n  (format {FORMAT})")
}

/// Appends an item of the outermost list on a line of its own.
pub(crate) fn write_line(item: &Node, out: &mut String) {
    out.push_str("\n  ");
    write_node(item, 1, out);
}

/// Appends a line for each item. Many items are turned into text on all
/// processors, a chunk at a time.
pub(crate) fn write_lines<'a, T: Sync>(
    items: &[T],
    node: impl Fn(&T) -> Node<'a> + Sync,
    out: &mut String,
) {
    let chunks: Vec<&[T]> = items.chunks(ITEMS_PER_CHUNK).collect();
    let texts = parallel::map(&chunks, usize::MAX, |chunk| {
        let mut text = String::new();
        for item in *chunk {
            write_line(&node(item), &mut text);
        }
        text
    });
    out.reserve(texts.iter().map(String::len).sum());
    out.extend(texts);
}

fn write_node(node: &Node, depth: usize, out: &mut String) {
    match &node.value {
        Value::Atom(atom) => out.push_str(atom),
        Value::Str(text) => quote_into(text, out),
        Value::List(items) => {
            out.push('(');
            let first_list = items.iter().position(Node::is_list);
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    if first_list.is_some_and(|first| index >= first) {
                        out.push('\n');
                        out.extend(std::iter::repeat_n("  ", depth + 1));
                    } else {
                        out.push(' ');
                    }
                }
                write_node(item, depth + 1, out);
            }
            out.push(')');
        }
    }
}

/// Returns `text` if it reads back as `original`.
///
/// Every save goes through this, so a file that cannot be loaded again, or
/// that would load differently, is never written.
pub(crate) fn check_written<T: PartialEq>(
    text: String,
    original: &T,
    read: impl FnOnce(&str) -> Result<T, FileError>,
) -> Result<String, FileError> {
    match read(&text) {
        Ok(read) if read == *original => Ok(text),
        Ok(_) => Err(FileError::Invalid(
            "the file would not read back the same".to_string(),
        )),
        Err(FileError::Parse(error)) => Err(FileError::Invalid(error.message)),
        Err(error) => Err(error),
    }
}
