//! The S-expression text of Nova design files.
//!
//! A `.nva_sym` or `.nva_fp` file (and later `.nva_sch` and `.nva_pcb`) is one
//! nested list:
//!
//! ```text
//! (footprint "R_0603"
//!   (format 1)
//!   (land 1 :smd :rect :at -0.825mm 0mm :size 0.8mm 0.95mm))
//! ```
//!
//! This module turns such text into a tree of [`Node`]s and back ([`parse`]
//! and [`write()`]), and helps the parser of each file type read a list
//! ([`Form`]).
//!
//! # Text rules
//!
//! - An **atom** is a run of characters other than spaces, `(`, `)` and `"`.
//! - A **string** is written in quotes and ends on the line where it starts.
//!   Its escapes are those of [`quote`](crate::utils::text::quote).
//! - There are no comments, and lists nest at most [`MAX_DEPTH`] deep.
//! - A file holds exactly one expression.
//!
//! # Layout
//!
//! A list with no lists inside is written on one line. Otherwise the items
//! before the first inner list share the first line, and every item from there
//! on has its own line, indented two more spaces. The same tree therefore
//! always gives the same text, which keeps version control diffs small.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::collections::btree_map::{Entry, VacantEntry};
use std::io;

use uuid::Uuid;

use crate::utils::parallel;
use crate::utils::text::{quote_into, unquote};
use crate::utils::units::{Point, format_deg, format_mm, parse_deg, parse_mm};

/// The deepest allowed nesting of lists. It keeps a damaged or hostile file
/// from exhausting the stack.
pub const MAX_DEPTH: usize = 64;

/// The file format version this program reads and writes, as in `(format 1)`.
pub const FORMAT: u32 = 1;

