//! The conditions of the custom rules of KiCad, such as
//! `A.NetClass == 'HV' && B.Type != 'Zone'`.
//!
//! A condition is taken apart into cases, of which one has to be right. In
//! each of them everything has to be right that is asked.

use std::collections::BTreeSet;

use nova_core::{Kind, Layer, is_name_like};

use super::names::board_net_name;
use crate::import::build::clean;

/// The names that can be asked for, by their place in [`Asked::names`].
pub(super) const NETS: usize = 0;
pub(super) const CLASSES: usize = 1;
pub(super) const PARTS: usize = 2;
pub(super) const PADS: usize = 3;
pub(super) const PAD_TYPES: usize = 4;
pub(super) const FOOTPRINTS: usize = 5;
pub(super) const AREAS: usize = 6;
pub(super) const PAIRS: usize = 7;

/// How many names a condition can have for one thing.
const MOST: usize = 1000;

/// How long a name can be.
const LONGEST: usize = 250;

/// How many cases a condition can have.
const MOST_CASES: usize = 200;

/// How deep parentheses can be in each other.
const DEEPEST: usize = 100;

pub(super) const TOO_MUCH: &str = "its condition is too long";
const ENDS: &str = "its condition ends too early";

/// How many names can still be compared for the conditions of a file. Without
/// a limit a small file could take forever.
#[derive(Debug)]
pub(super) struct Work(usize);

impl Default for Work {
    fn default() -> Self {
        Work(4_000_000)
    }
}

impl Work {
    pub(super) fn take(&mut self, steps: usize) -> Result<(), String> {
        self.0 = self.0.checked_sub(steps).ok_or(TOO_MUCH)?;
        Ok(())
    }
}

/// Names of which one has to be right, or any if there are none, and names
/// that may not be right. Each can have a `*` or a `?` in it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Names {
    pub(super) any: Vec<String>,
    pub(super) not: Vec<String>,
}

/// What is asked about one of the two things that a rule is for.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Asked {
    /// What it is, if that is asked.
    pub(super) kinds: Option<BTreeSet<Kind>>,
    pub(super) names: [Names; 8],
}

/// What is asked about both things and their layers.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Case {
    pub(super) one: Asked,
    pub(super) other: Asked,
    pub(super) layers: Option<BTreeSet<Layer>>,
}

impl Names {
    /// Whether a name is one of them. One that is longer than any that can be
    /// asked for is not.
    pub(super) fn has(&self, name: &str) -> bool {
        let is_like = |known: &String| name.len() <= LONGEST && is_name_like(known, name);
        let is_in = |names: &[String]| names.iter().any(is_like);
        (self.any.is_empty() || is_in(&self.any)) && !is_in(&self.not)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.any.is_empty() && self.not.is_empty()
    }

    fn len(&self) -> usize {
        self.any.len() + self.not.len()
    }

    /// How much work it is to compare it to a name.
    pub(super) fn steps(&self) -> usize {
        let letters = self.any.iter().chain(&self.not).map(String::len);
        1 + self.len() + letters.sum::<usize>()
    }

    /// What is right for both, or `None` if nothing is.
    fn meet(&self, other: &Names, work: &mut Work) -> Result<Option<Names>, String> {
        // Two patterns are compared letter by letter.
        let letters = |names: &[String]| names.iter().map(String::len).sum::<usize>();
        work.take(1 + self.any.len() * other.any.len() + self.len() + other.len())?;
        work.take(letters(&self.any) * letters(&other.any) / 64)?;
        let mut any = Vec::new();
        match (&*self.any, &*other.any) {
            (one, []) | ([], one) => any.extend_from_slice(one),
            (ones, others) => {
                let mut seen = BTreeSet::new();
                for one in ones {
                    for other in others {
                        let both = like_both(one, other)?;
                        any.extend(both.filter(|name| seen.insert(name.clone())));
                        if any.len() > MOST {
                            return Err(TOO_MUCH.to_string());
                        }
                    }
                }
                if any.is_empty() {
                    return Ok(None);
                }
            }
        }
        let not = [&*self.not, &*other.not].concat();
        Ok(Some(Names {
            any: once(any)?,
            not: once(not)?,
        }))
    }

