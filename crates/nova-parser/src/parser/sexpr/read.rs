//! Turning text into a tree.

use std::borrow::Cow;

use super::{MAX_DEPTH, Node, ParseError, Value};
use crate::utils::text::unquote;

/// Reads a text that holds exactly one expression.
///
/// A byte order mark at the start is skipped.
///
/// # Errors
///
/// Returns [`ParseError`] if the text is empty, a `(` or `"` is not closed, a
/// string has an unknown escape, lists nest deeper than [`MAX_DEPTH`], or
/// something follows the expression.
///
/// # Examples
///
/// ```
/// use nova_parser::parser::sexpr::{parse, write};
///
/// let node = parse("(solid   \"r.step\")")?;
/// assert_eq!(write(&node), "(solid \"r.step\")\n");
/// # Ok::<(), nova_parser::parser::sexpr::ParseError>(())
/// ```
pub fn parse(text: &str) -> Result<Node<'_>, ParseError> {
    let mut reader = Reader {
        rest: text.strip_prefix('\u{feff}').unwrap_or(text),
        line: 1,
        column: 1,
        items: Vec::new(),
    };
    reader.skip_space();
    let node = reader.node(0)?;
    reader.skip_space();
    if !reader.rest.is_empty() {
        return Err(reader.error("expected only one expression"));
    }
    Ok(node)
}

/// The part of a text still to be read, and the place where it starts.
///
/// Error messages are built only when something is wrong: this runs once per
/// node, and files have many.
struct Reader<'a> {
    rest: &'a str,
    line: usize,
    column: usize,
    /// Items of the lists that are still open, the innermost last. Shared, so
    /// that a list is allocated once, when it is complete.
    items: Vec<Node<'a>>,
}

impl<'a> Reader<'a> {
    /// Moves past `bytes` bytes that hold no line break, and returns them.
    fn take(&mut self, bytes: usize) -> &'a str {
        let (taken, rest) = self.rest.split_at(bytes);
        self.rest = rest;
        // Nearly all text is ASCII, where bytes are characters.
        self.column += if taken.is_ascii() {
            taken.len()
        } else {
            taken.chars().count()
        };
        taken
    }

    /// Moves past one ASCII character other than a line break.
    fn step(&mut self) {
        self.rest = &self.rest[1..];
        self.column += 1;
    }

    fn skip_space(&mut self) {
        while let Some(c) = self.rest.chars().next().filter(|c| c.is_whitespace()) {
            self.rest = &self.rest[c.len_utf8()..];
            if c == '\n' {
                self.line += 1;
                self.column = 1;
            } else {
                self.column += 1;
            }
        }
    }

    fn error(&self, message: &str) -> ParseError {
        ParseError {
            line: self.line,
            column: self.column,
            message: message.to_string(),
        }
    }

    fn node(&mut self, depth: usize) -> Result<Node<'a>, ParseError> {
        let (line, column) = (self.line, self.column);
        let value = match self.rest.bytes().next() {
            None => return Err(self.error("expected an expression")),
            Some(b')') => return Err(self.error("`)` without a matching `(`")),
            Some(b'"') => Value::Str(self.string()?),
            Some(b'(') => {
                if depth == MAX_DEPTH {
                    return Err(self.error("lists are nested too deeply"));
                }
                self.step();
                let start = self.items.len();
                loop {
                    self.skip_space();
                    match self.rest.bytes().next() {
                        Some(b')') => break,
                        Some(_) => {
                            let item = self.node(depth + 1)?;
                            self.items.push(item);
                        }
                        None => {
                            return Err(ParseError {
                                line,
                                column,
                                message: "this `(` is never closed".to_string(),
                            });
                        }
                    }
                }
                self.step();
                // Takes exactly the room this list needs.
                Value::List(self.items.drain(start..).collect())
            }
            Some(_) => Value::Atom(Cow::Borrowed(self.atom())),
        };
        Ok(Node {
            value,
            line,
            column,
        })
    }

    fn atom(&mut self) -> &'a str {
        let end = self
            .rest
            .find(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"'))
            .unwrap_or(self.rest.len());
        self.take(end)
    }

    fn string(&mut self) -> Result<Cow<'a, str>, ParseError> {
        // Find the closing quote. Looking at bytes is enough, because no byte
        // of a longer character equals `"`, `\` or a line break.
        let bytes = self.rest.as_bytes();
        let mut end = 1;
        let mut escaped = false;
        loop {
            match bytes.get(end) {
                None | Some(b'\n' | b'\r') => {
                    return Err(self.error("this string is not closed on its line"));
                }
                Some(b'"') => break,
                // A line break after a backslash still ends the line.
                Some(b'\\') if !matches!(bytes.get(end + 1), Some(b'\n' | b'\r')) => {
                    escaped = true;
                    end += 2;
                }
                Some(_) => end += 1,
            }
        }
        let text = if escaped {
            let text = unquote(&self.rest[..=end])
                .ok_or_else(|| self.error(r#"unknown escape; use \", \\, \n, \t or \r"#))?;
            self.take(end + 1);
            Cow::Owned(text)
        } else {
            // Without escapes the string is the text between the quotes.
            Cow::Borrowed(&self.take(end + 1)[1..end])
        };
        Ok(text)
    }
}