/// What a [`Node`] holds.
///
/// Text is borrowed where possible: from the file that was read, or from the
/// data being saved. Only a string with escapes needs memory of its own.
#[derive(Debug, Clone, PartialEq)]
pub enum Value<'a> {
    /// Unquoted text, such as `land`, `:at` or `0.8mm`.
    Atom(Cow<'a, str>),
    /// A quoted string, with its escapes already resolved.
    Str(Cow<'a, str>),
    /// The items between `(` and `)`.
    List(Vec<Node<'a>>),
}

/// One expression, with the place where it starts in the file.
///
/// Two nodes are equal if their values are equal, wherever they stand.
#[derive(Debug, Clone)]
pub struct Node<'a> {
    /// What the node holds.
    pub value: Value<'a>,
    /// Line number, from 1. It is 0 for a node built by the program.
    pub line: usize,
    /// Column in characters, from 1. It is 0 for a node built by the program.
    pub column: usize,
}

impl PartialEq for Node<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<'a> Node<'a> {
    fn is_list(&self) -> bool {
        matches!(self.value, Value::List(_))
    }

    fn built(value: Value<'a>) -> Self {
        Node {
            value,
            line: 0,
            column: 0,
        }
    }

    /// An unquoted word. It is written as given.
    pub fn atom(text: impl Into<Cow<'a, str>>) -> Self {
        Self::built(Value::Atom(text.into()))
    }

    /// A quoted string.
    pub fn string(text: impl Into<Cow<'a, str>>) -> Self {
        Self::built(Value::Str(text.into()))
    }

    /// A length in nanometers, written like `0.825mm`.
    pub fn length(nanometers: i64) -> Self {
        Self::atom(format_mm(nanometers))
    }

    /// An angle in millidegrees, written like `90deg`.
    pub fn angle(millidegrees: u32) -> Self {
        Self::atom(format_deg(millidegrees))
    }

    /// A label and a position, such as `:at 1mm 2mm`.
    pub fn point(label: &'a str, point: Point) -> [Node<'a>; 3] {
        [
            Self::atom(label),
            Self::length(point.x),
            Self::length(point.y),
        ]
    }

    /// A list that starts with the word `name`.
    pub fn list(name: &'a str, items: impl IntoIterator<Item = Node<'a>>) -> Self {
        let items = items.into_iter();
        let mut all = Vec::with_capacity(1 + items.size_hint().0);
        all.push(Self::atom(name));
        all.extend(items);
        Self::built(Value::List(all))
    }

    /// An error at the place of this node.
    pub fn error(&self, message: impl Into<String>) -> ParseError {
        ParseError {
            line: self.line,
            column: self.column,
            message: message.into(),
        }
    }

    /// The word of an atom.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if the node is a string or a list.
    pub fn as_atom(&self) -> Result<&str, ParseError> {
        match &self.value {
            Value::Atom(text) => Ok(text),
            _ => Err(self.error("expected a word without quotes")),
        }
    }

    /// The text of a quoted string.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if the node is an atom or a list.
    pub fn as_string(&self) -> Result<String, ParseError> {
        self.quoted().map(str::to_string)
    }

    /// Like [`Node::as_string`], without copying.
    fn quoted(&self) -> Result<&str, ParseError> {
        match &self.value {
            Value::Str(text) => Ok(text),
            _ => Err(self.error("expected a string in quotes")),
        }
    }

    /// A length such as `0.825mm`, in nanometers.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if the node is not a length in `mm`.
    pub fn as_length(&self) -> Result<i64, ParseError> {
        parse_mm(self.as_atom()?)
            .ok_or_else(|| self.error("expected a length such as `1.27mm`, at most 6 decimals"))
    }

    /// A length that must be more than zero, such as a width.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if the node is not such a length.
    pub fn as_positive_length(&self) -> Result<i64, ParseError> {
        let length = self.as_length()?;
        if length <= 0 {
            return Err(self.error("this length must be more than zero"));
        }
        Ok(length)
    }

    /// An angle such as `90deg`, in millidegrees.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if the node is not an angle below `360deg`.
    pub fn as_angle(&self) -> Result<u32, ParseError> {
        parse_deg(self.as_atom()?)
            .ok_or_else(|| self.error("expected an angle from `0deg` to below `360deg`"))
    }

    /// The identifier of an object: a UUID in quotes.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if the node is not a string holding a UUID.
    pub fn as_id(&self) -> Result<Uuid, ParseError> {
        Uuid::parse_str(self.quoted()?).map_err(|_| self.error("expected an ID, which is a UUID"))
    }
}

/// Why a text could not be read, and where.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("line {line}, column {column}: {message}")]
pub struct ParseError {
    /// Line number, from 1.
    pub line: usize,
    /// Column in characters, from 1.
    pub column: usize,
    /// What is wrong.
    pub message: String,
}

/// Errors of reading and saving an S-expression design file.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    /// Reading or writing the file failed.
    #[error("File I/O error: {0}")]
    Io(#[from] io::Error),

    /// The text is not a valid file of the expected type.
    #[error("{0}")]
    Parse(#[from] ParseError),

    /// The `(format …)` entry names a version this program does not know.
    #[error("Unsupported file format version: {0}")]
    UnsupportedVersion(String),

    /// The data to save would not make a readable file.
    #[error("Cannot save: {0}")]
    Invalid(String),
}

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

/// Writes a tree in the fixed layout described in the [module](self) text,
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
/// and a line break. The text is the same as [`write`] gives for the whole tree.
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

/// A word from a fixed set, such as a pin kind or a direction.
pub trait Keyword: Copy + 'static {
    /// Every value of the set.
    const ALL: &'static [Self];
    /// How the value is written in a file.
    fn as_str(self) -> &'static str;
}

/// Gives the words of an enum, which is defined with the data it belongs to.
/// A variant that is left out is a compile error.
macro_rules! keywords {
    ($name:ident { $($variant:ident => $text:literal,)+ }) => {
        impl $crate::parser::sexpr::Keyword for $name {
            const ALL: &'static [Self] = &[$(Self::$variant,)+];

            fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text,)+
                }
            }
        }
    };
}
pub(crate) use keywords;

/// A list split into its parts, for reading one object of a file.
///
/// ```text
/// (pin 1 :passive :name "A" :at 0mm 3mm)
///  |   |          |---------|
///  |   values     labels, each followed by its values
///  name
/// ```
///
/// Inner lists come last. Parts are taken out one by one, and [`Form::finish`]
/// reports anything that was not taken. A misspelled label is therefore an
/// error, never silently dropped when the file is saved again.
pub struct Form<'a> {
    node: &'a Node<'a>,
    name: &'a str,
    values: &'a [Node<'a>],
    labels: Vec<Labelled<'a>>,
    lists: &'a [Node<'a>],
}

