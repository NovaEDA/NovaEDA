//! Reference designators: the names of parts, such as `R1`, `C12` or `U3`.
//!
//! A designator is a **prefix** that tells the kind of part (`R` for
//! resistors, taken from the symbol's `:prefix`) followed by a **number**.
//! These helpers are meant for numbering parts and for showing them in the
//! order people expect.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// Splits a designator into its prefix and number.
///
/// The number is the run of digits at the end. Leading zeros are accepted,
/// so `"R007"` is number 7.
///
/// Returns `None` if there is no prefix (`"12"`), no number at the end
/// (`"R"`, `"R?"`, `"U3A"`), or the number does not fit in a `u32`.
///
/// # Examples
///
/// ```
/// use nova_core::reference::split_reference;
///
/// assert_eq!(split_reference("R12"), Some(("R", 12)));
/// assert_eq!(split_reference("R?"), None); // not numbered yet
/// ```
pub fn split_reference(reference: &str) -> Option<(&str, u32)> {
    let prefix = reference.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &reference[prefix.len()..];
    if prefix.is_empty() {
        return None;
    }
    // Parsing fails for an empty string, so "R" gives `None` here.
    Some((prefix, digits.parse().ok()?))
}

/// Returns the first unused designator that starts with `prefix`.
///
/// `used` is every designator already in the design. Gaps are filled: with
/// `R1`, `R2` and `R4` in use, the next one is `R3`. Numbering starts at 1.
///
/// The prefix must match exactly, so `RV1` does not take a number from `R`.
/// Entries that [`split_reference`] cannot read, such as `R?`, are ignored.
///
/// When numbering several parts at once, add each result to `used` before
/// asking for the next, or the same designator is returned again.
///
/// # Examples
///
/// ```
/// use nova_core::reference::next_reference;
///
/// assert_eq!(next_reference("R", ["R1", "R2", "R4", "C7"]), "R3");
/// assert_eq!(next_reference("D", []), "D1");
/// ```
pub fn next_reference<'a>(prefix: &str, used: impl IntoIterator<Item = &'a str>) -> String {
    let mut taken: Vec<u32> = used
        .into_iter()
        .filter_map(split_reference)
        .filter_map(|(p, number)| (p == prefix).then_some(number))
        .collect();
    // Sorted, so that the first gap is found in one pass. Designators are
    // often listed in order already, which makes sorting nearly free.
    taken.sort_unstable();

    // Wider than `u32`, so that adding one cannot overflow.
    let mut free: u64 = 1;
    for number in taken {
        match u64::from(number).cmp(&free) {
            Ordering::Equal => free += 1,
            Ordering::Greater => break,
            // A number seen twice, or 0, which is never handed out.
            Ordering::Less => {}
        }
    }
    format!("{prefix}{free}")
}

/// The designators of a design, to hand out many new ones.
///
/// It gives the same ones as calling [`next_reference`] for each, but does
/// not look through the whole design every time.
///
/// # Examples
///
/// ```
/// use nova_core::reference::FreeReferences;
///
/// let mut free = FreeReferences::new(["R1", "R3"]);
/// assert_eq!(free.take("R"), "R2");
/// assert_eq!(free.take("R"), "R4");
/// ```
#[derive(Debug, Clone, Default)]
pub struct FreeReferences {
    used: HashSet<String>,
    /// The numbers in use with each prefix.
    numbers: HashMap<String, HashSet<u32>>,
    /// The number to try next for each prefix. All below it are in use.
    next: HashMap<String, u64>,
    /// The number to try first.
    first: u32,
}