    /// What is right for one of them, if that can be said.
    fn join(&self, other: &Names) -> Option<Names> {
        if self.not != other.not {
            return None;
        }
        let any = match self.any.is_empty() || other.any.is_empty() {
            true => Vec::new(),
            false => once([&*self.any, &*other.any].concat()).ok()?,
        };
        Some(Names {
            any,
            not: self.not.clone(),
        })
    }
}

/// Every name once.
fn once(names: Vec<String>) -> Result<Vec<String>, String> {
    let mut seen = BTreeSet::new();
    let mut names = names;
    names.retain(|name| seen.insert(name.clone()));
    match names.len() > MOST {
        true => Err(TOO_MUCH.to_string()),
        false => Ok(names),
    }
}

/// The pattern for all names that are like both patterns, if there are some.
fn like_both(one: &str, other: &str) -> Result<Option<String>, String> {
    let is_plain = |name: &str| !name.contains(['*', '?']);
    if one == other || is_plain(one) {
        return Ok(is_name_like(other, one).then(|| one.to_string()));
    }
    if is_plain(other) {
        return Ok(is_name_like(one, other).then(|| other.to_string()));
    }
    let mut both = String::new();
    let (mut a, mut b) = (one.chars(), other.chars());
    loop {
        // A star at the end takes whatever is left of the other.
        if a.as_str() == "*" {
            return Ok(Some(both + b.as_str()));
        }
        if b.as_str() == "*" {
            return Ok(Some(both + a.as_str()));
        }
        match (a.next(), b.next()) {
            (None, None) => return Ok(Some(both)),
            (Some('*'), _) | (_, Some('*')) => {
                let message = format!("Nova has no name that is like both `{one}` and `{other}`");
                return Err(message);
            }
            (Some('?'), Some(letter)) | (Some(letter), Some('?')) => both.push(letter),
            (Some(letter), Some(same)) if letter == same => both.push(letter),
            _ => return Ok(None),
        }
    }
}

impl Asked {
    fn meet(&self, other: &Asked, work: &mut Work) -> Result<Option<Asked>, String> {
        let Some(kinds) = common(&self.kinds, &other.kinds) else {
            return Ok(None);
        };
        let mut both = Asked {
            kinds,
            ..Asked::default()
        };
        for (number, names) in both.names.iter_mut().enumerate() {
            let Some(found) = self.names[number].meet(&other.names[number], work)? else {
                return Ok(None);
            };
            *names = found;
        }
        Ok(Some(both))
    }

    /// In how many ways they are different.
    fn differences(&self, other: &Asked) -> usize {
        let names = self.names.iter().zip(&other.names);
        names.filter(|(one, other)| one != other).count() + usize::from(self.kinds != other.kinds)
    }

    /// What is right for one of two that are different in one way at most.
    fn join(&self, other: &Asked) -> Option<Asked> {
        let mut either = Asked {
            kinds: joined(&self.kinds, &other.kinds),
            ..Asked::default()
        };
        for (number, names) in either.names.iter_mut().enumerate() {
            *names = self.names[number].join(&other.names[number])?;
        }
        Some(either)
    }
}

/// What is in both sets. `None` is a set with everything, and nothing comes of
/// sets that have nothing in common.
fn common<T: Ord + Clone>(
    one: &Option<BTreeSet<T>>,
    other: &Option<BTreeSet<T>>,
) -> Option<Option<BTreeSet<T>>> {
    let (Some(one), Some(other)) = (one, other) else {
        return Some(one.clone().or_else(|| other.clone()));
    };
    let both: BTreeSet<T> = one.intersection(other).cloned().collect();
    (!both.is_empty()).then_some(Some(both))
}

fn joined<T: Ord + Clone>(
    one: &Option<BTreeSet<T>>,
    other: &Option<BTreeSet<T>>,
) -> Option<BTreeSet<T>> {
    Some(one.as_ref()?.union(other.as_ref()?).cloned().collect())
}