/// A label, its word, and the values that follow it.
type Labelled<'a> = (&'a Node<'a>, &'a str, &'a [Node<'a>]);

impl<'a> Form<'a> {
    /// Splits a list that starts with a word.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if `node` is not such a list, a label is given
    /// twice, or a value follows an inner list.
    pub fn new(node: &'a Node<'a>) -> Result<Self, ParseError> {
        let Value::List(items) = &node.value else {
            return Err(node.error("expected a list"));
        };
        let Some((head, rest)) = items.split_first() else {
            return Err(node.error("empty list"));
        };
        let name = head.as_atom()?;

        // The parts are consecutive, so they are slices of the items and
        // nothing is copied.
        let is_label = |item: &Node| matches!(&item.value, Value::Atom(a) if a.starts_with(':'));
        let first_list = rest.iter().position(Node::is_list).unwrap_or(rest.len());
        let (plain, lists) = rest.split_at(first_list);
        let first_label = plain.iter().position(is_label).unwrap_or(plain.len());
        let (values, mut remaining) = plain.split_at(first_label);

        let count = remaining.iter().filter(|item| is_label(item)).count();
        let mut labels: Vec<Labelled> = Vec::with_capacity(count);
        while let Some((label, after)) = remaining.split_first() {
            let word = label.as_atom()?;
            if labels.iter().any(|(_, seen, _)| *seen == word) {
                return Err(label.error(format!("`{word}` is given twice")));
            }
            let end = after.iter().position(is_label).unwrap_or(after.len());
            labels.push((label, word, &after[..end]));
            remaining = &after[end..];
        }
        if let Some(item) = lists.iter().find(|item| !item.is_list()) {
            return Err(item.error("values must come before the inner lists"));
        }
        Ok(Form {
            node,
            name,
            values,
            labels,
            lists,
        })
    }

    /// The word the list starts with.
    pub fn name(&self) -> &'a str {
        self.name
    }

    /// An error at the place of the whole list.
    pub fn error(&self, message: impl Into<String>) -> ParseError {
        self.node.error(message)
    }

    /// Takes the next unlabelled value. `what` names it in the error.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if no value is left.
    pub fn value(&mut self, what: &str) -> Result<&'a Node<'a>, ParseError> {
        let Some((first, others)) = self.values.split_first() else {
            return Err(self.error(format!("`{}` needs {what}", self.name)));
        };
        self.values = others;
        Ok(first)
    }

    /// Takes all unlabelled values that are left.
    pub fn rest(&mut self) -> &'a [Node<'a>] {
        std::mem::take(&mut self.values)
    }

    /// Takes a label and its `N` values, if the label is there.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if the label has another number of values.
    pub fn optional<const N: usize>(
        &mut self,
        label: &str,
    ) -> Result<Option<&'a [Node<'a>; N]>, ParseError> {
        let Some(index) = self.labels.iter().position(|(_, name, _)| *name == label) else {
            return Ok(None);
        };
        let (node, _, values) = self.labels.remove(index);
        <&[Node; N]>::try_from(values)
            .map(Some)
            .map_err(|_| node.error(format!("`{label}` takes {N} value(s)")))
    }

    /// Takes a label that must be there, and its `N` values.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if the label is missing or has another number of
    /// values.
    pub fn required<const N: usize>(
        &mut self,
        label: &str,
    ) -> Result<&'a [Node<'a>; N], ParseError> {
        self.optional(label)?
            .ok_or_else(|| self.error(format!("`{}` needs `{label}`", self.name)))
    }

    /// Takes a label that may give a string, such as `:about "…"`.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if the label is not followed by one string.
    pub fn optional_string(&mut self, label: &str) -> Result<Option<String>, ParseError> {
        self.optional::<1>(label)?
            .map(|[value]| value.as_string())
            .transpose()
    }

    /// Takes a label that must give a string, such as `:ref "R1"`.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if the label is missing or not followed by one
    /// string.
    pub fn required_string(&mut self, label: &str) -> Result<String, ParseError> {
        let [value] = self.required(label)?;
        value.as_string()
    }

    /// Takes a label followed by a word of the set `K`, such as `:side top`.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if the label is missing or not followed by one of
    /// the words.
    pub fn word<K: Keyword>(&mut self, label: &str) -> Result<K, ParseError> {
        let [node] = self.required(label)?;
        let text = node.as_atom()?;
        K::ALL
            .iter()
            .copied()
            .find(|k| k.as_str() == text)
            .ok_or_else(|| {
                let words: Vec<_> = K::ALL.iter().map(|k| k.as_str()).collect();
                node.error(format!("`{label}` is one of {}", words.join(", ")))
            })
    }

    /// Takes a label that gives a position, such as `:at 1mm 2mm`.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if the label is missing or not followed by two
    /// lengths.
    pub fn point(&mut self, label: &str) -> Result<Point, ParseError> {
        let [x, y] = self.required(label)?;
        Ok(Point {
            x: x.as_length()?,
            y: y.as_length()?,
        })
    }

    /// Takes the one word of the set `K` that stands alone, such as `:smd`.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if none of the words is there, or one is followed
    /// by a value.
    pub fn flag<K: Keyword>(&mut self) -> Result<K, ParseError> {
        for &keyword in K::ALL {
            if self.optional::<0>(keyword.as_str())?.is_some() {
                return Ok(keyword);
            }
        }
        let words: Vec<_> = K::ALL.iter().map(|k| k.as_str()).collect();
        Err(self.error(format!("`{}` needs one of {}", self.name, words.join(", "))))
    }

    /// Ends the reading of values and labels, and returns the inner lists.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if a value or label was not taken.
    pub fn finish(self) -> Result<&'a [Node<'a>], ParseError> {
        if let Some(value) = self.values.first() {
            return Err(value.error(format!("unexpected value in `{}`", self.name)));
        }
        if let Some((node, label, _)) = self.labels.first() {
            return Err(node.error(format!("unexpected `{label}` in `{}`", self.name)));
        }
        Ok(self.lists)
    }

    /// Like [`Form::finish`], for an object that holds no inner lists.
    ///
    /// # Errors
    ///
    /// Returns [`ParseError`] if anything was not taken.
    pub fn end(self) -> Result<(), ParseError> {
        match self.finish()?.first() {
            Some(list) => Err(list.error("unexpected list")),
            None => Ok(()),
        }
    }
}

