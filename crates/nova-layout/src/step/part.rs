//! Taking over the products of another STEP file.
//!
//! What is in it stays as it is written. The records only get other numbers,
//! and those that say nothing about shapes, colors or products are left out.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::ops::Range;

use super::file::{File, Link, Pose, Product, write_letter};

/// The kinds of the records that say something about shapes, colors and
/// products. All others are there for the sake of these.
const WANTED: [&str; 9] = [
    "APPLICATION_PROTOCOL_DEFINITION",
    "PRODUCT_RELATED_PRODUCT_CATEGORY",
    "SHAPE_DEFINITION_REPRESENTATION",
    "SHAPE_REPRESENTATION_RELATIONSHIP",
    USE,
    "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION",
    "MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION",
    "STYLED_ITEM",
    "OVER_RIDING_STYLED_ITEM",
];

/// The kind of what says that a product is in another one.
const USE: &str = "NEXT_ASSEMBLY_USAGE_OCCURRENCE";

/// A piece of a text in the format.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    /// The number of a record.
    Link(u64),
    /// A text with the signs around it.
    Text(Range<usize>),
    /// Remarks and blanks, which say nothing.
    Blank,
    /// One sign of anything else.
    Sign(u8),
}

/// Splits a text into pieces. Something that does not end goes on to the end.
struct Pieces<'t> {
    text: &'t [u8],
    at: usize,
}

impl Iterator for Pieces<'_> {
    type Item = Piece;

    fn next(&mut self) -> Option<Piece> {
        let start = self.at;
        let rest = self.text.get(start..)?;
        let after = |begin: usize, end: &[u8]| {
            let rest = rest.get(begin..).unwrap_or_default();
            let length = rest.windows(end.len()).position(|part| part == end);
            begin + length.map_or(rest.len(), |length| length + end.len())
        };
        let digits = || {
            let digits = rest[1..].iter().take_while(|sign| sign.is_ascii_digit());
            str::from_utf8(&rest[1..1 + digits.count()]).unwrap_or_default()
        };
        let (length, piece) = match rest {
            [] => return None,
            // Two of the signs in a text are one, which is as good as two texts.
            [sign @ (b'\'' | b'"'), ..] => {
                let length = after(1, &[*sign]);
                (length, Piece::Text(start..start + length))
            }
            [b'/', b'*', ..] => (after(2, b"*/"), Piece::Blank),
            [b'#', ..] => match digits().parse() {
                Ok(number) => (1 + digits().len(), Piece::Link(number)),
                Err(_) => (1, Piece::Sign(b'#')),
            },
            [sign, ..] if sign.is_ascii_whitespace() => (1, Piece::Blank),
            [sign, ..] => (1, Piece::Sign(*sign)),
        };
        self.at += length;
        Some(piece)
    }
}

/// A file with a model.
#[derive(Debug)]
pub(super) struct Foreign<'t> {
    text: &'t [u8],
    /// Where each record is, without its number.
    places: HashMap<u64, Range<usize>>,
    /// All of them in the order of the file.
    order: Vec<u64>,
}

impl<'t> Foreign<'t> {
    /// Finds the records of a file.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user if it is no STEP file.
    pub fn new(text: &'t [u8]) -> Result<Self, String> {
        let head = text.strip_prefix("\u{feff}".as_bytes()).unwrap_or(text);
        if !head.trim_ascii_start().starts_with(b"ISO-10303-21") {
            return Err("this is not a STEP file".to_string());
        }
        let mut foreign = Foreign {
            text,
            places: HashMap::new(),
            order: Vec::new(),
        };
        let mut pieces = Pieces { text, at: 0 };
        // The number of the record, once it is known, and where it begins.
        let mut number = None;
        let mut start = None;
        while let Some(piece) = pieces.next() {
            match (piece, number, start) {
                (Piece::Blank, ..) => {}
                (Piece::Sign(b';'), ..) => {
                    if let (Some(number), Some(start)) = (number, start) {
                        foreign.places.insert(number, start..pieces.at - 1);
                        foreign.order.push(number);
                    }
                    (number, start) = (None, None);
                }
                (Piece::Link(link), None, None) => number = Some(link),
                (Piece::Sign(b'='), Some(_), None) => start = Some(pieces.at),
                // Not a record, up to the next one.
                (_, None, None) => start = Some(pieces.at),
                _ => {}
            }
        }
        Ok(foreign)
    }

