//! Reading the lists of a file, one object each.

use std::collections::BTreeMap;
use std::collections::btree_map::{Entry, VacantEntry};

use uuid::Uuid;

use super::{FORMAT, FileError, Node, ParseError, Value};
use crate::utils::units::Point;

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

    /// Whether a label is there and was not taken yet.
    pub fn has(&self, label: &str) -> bool {
        self.labels.iter().any(|(_, name, _)| *name == label)
    }

    /// Takes a label with however many values follow it, if it is there.
    pub fn values(&mut self, label: &str) -> Option<(&'a Node<'a>, &'a [Node<'a>])> {
        let index = self.labels.iter().position(|(_, name, _)| *name == label)?;
        let (node, _, values) = self.labels.remove(index);
        Some((node, values))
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