/// Opens the outer list of a file: checks its name and `(format 1)`, and
/// returns it with its other inner lists.
///
/// The version is checked before anything else is interpreted, so that a newer
/// file is reported as such and not as a mistake.
pub(crate) fn open_file<'a>(
    root: &'a Node<'a>,
    name: &str,
) -> Result<(Form<'a>, Vec<&'a Node<'a>>), FileError> {
    let mut form = Form::new(root)?;
    if form.name != name {
        let found = form.name;
        return Err(root
            .error(format!("expected `({name} …)`, found `({found} …)`"))
            .into());
    }
    let lists = std::mem::take(&mut form.lists);
    let Some(index) = lists
        .iter()
        .position(|list| Form::new(list).is_ok_and(|f| f.name == "format"))
    else {
        return Err(root.error("`(format 1)` is missing").into());
    };
    let mut format = Form::new(&lists[index])?;
    let version = format.value("a version number")?.as_atom()?;
    if version != FORMAT.to_string() {
        return Err(FileError::UnsupportedVersion(version.to_string()));
    }
    format.end()?;
    let others = lists[..index].iter().chain(&lists[index + 1..]).collect();
    Ok((form, others))
}

/// Stores a part that may appear only once.
pub(crate) fn set_once<T>(slot: &mut Option<T>, value: T, node: &Node) -> Result<(), ParseError> {
    match slot.replace(value) {
        Some(_) => Err(node.error("this may be given only once")),
        None => Ok(()),
    }
}

/// The place in `map` for an object whose ID is given by `node`. `taken` says
/// whether the ID is already used by another kind of object.
pub(crate) fn vacant_id<'m, V>(
    map: &'m mut BTreeMap<Uuid, V>,
    node: &Node,
    taken: impl FnOnce(&Uuid) -> bool,
) -> Result<VacantEntry<'m, Uuid, V>, ParseError> {
    let id = node.as_id()?;
    match map.entry(id) {
        Entry::Vacant(slot) if !taken(&id) => Ok(slot),
        _ => Err(node.error(format!("the ID {id} is used twice"))),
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
