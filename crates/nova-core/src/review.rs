//! Going through what a check found: what is fine as it is, and how bad the
//! rest is in this design.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::check::{check_board, check_schematic, keep_one_each};
use crate::erc::erc_of;
use crate::whole::{Whole, short, whole};
use crate::{Board, Exception, Finding, Id, Level, Levels, Project};

/// Something that a check found.
pub trait Found {
    /// The name of the rule that it is against.
    fn rule(&self) -> &'static str;

    /// How bad that is if the design says nothing about it.
    fn level(&self) -> Level;

    /// The objects that tell it from others of the same rule.
    fn about(&self) -> BTreeSet<Id>;

    /// What is wrong, to show to the user.
    fn message(&self) -> &str;
}

impl Found for Finding {
    fn rule(&self) -> &'static str {
        self.kind.name()
    }

    fn level(&self) -> Level {
        self.kind.level()
    }

    fn about(&self) -> BTreeSet<Id> {
        self.ids.iter().copied().collect()
    }

    fn message(&self) -> &str {
        &self.message
    }
}

/// What a check found, sorted by what a design says about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Review<T> {
    /// What has to be looked at, and how bad it is: errors come first, and
    /// else it is as the check found it.
    pub open: Vec<(Level, T)>,
    /// What is fine as it is, with the ID of the [`Exception`] that says so.
    pub accepted: Vec<(Id, T)>,
    /// The exceptions for what is not found any more, and what they are about.
    /// They can go.
    pub unused: Vec<(Id, String)>,
}

impl<T: Found> Review<T> {
    /// Sorts what a check found. An exception is for one finding, so another
    /// one just like it stays open.
    ///
    /// `name_of` says what an object is called in a message. It has to be the
    /// same as for [`Exception::new`].
    pub fn new<'a>(
        found: Vec<T>,
        exceptions: &BTreeMap<Id, Exception>,
        levels: &Levels,
        name_of: impl Fn(Id) -> Option<&'a str>,
    ) -> Self {
        let (mut review, left) = Review::sorted(found, exceptions, levels, &name_of);
        let is_off = |rule: &str| matches!(levels.get(rule), Some(None));
        let unused = left.into_iter();
        let unused = unused.filter(|(_, exception)| !is_off(&exception.rule));
        let unused = unused.map(|(id, exception)| (id, exception.text(&name_of)));
        review.unused = unused.collect();
        review.unused.sort_unstable();
        review
    }

    /// The same, but with the exceptions that nothing was found for apart, in
    /// no order.
    fn sorted<'a, 'e>(
        found: Vec<T>,
        exceptions: &'e BTreeMap<Id, Exception>,
        levels: &Levels,
        name_of: impl Fn(Id) -> Option<&'a str>,
    ) -> (Self, Vec<(Id, &'e Exception)>) {
        // The exceptions that nothing was found for yet, by what they are
        // about, so that not each one is looked at for each finding.
        let mut left: HashMap<&BTreeSet<Id>, Vec<(Id, &Exception)>> = HashMap::new();
        for (id, exception) in exceptions {
            let alike = left.entry(&exception.about).or_default();
            alike.push((*id, exception));
        }
        let mut take_exception = |found: &T| {
            let about = found.about();
            let left = left.get_mut(&about).filter(|left| !left.is_empty())?;
            let says = without_names(found.message(), &about, &name_of);
            let is_for = |it: &Exception| it.rule == found.rule() && it.says == says;
            let at = left.iter().position(|(_, it)| is_for(it))?;
            Some(left.remove(at).0)
        };
        let mut review = Review {
            open: Vec::new(),
            accepted: Vec::new(),
            unused: Vec::new(),
        };
        for found in found {
            match (level_in(levels, &found), take_exception(&found)) {
                (None, _) => {}
                (Some(_), Some(exception)) => review.accepted.push((exception, found)),
                (Some(level), None) => review.open.push((level, found)),
            }
        }
        review.open.sort_by_key(|(level, _)| *level);
        (review, left.into_values().flatten().collect())
    }

    /// The findings that are errors and not fine as they are.
    pub fn errors(&self) -> impl Iterator<Item = &T> {
        let errors = self.open.iter();
        let errors = errors.take_while(|(level, _)| *level == Level::Error);
        errors.map(|(_, found)| found)
    }
}

/// How bad a finding is in a design, or `None` if nobody wants to know.
fn level_in(levels: &Levels, found: &impl Found) -> Option<Level> {
    let known = levels.get(found.rule()).copied();
    known.unwrap_or_else(|| Some(found.level()))
}

