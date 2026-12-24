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

mod form;
mod read;
mod write;

use std::borrow::Cow;
use std::io;

use uuid::Uuid;

use crate::utils::units::{Point, format_deg, format_mm, parse_deg, parse_mm};

pub use form::{Form, Keyword};
pub(crate) use form::{keywords, open_file, set_once, vacant_id};
pub use read::parse;
pub use write::write;
pub(crate) use write::{check_written, document_start, write_line, write_lines};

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