impl FreeReferences {
    /// Starts with the designators that are in use.
    pub fn new<'a>(used: impl IntoIterator<Item = &'a str>) -> Self {
        let mut free = FreeReferences::default();
        for reference in used {
            free.add(reference);
        }
        free
    }

    /// Marks a designator as used. Returns whether it was free.
    pub fn add(&mut self, reference: &str) -> bool {
        if self.used.contains(reference) {
            return false;
        }
        self.used.insert(reference.to_string());
        if let Some((prefix, number)) = split_reference(reference) {
            match self.numbers.get_mut(prefix) {
                Some(numbers) => numbers.insert(number),
                None => {
                    let numbers = HashSet::from([number]);
                    self.numbers.insert(prefix.to_string(), numbers).is_none()
                }
            };
        }
        true
    }

    /// Hands out numbers from this one on, for every prefix.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::reference::FreeReferences;
    ///
    /// let mut free = FreeReferences::new(["R100"]);
    /// free.begin_at(100);
    /// assert_eq!(free.take("R"), "R101");
    /// ```
    pub fn begin_at(&mut self, first: u32) {
        self.first = first;
        self.next.clear();
    }

    /// Hands out the first free designator that starts with `prefix`.
    pub fn take(&mut self, prefix: &str) -> String {
        let number = self.next.get(prefix).copied();
        let mut number = number.unwrap_or(u64::from(self.first.max(1)));
        loop {
            let reference = format!("{prefix}{number}");
            number += 1;
            // `R007` takes the number 7, although `R7` is another text.
            let is_taken = split_reference(&reference).is_some_and(|(prefix, number)| {
                (self.numbers.get(prefix)).is_some_and(|numbers| numbers.contains(&number))
            });
            if !is_taken && self.add(&reference) {
                self.next.insert(prefix.to_string(), number);
                return reference;
            }
        }
    }
}

/// What to call one unit of a part: `U1A` for the unit `A`, and `U1.IO` for one
/// with a longer name. Without a unit it is the reference.
///
/// # Examples
///
/// ```
/// use nova_core::reference::unit_reference;
///
/// assert_eq!(unit_reference("U1", Some("B")), "U1B");
/// assert_eq!(unit_reference("U1", Some("PWR")), "U1.PWR");
/// assert_eq!(unit_reference("R1", None), "R1");
/// ```
pub fn unit_reference(reference: &str, unit: Option<&str>) -> String {
    let is_letter = |unit: &str| unit.len() == 1 && unit.starts_with(char::is_alphabetic);
    match unit {
        None => reference.to_string(),
        Some(unit) if is_letter(unit) => format!("{reference}{unit}"),
        Some(unit) => format!("{reference}.{unit}"),
    }
}

/// The usual name of a unit by its place, counted from 0: `A` to `Z`, and then
/// `AA`, `AB` and so on.
///
/// # Examples
///
/// ```
/// use nova_core::reference::unit_letters;
///
/// assert_eq!([0, 25, 26, 27].map(unit_letters), ["A", "Z", "AA", "AB"]);
/// ```
pub fn unit_letters(index: usize) -> String {
    let last = char::from(b'A' + (index % 26) as u8);
    match index / 26 {
        0 => last.to_string(),
        before => format!("{}{last}", unit_letters(before - 1)),
    }
}

/// Compares two names, treating runs of digits as numbers.
///
/// Plain string order puts `R10` before `R2`. This order puts `R2` first,
/// which is what a parts list or a search result should show. It works for
/// any name, not only designators.
///
/// Text between numbers is compared as usual (upper case before lower case).
/// Names that differ only in leading zeros, such as `R01` and `R1`, are
/// ordered as plain strings, so two different names are never equal and a
/// sorted list always comes out the same.
///
/// # Examples
///
/// ```
/// use nova_core::reference::natural_cmp;
///
/// let mut names = ["R10", "R2", "R1"];
/// names.sort_by(|a, b| natural_cmp(a, b));
/// assert_eq!(names, ["R1", "R2", "R10"]);
/// ```
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut left, mut right) = (a, b);
    while !left.is_empty() && !right.is_empty() {
        let (x, left_rest) = split_run(left);
        let (y, right_rest) = split_run(right);
        let is_number = |run: &str| run.starts_with(|c: char| c.is_ascii_digit());
        let order = if is_number(x) && is_number(y) {
            // Compared as text, so that a number of any length works: without
            // leading zeros, the longer number is the larger one.
            let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
            x.len().cmp(&y.len()).then_with(|| x.cmp(y))
        } else {
            x.cmp(y)
        };
        if order != Ordering::Equal {
            return order;
        }
        (left, right) = (left_rest, right_rest);
    }
    // The name with nothing left comes first.
    left.len().cmp(&right.len()).then_with(|| a.cmp(b))
}

/// Splits off the leading run of digits, or of non-digits.
fn split_run(text: &str) -> (&str, &str) {
    let digits = text.starts_with(|c: char| c.is_ascii_digit());
    let end = text
        .find(|c: char| c.is_ascii_digit() != digits)
        .unwrap_or(text.len());
    text.split_at(end)
}
