//! The records of a STEP file, which is a text as ISO 10303-21 describes it.

use std::collections::HashMap;
use std::ops::Range;

use super::work::Work;
use crate::model::{ModelError, broken};

/// How deep lists may be in each other.
const DEEPEST: usize = 50;

/// A value of a record.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value<'f> {
    /// None is given.
    None,
    Number(f64),
    /// A word that the format knows, such as `T` for true.
    Word(&'f str),
    /// What someone called something.
    Text(&'f [u8]),
    /// The number of another record.
    Link(u64),
    List(Vec<Value<'f>>),
}

impl<'f> Value<'f> {
    pub(super) fn link(&self) -> Option<u64> {
        match self {
            Value::Link(id) => Some(*id),
            _ => None,
        }
    }

    pub(super) fn number(&self) -> Option<f64> {
        match self {
            Value::Number(number) => Some(*number),
            _ => None,
        }
    }

    pub(super) fn word(&self) -> Option<&'f str> {
        match self {
            Value::Word(word) => Some(word),
            _ => None,
        }
    }

    pub(super) fn list(&self) -> Option<&[Value<'f>]> {
        match self {
            Value::List(values) => Some(values),
            _ => None,
        }
    }
}

/// One kind that a thing is of, with the values that belong to it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Part<'f> {
    id: u64,
    pub name: &'f str,
    pub values: Vec<Value<'f>>,
}

impl<'f> Part<'f> {
    /// Reads the value with a number, counted from zero.
    fn read<'p, T>(
        &'p self,
        at: usize,
        what: &str,
        read: impl FnOnce(&'p Value<'f>) -> Option<T>,
    ) -> Result<T, ModelError> {
        let (id, name) = (self.id, self.name);
        (self.values.get(at).and_then(read))
            .ok_or_else(|| broken(format!("#{id}: value {} of {name} is not {what}", at + 1)))
    }

    pub(super) fn link(&self, at: usize) -> Result<u64, ModelError> {
        self.read(at, "the number of a record", Value::link)
    }

    pub(super) fn number(&self, at: usize) -> Result<f64, ModelError> {
        self.read(at, "a number", Value::number)
    }

    /// A number that counts something.
    pub(super) fn count(&self, at: usize) -> Result<usize, ModelError> {
        self.read(at, "a count", |value| count(value.number()?))
    }

    pub(super) fn list(&self, at: usize) -> Result<&[Value<'f>], ModelError> {
        self.read(at, "a list", Value::list)
    }

    pub(super) fn links(&self, at: usize) -> Result<Vec<u64>, ModelError> {
        let links = |value: &Value| value.list()?.iter().map(Value::link).collect();
        self.read(at, "a list of records", links)
    }

    pub(super) fn numbers(&self, at: usize) -> Result<Vec<f64>, ModelError> {
        let numbers = |value: &Value| value.list()?.iter().map(Value::number).collect();
        self.read(at, "a list of numbers", numbers)
    }

    pub(super) fn counts(&self, at: usize) -> Result<Vec<usize>, ModelError> {
        let counts = |value: &Value| {
            let numbers = value.list()?.iter().map(|value| count(value.number()?));
            numbers.collect()
        };
        self.read(at, "a list of counts", counts)
    }

    pub(super) fn is_true(&self, at: usize) -> Result<bool, ModelError> {
        self.read(at, "true or false", |value| match value {
            Value::Word("T") => Some(true),
            Value::Word("F") => Some(false),
            _ => None,
        })
    }
}

fn count(number: f64) -> Option<usize> {
    ((0.0..1e9).contains(&number) && number.fract() == 0.0).then_some(number as usize)
}

/// A thing in the file. It can be of several kinds at once.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Record<'f> {
    pub parts: Vec<Part<'f>>,
}

impl<'f> Record<'f> {
    /// What belongs to one of its kinds, if it is of that one.
    pub(super) fn part(&self, name: &str) -> Option<&Part<'f>> {
        self.parts.iter().find(|part| part.name == name)
    }
}

/// The text of a file, and where each record is in it.
#[derive(Debug)]
pub(super) struct File<'f> {
    bytes: &'f [u8],
    places: HashMap<u64, Range<usize>>,
    /// The records by the name of the first kind that they are of.
    kinds: HashMap<&'f str, Vec<u64>>,
    pub work: Work,
}

impl<'f> File<'f> {
    pub(super) fn new(bytes: &'f [u8]) -> Result<Self, ModelError> {
        let head = bytes.strip_prefix("\u{feff}".as_bytes()).unwrap_or(bytes);
        if !head.trim_ascii_start().starts_with(b"ISO-10303-21") {
            return Err(broken("this is not a STEP file"));
        }
        let mut file = File {
            bytes,
            places: HashMap::new(),
            kinds: HashMap::new(),
            work: Work::default(),
        };
        let (mut start, mut at) = (0, 0);
        while let Some(byte) = bytes.get(at) {
            at += match byte {
                b';' => {
                    file.add(start..at);
                    start = at + 1;
                    1
                }
                b'\'' | b'"' | b'/' => length_apart(&bytes[at..]).unwrap_or(1),
                _ => 1,
            };
        }
        Ok(file)
    }

