//! Pins of a placed symbol that have changed places.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::reference::natural_cmp;
use crate::{Pin, Shape, SymbolInfo};

/// Which pins of a symbol are where its library draws others, such as the
/// inputs of a gate that were exchanged to lead tracks better. Every place still
/// has one pin and every pin one place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Swaps {
    /// The pin that is where the library has another one, by the number of
    /// that.
    there: BTreeMap<String, String>,
}

impl Swaps {
    /// Whether every pin is where the library has it.
    pub fn is_empty(&self) -> bool {
        self.there.is_empty()
    }

    /// The pin that is where the library has this one.
    pub fn at<'a>(&'a self, place: &'a str) -> &'a str {
        self.there.get(place).map_or(place, String::as_str)
    }

    /// Lets two pins change places.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::Swaps;
    ///
    /// let mut swaps = Swaps::default();
    /// swaps.swap("1", "2");
    /// assert_eq!((swaps.at("1"), swaps.at("2"), swaps.at("3")), ("2", "1", "3"));
    /// swaps.swap("2", "1");
    /// assert!(swaps.is_empty());
    /// ```
    pub fn swap(&mut self, one: &str, other: &str) {
        let [here, there] = [one, other].map(|pin| self.place_of(pin).to_string());
        for (place, pin) in [(here, other), (there, one)] {
            match place == pin {
                true => self.there.remove(&place),
                false => self.there.insert(place, pin.to_string()),
            };
        }
    }

    /// Where the library has the pin that is where a pin is now.
    fn place_of<'a>(&'a self, pin: &'a str) -> &'a str {
        let mut there = self.there.iter();
        there
            .find(|(_, known)| *known == pin)
            .map_or(pin, |(place, _)| place)
    }

    /// The pins that have changed places among each other. In each row, every
    /// pin is where the library has the one before it, and the first where it
    /// has the last.
    pub fn rows(&self) -> Vec<Vec<&str>> {
        let mut seen = BTreeSet::new();
        let mut places: Vec<&str> = self.there.keys().map(String::as_str).collect();
        places.sort_by(|a, b| natural_cmp(a, b));
        let rows = places.into_iter().filter_map(|first| {
            let mut row = Vec::new();
            let mut pin = first;
            while seen.insert(pin) {
                row.push(pin);
                pin = self.at(pin);
            }
            (!row.is_empty()).then_some(row)
        });
        rows.collect()
    }

    /// Adds a row as from [`Swaps::rows`]. Returns `false` and does nothing if
    /// it has fewer than two pins, or one that is in a row already.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::Swaps;
    ///
    /// let row = |pins: &[&str]| pins.iter().map(|pin| pin.to_string()).collect();
    /// let mut swaps = Swaps::default();
    /// assert!(swaps.add_row(row(&["1", "2", "3"])));
    /// assert!(!swaps.add_row(row(&["3", "4"])));
    /// assert_eq!(swaps.rows(), [["1", "2", "3"]]);
    /// ```
    pub fn add_row(&mut self, row: Vec<String>) -> bool {
        let known: BTreeSet<&String> = row.iter().collect();
        let is_new = |pin: &String| !self.there.contains_key(pin);
        if row.len() < 2 || known.len() < row.len() || !row.iter().all(is_new) {
            return false;
        }
        let mut after = row.clone();
        after.rotate_left(1);
        self.there.extend(row.into_iter().zip(after));
        true
    }

    /// Takes the rows out that have pins which a symbol does not have.
    pub fn fit(&mut self, symbol: &SymbolInfo) {
        if self.is_empty() {
            return;
        }
        let pins: BTreeSet<&str> = symbol.pins().map(|pin| pin.number.as_str()).collect();
        let mut fitting = Swaps::default();
        for row in self.rows() {
            if row.iter().all(|pin| pins.contains(pin)) {
                fitting.add_row(row.into_iter().map(str::to_string).collect());
            }
        }
        *self = fitting;
    }
}

/// Such as `1 2, 5 7 6`.
impl fmt::Display for Swaps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rows: Vec<String> = self.rows().iter().map(|row| row.join(" ")).collect();
        f.write_str(&rows.join(", "))
    }
}

impl SymbolInfo {
    /// The symbol with pins that have changed places. Rows with pins that it
    /// does not have do not count.
    pub fn swapped(&self, swaps: &Swaps) -> Cow<'_, SymbolInfo> {
        let mut swaps = swaps.clone();
        swaps.fit(self);
        if swaps.is_empty() {
            return Cow::Borrowed(self);
        }
        let known: BTreeMap<&str, &Pin> = (self.pins())
            .map(|pin| (pin.number.as_str(), pin))
            .collect();
        let mut info = self.clone();
        let own = info.units.iter_mut().flat_map(|unit| &mut unit.shapes);
        for shape in info.shapes.iter_mut().chain(own) {
            if let Shape::Pin(pin) = shape {
                let there = known[swaps.at(&pin.number)];
                pin.number.clone_from(&there.number);
                pin.name.clone_from(&there.name);
                pin.kind = there.kind;
            }
        }
        Cow::Owned(info)
    }
}