impl Case {
    fn meet(&self, other: &Case, work: &mut Work) -> Result<Option<Case>, String> {
        let Some(layers) = common(&self.layers, &other.layers) else {
            return Ok(None);
        };
        let Some(one) = self.one.meet(&other.one, work)? else {
            return Ok(None);
        };
        let Some(two) = self.other.meet(&other.other, work)? else {
            return Ok(None);
        };
        Ok(Some(Case {
            one,
            other: two,
            layers,
        }))
    }

    /// One case instead of two, if they are nearly the same.
    fn join(&self, other: &Case) -> Option<Case> {
        let differences = self.one.differences(&other.one)
            + self.other.differences(&other.other)
            + usize::from(self.layers != other.layers);
        if differences > 1 {
            return None;
        }
        Some(Case {
            one: self.one.join(&other.one)?,
            other: self.other.join(&other.other)?,
            layers: joined(&self.layers, &other.layers),
        })
    }

    /// How many names it has.
    fn len(&self) -> usize {
        let names = self.one.names.iter().chain(&self.other.names);
        names.map(Names::len).sum()
    }

    /// Whether it is the same with the two things the other way round.
    pub(super) fn is_turned(&self, other: &Case) -> bool {
        (&self.one, &self.other, &self.layers) == (&other.other, &other.one, &other.layers)
    }

    /// The same with the two things the other way round.
    fn turned(&self) -> Case {
        Case {
            one: self.other.clone(),
            other: self.one.clone(),
            layers: self.layers.clone(),
        }
    }
}

/// Puts a case to the others, or together with one of them.
fn add(cases: &mut Vec<Case>, mut case: Case, work: &mut Work) -> Result<(), String> {
    loop {
        let names = cases.iter().map(|known| 1 + known.len() + case.len());
        work.take(names.sum())?;
        let mut known = cases.iter().enumerate();
        let Some((number, joined)) =
            known.find_map(|(number, known)| Some((number, known.join(&case)?)))
        else {
            break;
        };
        cases.remove(number);
        case = joined;
    }
    cases.push(case);
    match cases.len() > MOST_CASES {
        true => Err(TOO_MUCH.to_string()),
        false => Ok(()),
    }
}

/// The cases of a condition for a board with these layers. If Nova has no word
/// for something in it, the error says for what.
pub(super) fn read(text: &str, layers: &[Layer], work: &mut Work) -> Result<Vec<Case>, String> {
    let mut reader = Reader {
        words: words(text)?.into_iter().peekable(),
    };
    let condition = reader.any(0)?;
    match reader.words.next() {
        None => cases(&condition, true, layers, work),
        Some(word) => Err(format!("its condition has a `{}` too much", word.text())),
    }
}

/// A piece of a condition.
#[derive(Debug, Clone, PartialEq)]
enum Word {
    /// A name with dots, or a number with its unit.
    Name(String),
    /// What stands between `'`.
    Text(String),
    /// Such as `==`.
    Sign(&'static str),
}

impl Word {
    fn text(&self) -> &str {
        match self {
            Word::Name(text) | Word::Text(text) => text,
            Word::Sign(sign) => sign,
        }
    }
}

/// The signs, the longer ones first.
const SIGNS: [&str; 16] = [
    "&&", "||", "==", "!=", "<=", ">=", "!", "(", ")", "<", ">", ",", "+", "-", "*", "/",
];

fn words(text: &str) -> Result<Vec<Word>, String> {
    let mut words = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let is_of_name = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
        if let Some(quoted) = rest.strip_prefix('\'') {
            let (inside, after) = quoted.split_once('\'').ok_or(ENDS)?;
            if inside.len() > LONGEST {
                return Err(TOO_MUCH.to_string());
            }
            words.push(Word::Text(inside.to_string()));
            rest = after;
        } else if is_of_name(first) {
            let (name, after) = rest.split_at(rest.find(|c| !is_of_name(c)).unwrap_or(rest.len()));
            words.push(Word::Name(name.to_string()));
            rest = after;
        } else if let Some(sign) = SIGNS.into_iter().find(|sign| rest.starts_with(sign)) {
            words.push(Word::Sign(sign));
            rest = &rest[sign.len()..];
        } else {
            return Err(format!("its condition has a `{first}` in it"));
        }
        rest = rest.trim_start();
    }
    Ok(words)
}