    /// Remembers where a record is, if there is one.
    fn add(&mut self, place: Range<usize>) {
        let mut cursor = Cursor {
            rest: &self.bytes[place.clone()],
        };
        cursor.pass_blank();
        let Some(Value::Link(id)) = cursor.value(0) else {
            return;
        };
        if cursor.pass(b'=').is_none() {
            return;
        }
        cursor.pass_blank();
        let place = place.end - cursor.rest.len()..place.end;
        // One of several kinds has a bracket around them.
        let _ = cursor.pass(b'(');
        if let Some(name) = cursor.name() {
            self.kinds.entry(name).or_default().push(id);
        }
        self.places.insert(id, place);
    }

    /// The records that are of one kind, in the order of the file.
    pub(super) fn of_kind(&self, name: &str) -> impl Iterator<Item = u64> {
        self.kinds.get(name).into_iter().flatten().copied()
    }

    /// The records of all kinds with such names, in the order of their numbers.
    pub(super) fn of_kinds(&self, is: impl Fn(&str) -> bool) -> Vec<u64> {
        let kinds = self.kinds.iter().filter(|(name, _)| is(name));
        let mut all: Vec<u64> = kinds.flat_map(|(_, ids)| ids).copied().collect();
        all.sort_unstable();
        all
    }

    pub(super) fn record(&self, id: u64) -> Result<Record<'f>, ModelError> {
        let place = self.places.get(&id);
        let place = place.ok_or_else(|| broken(format!("there is no record #{id}")))?;
        self.work.spend(20 + place.len())?;
        let mut cursor = Cursor {
            rest: &self.bytes[place.clone()],
        };
        let record = cursor.record(id);
        record.ok_or_else(|| broken(format!("record #{id} cannot be read")))
    }

    /// What belongs to a record that is of one kind only.
    pub(super) fn part(&self, id: u64) -> Result<Part<'f>, ModelError> {
        let mut parts = self.record(id)?.parts;
        match parts.len() {
            1 => Ok(parts.swap_remove(0)),
            _ => Err(broken(format!("#{id} is of several kinds"))),
        }
    }

    /// The same if it is of the kind that is expected.
    pub(super) fn part_of(&self, id: u64, name: &str) -> Result<Part<'f>, ModelError> {
        let part = self.part(id)?;
        match part.name == name {
            true => Ok(part),
            false => Err(broken(format!("#{id} is {} and not {name}", part.name))),
        }
    }
}

/// How long a text or a remark is that begins here, if there is one.
fn length_apart(rest: &[u8]) -> Option<usize> {
    let end: &[u8] = match rest {
        [b'\'', ..] => b"'",
        [b'"', ..] => b"\"",
        [b'/', b'*', ..] => b"*/",
        _ => return None,
    };
    // One that does not end goes on to the end of the file.
    let begin = end.len();
    let rest = &rest[begin..];
    let length = rest.windows(end.len()).position(|part| part == end);
    Some(begin + length.map_or(rest.len(), |length| length + end.len()))
}

struct Cursor<'f> {
    rest: &'f [u8],
}

impl<'f> Cursor<'f> {
    fn pass_blank(&mut self) {
        loop {
            self.rest = self.rest.trim_ascii_start();
            match self.rest {
                [b'/', b'*', ..] => {
                    let length = length_apart(self.rest).unwrap_or(0);
                    self.rest = &self.rest[length..];
                }
                _ => return,
            }
        }
    }

    /// Goes over a sign, if it is the next one.
    fn pass(&mut self, sign: u8) -> Option<()> {
        self.pass_blank();
        self.rest = self.rest.strip_prefix(&[sign])?;
        Some(())
    }