    /// The pieces of a record.
    fn pieces(&self, number: u64) -> impl Iterator<Item = Piece> + use<'t> {
        let place = self.places.get(&number).cloned().unwrap_or_default();
        Pieces {
            text: &self.text[..place.end],
            at: place.start,
        }
    }

    /// The records that one names, in the order in which it does.
    fn links(&self, number: u64) -> impl Iterator<Item = u64> + use<'t> {
        self.pieces(number).filter_map(|piece| match piece {
            Piece::Link(link) => Some(link),
            _ => None,
        })
    }

    /// The first kind that a record is of.
    fn kind(&self, number: u64) -> String {
        let pieces = self.pieces(number);
        let mut signs = pieces.map_while(|piece| match piece {
            Piece::Sign(sign) => Some(sign),
            Piece::Blank => Some(b' '),
            _ => None,
        });
        let is_name = |sign: &u8| sign.is_ascii_alphanumeric() || *sign == b'_';
        let first = signs.find(is_name);
        let rest = signs.take_while(is_name);
        first.into_iter().chain(rest).map(char::from).collect()
    }

    /// Takes the products into a file that are in no other one, with all that
    /// belongs to them.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user if there are none, or if one has no shape
    /// that can be put somewhere. Then nothing is in the file.
    pub fn put_into(&self, file: &mut File) -> Result<Vec<Product>, String> {
        let mut kinds: HashMap<String, Vec<u64>> = HashMap::new();
        for number in &self.order {
            kinds.entry(self.kind(*number)).or_default().push(*number);
        }
        let of_kind = |kind: &str| kinds.get(kind).into_iter().flatten().copied();
        // The first one that it names has the second one in it.
        let used: HashSet<u64> = of_kind(USE)
            .filter_map(|number| self.links(number).nth(1))
            .collect();
        let mut known = HashSet::new();
        let whole: Vec<(u64, u64)> = of_kind("SHAPE_DEFINITION_REPRESENTATION")
            .filter_map(|number| {
                let mut links = self.links(number);
                let (about, shape) = (links.next()?, links.next()?);
                let definition = self.links(about).last()?;
                let is_product = self.kind(definition).starts_with("PRODUCT_DEFINITION");
                (is_product && !used.contains(&definition) && known.insert(definition))
                    .then_some((definition, shape))
            })
            .collect();
        if whole.is_empty() {
            return Err("there is no product in it".to_string());
        }
        if !whole.iter().all(|(_, shape)| self.has_items(*shape)) {
            return Err("it has no shape that can be put on a board".to_string());
        }

        // The wanted ones and all that they name. One about something that is
        // not there says nothing.
        let is_there = |number: &u64| self.places.contains_key(number);
        let mut left: Vec<u64> = (WANTED.iter().flat_map(|kind| of_kind(kind)))
            .filter(|number| self.links(*number).all(|link| is_there(&link)))
            .collect();
        let mut taken = HashSet::new();
        while let Some(number) = left.pop() {
            if is_there(&number) && taken.insert(number) {
                left.extend(self.links(number));
            }
        }
        let mut seen = HashSet::new();
        let taken: Vec<u64> = (self.order.iter().copied())
            .filter(|number| taken.contains(number) && seen.insert(*number))
            .collect();
        let numbers: HashMap<u64, Link> = (taken.iter().copied())
            .zip(file.reserve(taken.len()))
            .collect();

        // Each shape gets an origin by which it is put somewhere.
        let mut origins: HashMap<u64, Link> = HashMap::new();
        let products = whole.into_iter().filter_map(|(definition, shape)| {
            Some(Product {
                definition: *numbers.get(&definition)?,
                shape: *numbers.get(&shape)?,
                origin: *(origins.entry(shape)).or_insert_with(|| file.frame(Pose::HERE)),
            })
        });
        let products = products.collect();
        for number in taken {
            let mut origin = origins.get(&number).copied();
            file.add_as(numbers[&number], |text| {
                for piece in self.pieces(number) {
                    match piece {
                        Piece::Blank => {}
                        Piece::Sign(sign) => write_letter(text, char::from(sign))?,
                        Piece::Text(place) => write_text(text, &self.text[place])?,
                        Piece::Link(link) => {
                            // They are the first things that it has in it.
                            if let Some(origin) = origin.take() {
                                write!(text, "{origin},")?;
                            }
                            match numbers.get(&link) {
                                Some(link) => write!(text, "{link}")?,
                                None => text.write_char('$')?,
                            }
                        }
                    }
                }
                Ok(())
            });
        }
        Ok(products)
    }

    /// Whether the first thing that a record names is in a list.
    fn has_items(&self, number: u64) -> bool {
        let mut before = None;
        for piece in self.pieces(number) {
            match piece {
                Piece::Link(_) => return before == Some(b'('),
                Piece::Blank => {}
                Piece::Sign(sign) => before = Some(sign),
                Piece::Text(_) => before = None,
            }
        }
        false
    }
}

/// Writes a text that is in the format already. Older files can have letters
/// in it that the format does not know.
fn write_text(to: &mut String, text: &[u8]) -> std::fmt::Result {
    match str::from_utf8(text) {
        Ok(text) => text.chars().try_for_each(|letter| write_letter(to, letter)),
        Err(_) => (text.iter()).try_for_each(|letter| write_letter(to, char::from(*letter))),
    }
}