/// A condition as it is written.
#[derive(Debug)]
enum Condition {
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Not(Box<Condition>),
    /// Such as `A.NetClass == 'HV'`.
    Is(String, String),
    /// Such as `A.insideArea('fine')`.
    Call(String, Vec<String>),
}

struct Reader {
    words: std::iter::Peekable<std::vec::IntoIter<Word>>,
}

impl Reader {
    fn takes(&mut self, sign: &str) -> bool {
        let next = self
            .words
            .next_if(|word| matches!(word, Word::Sign(found) if *found == sign));
        next.is_some()
    }

    fn any(&mut self, depth: usize) -> Result<Condition, String> {
        let mut all = vec![self.all(depth)?];
        while self.takes("||") {
            all.push(self.all(depth)?);
        }
        Ok(Condition::Any(all))
    }

    fn all(&mut self, depth: usize) -> Result<Condition, String> {
        let mut all = vec![self.one(depth)?];
        while self.takes("&&") {
            all.push(self.one(depth)?);
        }
        Ok(Condition::All(all))
    }

    fn one(&mut self, depth: usize) -> Result<Condition, String> {
        if depth > DEEPEST {
            return Err(TOO_MUCH.to_string());
        }
        if self.takes("!") {
            return Ok(Condition::Not(Box::new(self.one(depth + 1)?)));
        }
        if self.takes("(") {
            let inside = self.any(depth + 1)?;
            return match self.takes(")") {
                true => Ok(inside),
                false => Err(ENDS.to_string()),
            };
        }
        let first = self.words.next().ok_or(ENDS)?;
        if let Word::Name(name) = &first
            && self.takes("(")
        {
            let mut values = Vec::new();
            while !self.takes(")") {
                match self.words.next().ok_or(ENDS)? {
                    Word::Sign(",") => {}
                    word => values.push(word.text().to_string()),
                }
            }
            return Ok(Condition::Call(name.clone(), values));
        }
        let is = match self.words.next() {
            Some(Word::Sign("==")) => true,
            Some(Word::Sign("!=")) => false,
            _ => return Err(format!("Nova cannot ask for `{}`", first.text())),
        };
        let second = self.words.next().ok_or(ENDS)?;
        let same = match (first, second) {
            (Word::Name(name), Word::Text(value)) | (Word::Text(value), Word::Name(name)) => {
                Condition::Is(name, value)
            }
            (one, _) => return Err(format!("Nova cannot ask for `{}`", one.text())),
        };
        Ok(match is {
            true => same,
            false => Condition::Not(Box::new(same)),
        })
    }
}

/// The cases in which a condition is right, or in which it is not.
fn cases(
    condition: &Condition,
    is: bool,
    layers: &[Layer],
    work: &mut Work,
) -> Result<Vec<Case>, String> {
    let (parts, is_all) = match condition {
        Condition::Not(inside) => return cases(inside, !is, layers, work),
        Condition::Is(name, value) => return property(name, value, is, layers),
        Condition::Call(name, values) => return call(name, values, is, layers),
        // Not all of them are right if one of them is not.
        Condition::All(parts) => (parts, is),
        Condition::Any(parts) => (parts, !is),
    };
    let mut found = Vec::new();
    if is_all {
        found.push(Case::default());
        for part in parts {
            let others = cases(part, is, layers, work)?;
            let mut both = Vec::new();
            for one in &found {
                for other in &others {
                    work.take(1)?;
                    if let Some(case) = one.meet(other, work)? {
                        add(&mut both, case, work)?;
                    }
                }
            }
            found = both;
        }
    } else {
        for part in parts {
            for case in cases(part, is, layers, work)? {
                add(&mut found, case, work)?;
            }
        }
    }
    Ok(found)
}