    /// What is next, as long as its signs are such ones.
    fn while_is(&mut self, is: impl Fn(u8) -> bool) -> &'f str {
        let length = self.rest.iter().position(|sign| !is(*sign));
        let (word, rest) = self.rest.split_at(length.unwrap_or(self.rest.len()));
        self.rest = rest;
        str::from_utf8(word).unwrap_or_default()
    }

    fn name(&mut self) -> Option<&'f str> {
        self.pass_blank();
        let name = self.while_is(|sign| sign.is_ascii_alphanumeric() || sign == b'_');
        (!name.is_empty()).then_some(name)
    }

    fn record(&mut self, id: u64) -> Option<Record<'f>> {
        let mut parts = Vec::new();
        let is_of_several = self.pass(b'(').is_some();
        loop {
            let name = self.name()?;
            self.pass(b'(')?;
            let values = self.values(0)?;
            parts.push(Part { id, name, values });
            if !is_of_several || self.pass(b')').is_some() {
                return Some(Record { parts });
            }
        }
    }

    /// The values up to the bracket that closes the list.
    fn values(&mut self, depth: usize) -> Option<Vec<Value<'f>>> {
        let mut values = Vec::new();
        if self.pass(b')').is_some() {
            return Some(values);
        }
        loop {
            values.push(self.value(depth)?);
            if self.pass(b')').is_some() {
                return Some(values);
            }
            self.pass(b',')?;
        }
    }

    fn value(&mut self, depth: usize) -> Option<Value<'f>> {
        if depth > DEEPEST {
            return None;
        }
        self.pass_blank();
        let (first, rest) = self.rest.split_first()?;
        Some(match first {
            b'$' | b'*' => {
                self.rest = rest;
                Value::None
            }
            b'#' => {
                self.rest = rest;
                Value::Link(self.while_is(|sign| sign.is_ascii_digit()).parse().ok()?)
            }
            b'(' => {
                self.rest = rest;
                Value::List(self.values(depth + 1)?)
            }
            b'\'' | b'"' => {
                let mut length = length_apart(self.rest)?;
                // Two of them in a text stand for one.
                while self.rest.get(length) == Some(first) {
                    length += length_apart(&self.rest[length..])?;
                }
                let (text, rest) = self.rest.split_at(length);
                self.rest = rest;
                Value::Text(text.get(1..length - 1)?)
            }
            b'.' if rest.first().is_some_and(|sign| !sign.is_ascii_digit()) => {
                self.rest = rest;
                let word = self.name()?;
                self.pass(b'.')?;
                Value::Word(word)
            }
            sign if sign.is_ascii_alphabetic() => {
                // A value of which the kind is said: only the value matters.
                self.name()?;
                self.pass(b'(')?;
                let mut values = self.values(depth + 1)?;
                match values.len() {
                    1 => values.swap_remove(0),
                    _ => Value::List(values),
                }
            }
            _ => {
                let is_part = |sign: u8| sign.is_ascii_digit() || b"+-.eE".contains(&sign);
                let number = self.while_is(is_part).parse::<f64>().ok()?;
                Value::Number(Some(number).filter(|number| number.is_finite())?)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "ISO-10303-21;\nHEADER;\nFILE_NAME('a;#9=B();');\nENDSEC;\nDATA;\n";

    #[test]
    fn records_are_found_whatever_is_in_their_texts() {
        let text = format!(
            "{HEAD}#1 = POINT ( 'it''s; #2=C(1);' , ( 1.E-1, -.5 , +2 ) ) ;
            /* #3=GONE(1); */ #4=(LENGTH_UNIT()/* of */NAMED_UNIT(*)\nSI_UNIT(.MILLI.,$));
            #5=M(LENGTH_MEASURE(25.4),#4,.T.,\"0F\",());#6=UNFINISHED((1);"
        );
        let file = File::new(text.as_bytes()).unwrap();
        let point = file.part_of(1, "POINT").unwrap();
        assert_eq!(point.values[0], Value::Text(b"it''s; #2=C(1);"));
        assert_eq!(point.numbers(1).unwrap(), [0.1, -0.5, 2.0]);
        assert!(file.record(2).is_err() && file.record(3).is_err() && file.record(9).is_err());

        let unit = file.record(4).unwrap();
        assert!(unit.part("LENGTH_UNIT").unwrap().values.is_empty());
        let unit = unit.part("SI_UNIT").unwrap();
        assert_eq!(unit.values, [Value::Word("MILLI"), Value::None]);
        assert!(file.part(4).is_err());

        let measure = file.part(5).unwrap();
        assert_eq!(measure.number(0).unwrap(), 25.4);
        assert_eq!(measure.link(1).unwrap(), 4);
        assert!(measure.is_true(2).unwrap());
        assert_eq!(measure.links(4).unwrap(), []);
        let error = measure.number(1).unwrap_err().to_string();
        assert_eq!(error, "#5: value 2 of M is not a number");

        assert_eq!(file.of_kind("POINT").collect::<Vec<_>>(), [1]);
        let error = file.record(6).unwrap_err().to_string();
        assert_eq!(error, "record #6 cannot be read");
    }

    #[test]
    fn lists_are_not_followed_without_end() {
        let text = format!("{HEAD}#1=A({}", "(".repeat(100_000));
        let file = File::new(format!("{text};").as_bytes()).map(|file| file.record(1).is_err());
        assert_eq!(file, Ok(true));
        assert!(File::new(b"solid part").is_err());
    }
}