impl Exception {
    /// Says that a finding is fine as it is, and why. `name_of` says what an
    /// object is called in its message.
    pub fn new<'a>(
        found: &impl Found,
        note: impl Into<String>,
        name_of: impl Fn(Id) -> Option<&'a str>,
    ) -> Self {
        let about = found.about();
        Exception {
            rule: found.rule().to_string(),
            says: without_names(found.message(), &about, name_of),
            about,
            note: note.into(),
        }
    }

    /// What the finding says, with what the objects are called now.
    pub fn text<'a>(&self, name_of: impl Fn(Id) -> Option<&'a str>) -> String {
        let about: Vec<Id> = self.about.iter().copied().collect();
        let mut text = String::with_capacity(self.says.len());
        let mut rest = &*self.says;
        // What is put in is not looked at again, as a name can have such
        // numbers too.
        while let Some((before, after)) = rest.split_once('{') {
            text += before;
            let digits = after.trim_start_matches(|letter: char| letter.is_ascii_digit());
            let number = after[..after.len() - digits.len()].parse::<usize>();
            let id = number
                .ok()
                .and_then(|number| about.get(number.checked_sub(1)?));
            match (id, digits.strip_prefix('}')) {
                (Some(id), Some(after)) => {
                    text += name_of(*id).map_or("?", short);
                    rest = after;
                }
                _ => {
                    text.push('{');
                    rest = after;
                }
            }
        }
        text + rest
    }
}

/// A message with the numbers of objects instead of what they are called.
fn without_names<'a>(
    message: &str,
    about: &BTreeSet<Id>,
    name_of: impl Fn(Id) -> Option<&'a str>,
) -> String {
    let names = (1..).zip(about).filter_map(|(number, id)| {
        let name = name_of(*id).filter(|name| !name.is_empty())?;
        Some((number, name))
    });
    let mut names: Vec<(usize, &str)> = names.collect();
    // `R1` may be a part of the name of a block with parts.
    names.sort_by_key(|(_, name)| Reverse(name.len()));
    let is_in_word = |letter: Option<char>| letter.is_some_and(|it| it.is_alphanumeric());
    let mut text = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(letter) = rest.chars().next() {
        let is_start = !is_in_word(text.chars().next_back());
        let found = names
            .iter()
            .filter(|_| is_start)
            .find_map(|(number, name)| {
                let after = rest.strip_prefix(name)?;
                (!is_in_word(after.chars().next())).then_some((number, after))
            });
        match found {
            Some((number, after)) => {
                text += &format!("{{{number}}}");
                rest = after;
            }
            None => {
                text.push(letter);
                rest = &rest[letter.len_utf8()..];
            }
        }
    }
    text
}

/// What symbols and blocks are called. A unit is called as its symbol.
fn names_in<'a>(whole: &'a Whole) -> impl Fn(Id) -> Option<&'a str> {
    move |id| {
        let unit = whole.schematic.units.get(&id);
        let symbol = unit.map_or(id, |unit| unit.symbol);
        let symbol = whole.schematic.symbols.get(&symbol);
        let block = || whole.schematic.blocks.get(&id);
        let name = symbol.map(|symbol| &symbol.reference);
        name.or_else(|| Some(&block()?.name)).map(String::as_str)
    }
}

/// What the parts of a board are called in what is found on it. See
/// [`Exception::new`].
pub fn names_on<'a>(board: &'a Board) -> impl Fn(Id) -> Option<&'a str> {
    move |id| Some(&*board.parts.get(&id)?.reference)
}

/// Finds what is wrong with the schematic, as [`erc`](crate::erc()), and sorts
/// it by what the schematic says about it.
///
/// # Examples
///
/// ```
/// use nova_core::{Project, review_erc};
///
/// assert!(review_erc(&Project::default()).open.is_empty());
/// ```
pub fn review_erc(project: &Project) -> Review<Finding> {
    let whole = whole(&project.schematic);
    let found = erc_of(&whole, &project.libraries);
    let schematic = &project.schematic;
    let (exceptions, levels) = (&schematic.exceptions, &schematic.levels);
    Review::new(found, exceptions, levels, names_in(&whole))
}

/// Says that something [`review_erc`] found is fine as it is, and why.
pub fn erc_exception(project: &Project, finding: &Finding, note: impl Into<String>) -> Exception {
    Exception::new(finding, note, names_in(&whole(&project.schematic)))
}

/// Finds the mistakes in a design, as [`check_design`](crate::check_design),
/// and sorts them by what the schematic and the board say about them. As other
/// checks find more, no exceptions are said to be unused.
pub fn review_design(project: &Project) -> Review<Finding> {
    let (schematic, board) = (&project.schematic, &project.board);
    let whole = whole(schematic);
    let mut found = Vec::new();
    check_schematic(&whole, &project.libraries, &mut found);
    keep_one_each(&whole, &mut found);
    let (exceptions, levels) = (&schematic.exceptions, &schematic.levels);
    let (mut review, _) = Review::sorted(found, exceptions, levels, names_in(&whole));

    let (exceptions, levels) = (&board.exceptions, &board.rules.levels);
    let found = check_board(project);
    let (on_board, _) = Review::sorted(found, exceptions, levels, names_on(board));
    review.open.extend(on_board.open);
    review.open.sort_by_key(|(level, _)| *level);
    review.accepted.extend(on_board.accepted);
    review
}