/// Splits `A.NetName` and says whether it is about the first thing.
fn side(name: &str) -> Result<(bool, &str), String> {
    match name.split_once('.') {
        Some(("A" | "a", what)) => Ok((true, what)),
        Some(("B" | "b", what)) => Ok((false, what)),
        _ => Err(format!("Nova cannot ask for `{name}`")),
    }
}

/// What one thing is asked for, as a case.
fn about(is_first: bool, asked: Asked) -> Case {
    let case = Case {
        one: asked,
        ..Case::default()
    };
    match is_first {
        true => case,
        false => case.turned(),
    }
}

fn named(is_first: bool, what: usize, name: String, is: bool) -> Vec<Case> {
    let mut asked = Asked::default();
    match is {
        true => asked.names[what].any.push(name),
        false => asked.names[what].not.push(name),
    }
    vec![about(is_first, asked)]
}

/// The cases for some kinds, or for all others.
fn of_kinds(is_first: bool, kinds: BTreeSet<Kind>, is: bool) -> Vec<Case> {
    let kinds: BTreeSet<Kind> = match is {
        true => kinds,
        false => (Kind::ALL.into_iter().filter(|kind| !kinds.contains(kind))).collect(),
    };
    if kinds.is_empty() {
        return Vec::new();
    }
    let asked = Asked {
        kinds: Some(kinds),
        ..Asked::default()
    };
    vec![about(is_first, asked)]
}

/// What KiCad calls the things on a board. A pad there can be a hole without
/// copper, too.
const TYPES: [(&str, &[Kind]); 10] = [
    ("Track", &[Kind::Track]),
    ("Arc", &[Kind::Track]),
    ("Track Arc", &[Kind::Track]),
    ("Via", &[Kind::Via]),
    ("Pad", &[Kind::Pad, Kind::Hole]),
    ("Zone", &[Kind::Zone]),
    ("Graphic", &[Kind::Drawing]),
    ("Text", &[Kind::Drawing]),
    ("Text Box", &[Kind::Drawing]),
    ("Dimension", &[Kind::Drawing]),
];

/// The cases in which something of the first or the second thing is so.
fn property(name: &str, value: &str, is: bool, layers: &[Layer]) -> Result<Vec<Case>, String> {
    let (is_first, what) = side(name)?;
    let value = clean(value);
    let what = match &*what.to_ascii_lowercase() {
        "type" => {
            let types = TYPES
                .into_iter()
                .filter(|(name, _)| is_name_like(&value, name));
            let kinds = types.flat_map(|(_, kinds)| kinds).copied().collect();
            return Ok(of_kinds(is_first, kinds, is));
        }
        "layer" => return Ok(on_layer(&value, is, layers)),
        "netclass" | "net_class" => return Ok(of_class(is_first, value, is)),
        "netname" | "net_name" | "net" => {
            return Ok(named(is_first, NETS, board_net_name(&value), is));
        }
        "reference" | "reference_designator" | "parent" => PARTS,
        "pad_number" | "pad_name" => PADS,
        "pad_type" => PAD_TYPES,
        "library_link" => FOOTPRINTS,
        _ => return Err(format!("Nova cannot ask for `{name}`")),
    };
    Ok(named(is_first, what, value, is))
}

/// The cases for the nets of a class.
fn of_class(is_first: bool, class: String, is: bool) -> Vec<Case> {
    // In Nova the nets that no other class has are of none.
    match class == super::rules::DEFAULT {
        true => named(is_first, CLASSES, "*".to_string(), !is),
        false => named(is_first, CLASSES, class, is),
    }
}

/// What KiCad calls a layer.
fn layer_name(layer: Layer) -> String {
    match layer {
        Layer::Top => "F.Cu".to_string(),
        Layer::Inner(number) => format!("In{number}.Cu"),
        Layer::Bottom => "B.Cu".to_string(),
    }
}

/// The layers that are called like this.
pub(super) fn layers_like(name: &str, layers: &[Layer]) -> BTreeSet<Layer> {
    let layers = layers.iter().copied();
    let like = layers.filter(|layer| is_name_like(name, &layer_name(*layer)));
    like.collect()
}

fn on_layer(name: &str, is: bool, layers: &[Layer]) -> Vec<Case> {
    let mut found = layers_like(name, layers);
    if !is {
        let others = layers.iter().filter(|layer| !found.contains(layer));
        found = others.copied().collect();
    }
    if found.is_empty() {
        return Vec::new();
    }
    vec![Case {
        layers: Some(found),
        ..Case::default()
    }]
}

/// The cases in which a function such as `A.insideArea('fine')` says so.
fn call(name: &str, values: &[String], is: bool, layers: &[Layer]) -> Result<Vec<Case>, String> {
    let (is_first, what) = side(name)?;
    let unknown = || format!("Nova cannot ask for `{name}`");
    let what = what.to_ascii_lowercase();
    if what == "isplated" {
        let plated = [Kind::Via, Kind::Pad].into();
        return Ok(of_kinds(is_first, plated, is));
    }
    let [value] = values else {
        return Err(unknown());
    };
    let value = clean(value);
    Ok(match &*what {
        "insidearea" | "intersectsarea" | "enclosedbyarea" => named(is_first, AREAS, value, is),
        "hasnetclass" | "hasexactnetclass" => of_class(is_first, value, is),
        // Either the name of a kind of footprint or the reference of one.
        "memberoffootprint" if value.contains(':') => named(is_first, FOOTPRINTS, value, is),
        "memberoffootprint" => named(is_first, PARTS, value, is),
        "existsonlayer" => on_layer(&value, is, layers),
        "indiffpair" => named(is_first, PAIRS, board_net_name(&value), is),
        _ => return Err(unknown()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYERS: [Layer; 3] = [Layer::Top, Layer::Inner(1), Layer::Bottom];

    fn read(text: &str) -> Vec<Case> {
        super::read(text, &LAYERS, &mut Work::default()).unwrap()
    }

    fn any(case: &Case, what: usize) -> Vec<&str> {
        case.one.names[what]
            .any
            .iter()
            .map(|name| &**name)
            .collect()
    }

    #[test]
    fn names_that_are_like_two_patterns_are_found() {
        for (one, other, both) in [
            ("/a/*", "/?/b", Some("/a/b")),
            ("M1_*", "M?_U_IP", Some("M1_U_IP")),
            ("M1_*", "M2_*", None),
            ("A*", "ABC", Some("ABC")),
            ("A*", "BC", None),
            ("*", "?x", Some("?x")),
            ("A??", "?B?", Some("AB?")),
            ("A?", "A", None),
            ("*_P", "*_P", Some("*_P")),
        ] {
            let found = like_both(one, other).unwrap();
            assert_eq!(found.as_deref(), both, "{one} {other}");
            assert_eq!(like_both(other, one).unwrap(), found);
        }
        assert!(like_both("*_P", "USB*").is_err());
    }

    #[test]
    fn names_that_are_too_long_are_none_of_them() {
        let names = Names {
            any: vec!["*a".to_string()],
            not: Vec::new(),
        };
        assert!(names.has(&"a".repeat(LONGEST)));
        assert!(!names.has(&"a".repeat(LONGEST + 1)));
    }

    #[test]
    fn cases_that_are_nearly_the_same_become_one() {
        let nets = "(A.NetName == '/M1_*' || A.NetName == '/M2_*') && \
            (A.NetName == '/M?_A' || A.NetName == '/M?_B')";
        let found = read(&format!(
            "A.Type == 'Track' && ({nets} || A.NetName == '/C')"
        ));
        assert_eq!(found.len(), 1);
        assert_eq!(any(&found[0], NETS), ["M1_A", "M1_B", "M2_A", "M2_B", "C"]);
        assert_eq!(found[0].one.kinds, Some([Kind::Track].into()));
        // They differ in two ways.
        let two = "A.Type == 'Via' && A.NetName == 'X' || A.Type == 'Track' && A.NetName == 'Y'";
        assert_eq!(read(two).len(), 2);
        // Whatever is right is so with less.
        let wide = "A.Type == 'Via' || A.Type == 'Via' && A.NetName == 'X'";
        assert_eq!(read(wide), read("A.Type == 'Via'"));
    }

    #[test]
    fn what_is_not_so_is_turned_round() {
        let one = read("!(A.NetClass == 'HV' || B.Layer == 'F.Cu')");
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].one.names[CLASSES].not, ["HV"]);
        assert_eq!(one[0].layers, Some([Layer::Inner(1), Layer::Bottom].into()));
        let either = read("!(A.NetClass == 'HV' && A.Type == 'Track')");
        assert_eq!(either.len(), 2);
        assert_eq!(read("A.Type == 'Track' && A.Type == 'Via'"), []);
        assert_eq!(read("A.NetName == 'X' && A.NetName == 'Y'"), []);
        let turned = read("'HV' == B.NetClass").pop().unwrap().turned();
        assert_eq!(any(&turned, CLASSES), ["HV"]);
    }

    #[test]
    fn a_file_cannot_ask_for_endless_work() {
        let any = |start: &str| {
            let all = (0..300).map(|number| format!("A.NetName == '{start}{number}'"));
            format!("({})", all.collect::<Vec<_>>().join(" || "))
        };
        // Nothing comes of it, but every name is compared to every other one.
        let vain = format!("{} && {}", any("a"), any("b"));
        let mut work = Work::default();
        let mut results = (0..10_000).map(|_| super::read(&vain, &LAYERS, &mut work));
        assert_eq!(results.next(), Some(Ok(Vec::new())));
        assert_eq!(results.find_map(Result::err).as_deref(), Some(TOO_MUCH));
        let long = format!("A.NetName == '{}'", "*a".repeat(LONGEST));
        let error = super::read(&long, &LAYERS, &mut Work::default());
        assert_eq!(error.unwrap_err(), TOO_MUCH);
        // Putting a name to many others looks at all of them.
        let mut work = Work::default();
        let one = any("a");
        let mut results = (0..10_000).map(|_| super::read(&one, &LAYERS, &mut work));
        let count = results.position(|result| result.is_err()).unwrap();
        assert!(count < 4_000_000 / (300 * 300 / 2), "{count}");
        // A few long patterns are as much work as many short ones.
        let patterns = |end: char| {
            let all = (0..300).map(|number| {
                let name = "*a".repeat(LONGEST / 2 - 4);
                format!("A.NetName == '{name}{number}{end}'")
            });
            format!("({})", all.collect::<Vec<_>>().join(" || "))
        };
        let slow = format!("{} && {}", patterns('b'), patterns('c'));
        let error = super::read(&slow, &LAYERS, &mut Work::default());
        assert_eq!(error.unwrap_err(), TOO_MUCH);
    }

    #[test]
    fn what_nova_cannot_ask_for_is_said() {
        let error = |text: &str| {
            let read = super::read(text, &LAYERS, &mut Work::default());
            read.unwrap_err()
        };
        assert_eq!(error("A.Width > 1mm"), "Nova cannot ask for `A.Width`");
        assert_eq!(
            error("AB.isCoupledDiffPair()"),
            "Nova cannot ask for `AB.isCoupledDiffPair`"
        );
        assert_eq!(
            error("A.NetName == B.NetName"),
            "Nova cannot ask for `A.NetName`"
        );
        assert_eq!(error("(A.Type == 'Via'"), ENDS);
        assert_eq!(error("A.Type == 'Via"), ENDS);
        assert_eq!(error(""), ENDS);
        assert_eq!(
            error("A.Type == 'Via')"),
            "its condition has a `)` too much"
        );
        let deep = "(".repeat(100_000);
        assert_eq!(error(&deep), TOO_MUCH);
        // Every pair of these is another case.
        let pairs =
            (0..300).map(|number| format!("A.NetName == 'X{number}' && B.NetName == 'Y{number}'"));
        let long = pairs.collect::<Vec<_>>().join(" || ");
        assert_eq!(error(&long), TOO_MUCH);
    }
}
