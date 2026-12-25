//! Reading the rules for some of the copper, which are in the `.kicad_dru`
//! file of a project.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use nova_core::{CustomRule, Footprint, Kind, LandKind, Layer, Project, Quantity, Span, Which};

use super::conditions::{
    self, AREAS, Asked, CLASSES, Case, NETS, Names, PAD_TYPES, PADS, PAIRS, Work,
};
use super::{children, find, list, word};
use crate::import::build::{Notes, Room, clean, length};
use crate::parser::sexpr::{self, Node, ParseError};

/// What KiCad calls the quantities that Nova has.
const QUANTITIES: [(&str, Quantity); 13] = [
    ("clearance", Quantity::Clearance),
    ("track_width", Quantity::Width),
    ("via_diameter", Quantity::Via),
    ("hole_size", Quantity::Drill),
    ("hole", Quantity::Drill),
    ("annular_width", Quantity::Ring),
    ("hole_to_hole", Quantity::HoleGap),
    ("hole_clearance", Quantity::HoleClearance),
    ("edge_clearance", Quantity::EdgeClearance),
    ("diff_pair_gap", Quantity::PairGap),
    ("diff_pair_uncoupled", Quantity::Uncoupled),
    ("length", Quantity::Length),
    ("skew", Quantity::Spread),
];

/// Reads the text of a file for a project that has everything else already.
/// `kinds` has what KiCad calls the footprints by their names in Nova.
pub(super) fn read(
    text: &str,
    project: &Project,
    kinds: &HashMap<&str, &str>,
    room: &mut Room,
    notes: &mut Notes,
) -> Result<Vec<CustomRule>, ParseError> {
    // The file is no single list, and has lines that are only for reading.
    let lines = text
        .lines()
        .map(|line| match line.trim_start().starts_with('#') {
            true => "",
            false => line,
        });
    let text = format!("(rules {}\n)", lines.collect::<Vec<_>>().join("\n"));
    let root = sexpr::parse(&text)?;
    let items = list(&root).map_or(&[][..], |(_, items)| items);
    let footprints = project.libraries.footprints.iter();
    let mut reader = Reader {
        project,
        footprints: footprints.map(|own| (&*own.name, own)).collect(),
        kinds,
        layers: project.board.copper().collect(),
        room,
        work: Work::default(),
    };
    let mut found: Vec<Vec<CustomRule>> = Vec::new();
    for (_, items) in children(items, "rule") {
        let name = clean(items.first().and_then(word).unwrap_or_default());
        match reader.rule(&name, items, notes) {
            Ok(rules) => found.push(rules),
            Err(why) => notes.say(format!("the rule \"{name}\" was left out: {why}")),
        }
    }
    // In KiCad the last rule for something counts, and in Nova the first.
    Ok(found.into_iter().rev().flatten().collect())
}

/// What is said about a rule that would take too much of the memory.
const TOO_MANY: &str = "it has too many names";

/// How many parts and pads a rule can name. Every piece of copper is compared
/// to all of them.
const MOST_NAMES: usize = 10_000;

struct Reader<'p> {
    project: &'p Project,
    footprints: HashMap<&'p str, &'p Footprint>,
    kinds: &'p HashMap<&'p str, &'p str>,
    layers: Vec<Layer>,
    /// What the names of all rules can take, as a few words can stand for very
    /// many of them.
    room: &'p mut Room,
    work: Work,
}

impl Reader<'_> {
    fn take_texts<'t>(&mut self, texts: impl IntoIterator<Item = &'t str>) -> Result<(), String> {
        let taken = self.room.take_texts(texts);
        taken.map_err(|_| TOO_MANY.to_string())
    }

    /// The rules that one of KiCad becomes, or why it becomes none.
    fn rule(
        &mut self,
        name: &str,
        items: &[Node],
        notes: &mut Notes,
    ) -> Result<Vec<CustomRule>, String> {
        let is_off = find(items, "severity").and_then(|rest| word(rest.first()?)) == Some("ignore");
        let mut spans: Vec<(Quantity, Span)> = Vec::new();
        let mut unknown = Vec::new();
        for (_, rest) in children(items, "constraint") {
            let kind = rest.first().and_then(word).unwrap_or_default();
            // The nets of each pair, or all of them, are compared.
            let is_of_pairs = items_have(rest, "within_diff_pairs");
            let known = QUANTITIES.into_iter().find(|(known, _)| *known == kind);
            let known = known.map(|(kind, quantity)| match quantity {
                Quantity::Spread if is_of_pairs => (kind, Quantity::Skew),
                quantity => (kind, quantity),
            });
            match known {
                None => unknown.push(format!("Nova has none for `{kind}`")),
                // It says nothing then about what has no least.
                Some((_, quantity)) if is_off && !quantity.has()[0] => {}
                Some((_, quantity)) if is_off => spans.push((quantity, Span::from(0))),
                Some((_, quantity)) => match span(rest, quantity) {
                    Some(span) => spans.push((quantity, span)),
                    None => unknown.push(format!("`{kind}` has no length")),
                },
            }
        }
        if spans.is_empty() {
            let why = unknown.into_iter().next();
            return Err(why.unwrap_or_else(|| "it wants nothing".to_string()));
        }
        let layers = match find(items, "layer").and_then(<[Node]>::first) {
            Some(layer) => self.layers_called(word(layer).unwrap_or_default()),
            None => self.layers.iter().copied().collect(),
        };
        if layers.is_empty() {
            return Err("it is for no layer of copper".to_string());
        }
        let cases = match find(items, "condition").and_then(|rest| word(rest.first()?)) {
            Some(condition) => conditions::read(condition, &self.layers, &mut self.work)?,
            None => vec![Case::default()],
        };

        let mut rules: Vec<CustomRule> = Vec::new();
        for (quantity, span) in spans {
            let mut known: Vec<&Case> = Vec::new();
            for case in &cases {
                // A size is that of the first thing, whatever the other is.
                let is_size = !quantity.is_between();
                if is_size && case.other != Asked::default() {
                    continue;
                }
                // Between two things it is the same the other way round.
                self.work.take(known.len())?;
                if known.iter().any(|known| known.is_turned(case)) {
                    continue;
                }
                known.push(case);
                let one = self.which(&case.one, quantity)?;
                let other = self.which(&case.other, quantity)?;
                let layers: BTreeSet<Layer> = match &case.layers {
                    Some(own) => own.intersection(&layers).copied().collect(),
                    None => layers.clone(),
                };
                let (Some(one), Some(other), false) = (one, other, layers.is_empty()) else {
                    continue;
                };
                let layers = match layers.len() == self.layers.len() {
                    true => BTreeSet::new(),
                    false => layers,
                };
                self.work.take(rules.len())?;
                let same = rules
                    .iter_mut()
                    .find(|rule| (&rule.one, &rule.other, &rule.layers) == (&one, &other, &layers));
                match same {
                    Some(rule) => rule.set(quantity, span),
                    None => {
                        let mut rule = CustomRule {
                            name: name.to_string(),
                            one,
                            other,
                            layers,
                            ..CustomRule::default()
                        };
                        rule.set(quantity, span);
                        rules.push(rule);
                    }
                }
            }
        }
        if rules.is_empty() {
            return Err("nothing on the board can be what it is for".to_string());
        }
        for why in unknown {
            notes.say(format!("a part of the rule \"{name}\" was left out: {why}"));
        }
        let has_area = |which: &Which| !which.areas.is_empty();
        if (rules.iter()).any(|rule| has_area(&rule.one) || has_area(&rule.other)) {
            notes.say("areas in rules count for all copper that touches them");
        }
        Ok(rules)
    }

    /// The layers with a name, or those that `outer` or `inner` stands for.
    fn layers_called(&self, name: &str) -> BTreeSet<Layer> {
        let is_inner = |layer: &Layer| matches!(layer, Layer::Inner(_));
        let layers = self.layers.iter().copied();
        match name {
            "outer" => layers.filter(|layer| !is_inner(layer)).collect(),
            "inner" => layers.filter(is_inner).collect(),
            _ => conditions::layers_like(name, &self.layers),
        }
    }

    /// What is asked for in the words of Nova. `None` if there is nothing like
    /// it.
    fn which(&mut self, asked: &Asked, quantity: Quantity) -> Result<Option<Which>, String> {
        let is_about_holes = matches!(
            quantity,
            Quantity::Drill | Quantity::HoleGap | Quantity::HoleClearance
        );
        let mut kinds: BTreeSet<Kind> = match &asked.kinds {
            Some(kinds) => kinds.clone(),
            None => Kind::ALL.into(),
        };
        let is_pad = [PADS, PAD_TYPES]
            .iter()
            .any(|what| !asked.names[*what].is_empty());
        if is_pad {
            kinds.retain(|kind| *kind == Kind::Pad);
        }
        if !is_about_holes {
            kinds.remove(&Kind::Hole);
        }
        let Some(parts) = self.parts(asked, quantity)? else {
            return Ok(None);
        };
        if kinds.is_empty() {
            return Ok(None);
        }
        if parts.any.len() + parts.not.len() > MOST_NAMES {
            return Err(TOO_MANY.to_string());
        }
        let is_all = kinds.len() == Kind::ALL.len() - usize::from(!is_about_holes);
        for names in [NETS, PAIRS, CLASSES, AREAS].map(|what| &asked.names[what]) {
            self.take_texts(names.any.iter().chain(&names.not).map(String::as_str))?;
        }
        Ok(Some(Which {
            kinds: if is_all { BTreeSet::new() } else { kinds },
            nets: patterns(&asked.names[NETS]),
            pairs: patterns(&asked.names[PAIRS]),
            classes: patterns(&asked.names[CLASSES]),
            parts: patterns(&parts),
            areas: patterns(&asked.names[AREAS]),
        }))
    }

    /// The parts that are asked for, or their pads. Kinds of footprints and
    /// pads are looked up on the board, as rules in Nova do not know them.
    fn parts(&mut self, asked: &Asked, quantity: Quantity) -> Result<Option<Names>, String> {
        let [_, _, parts, pads, types, footprints, ..] = &asked.names;
        let mut parts = parts.clone();
        if !footprints.is_empty() {
            let count = self.project.board.parts.len();
            self.work
                .take(count * (footprints.steps() + parts.steps()))?;
            let all = self.project.board.parts.values();
            let of_kind = all.filter(|part| {
                let kind = part
                    .footprint
                    .as_deref()
                    .and_then(|name| self.kinds.get(name));
                footprints.has(kind.unwrap_or(&"")) && parts.has(&part.reference)
            });
            let names: BTreeSet<&str> = of_kind.map(|part| &*part.reference).collect();
            if names.is_empty() {
                return Ok(None);
            }
            self.take_texts(names.iter().copied())?;
            parts = Names {
                any: names.into_iter().map(String::from).collect(),
                not: Vec::new(),
            };
        }
        // Only holes have such sizes, and pads that are no holes do not count.
        let is_of_hole = matches!(
            quantity,
            Quantity::Drill | Quantity::Ring | Quantity::HoleGap
        );
        let (is_smd, is_thru) = (types.has("SMD"), types.has("Through-hole"));
        if types.is_empty() || (is_smd && is_thru) || (is_of_hole && is_thru) {
            return self.with_pads(parts, pads).map(Some);
        }
        if !is_smd && !is_thru {
            return Ok(None);
        }
        self.pads_of_type(parts, pads, is_smd)
    }

    /// The pads of some parts that are all on the surface, or that all go
    /// through the board.
    fn pads_of_type(
        &mut self,
        parts: Names,
        pads: &Names,
        is_smd: bool,
    ) -> Result<Option<Names>, String> {
        let (mut found, mut is_all) = (Vec::new(), true);
        self.work
            .take(self.project.board.parts.len() * parts.steps())?;
        let all = self.project.board.parts.values();
        for part in all.filter(|part| parts.has(&part.reference)) {
            let footprint = part.footprint.as_deref();
            let footprint = footprint.and_then(|name| self.footprints.get(name));
            // Whether there are some that are wanted and some that are not.
            let mut numbers: BTreeMap<&str, [bool; 2]> = BTreeMap::new();
            let lands = footprint.map_or(&[][..], |footprint| &footprint.lands);
            self.work.take(lands.len() * pads.steps())?;
            for land in lands {
                if pads.has(&land.number) {
                    let is_wanted = (land.kind == LandKind::Smd) == is_smd;
                    numbers.entry(&land.number).or_default()[usize::from(is_wanted)] = true;
                }
            }
            for (number, has) in numbers {
                match has {
                    [true, true] => {
                        let reference = &part.reference;
                        return Err(format!(
                            "pad {number} of {reference} has a hole only in some places"
                        ));
                    }
                    [false, true] => {
                        let name = format!("{}.{number}", part.reference);
                        if found.len() == MOST_NAMES || self.room.take_texts([&*name]).is_err() {
                            return Err(TOO_MANY.to_string());
                        }
                        found.push(name);
                    }
                    _ => is_all = false,
                }
            }
        }
        if found.is_empty() {
            return Ok(None);
        }
        // They need no list if they are all alike.
        if is_all && !parts.any.is_empty() {
            return self.with_pads(parts, pads).map(Some);
        }
        Ok(Some(Names {
            any: found,
            not: Vec::new(),
        }))
    }

    /// The names of the pads of some parts.
    fn with_pads(&mut self, parts: Names, pads: &Names) -> Result<Names, String> {
        let any = match parts.any.is_empty() {
            true => vec!["*".to_string()],
            false => parts.any.clone(),
        };
        // Every one of them is named with every pad.
        let length = |names: &[String]| names.iter().map(String::len).sum::<usize>();
        let count = pads.any.len() + pads.not.len();
        let texts = any.len() * (length(&pads.any) + length(&pads.not)) + count * length(&any);
        if any.len() * count > MOST_NAMES || self.room.take(texts, 1).is_err() {
            return Err(TOO_MANY.to_string());
        }
        self.take_texts(parts.any.iter().chain(&parts.not).map(String::as_str))?;
        let of_all = |pads: &[String]| -> Vec<String> {
            let names = any.iter().flat_map(|part| {
                let names = pads.iter();
                names.map(move |pad| format!("{part}.{pad}"))
            });
            names.collect()
        };
        let not = [parts.not, of_all(&pads.not)].concat();
        let any = match pads.any.is_empty() {
            true => parts.any,
            false => of_all(&pads.any),
        };
        Ok(Names { any, not })
    }
}

/// The names as a rule has them.
fn patterns(names: &Names) -> Vec<String> {
    let not = names.not.iter().map(|name| format!("!{name}"));
    names.any.iter().cloned().chain(not).collect()
}

/// Whether there is a list or a word called so.
fn items_have(items: &[Node], name: &'static str) -> bool {
    find(items, name).is_some() || items.iter().any(|item| word(item) == Some(name))
}

/// Reads such as `(min 0.2mm) (opt 0.25mm) (max 1mm)`.
fn span(items: &[Node], quantity: Quantity) -> Option<Span> {
    let given = |name| find(items, name).and_then(|rest| measure(word(rest.first()?)?));
    let [has_least, has_usual, has_most] = quantity.has();
    let mut span = Span {
        // Some have less than nothing, for copper that may touch.
        least: given("min").filter(|_| has_least).map(|least| least.max(0)),
        ..Span::default()
    };
    if has_most {
        span.most = given("max").filter(|most| *most > 0);
    }
    if has_usual {
        span.usual = given("opt").filter(|usual| *usual > 0);
        if let (Some(least), Some(most)) = (span.least, span.most) {
            span.most = Some(most.max(least));
        }
        let (least, most) = (span.least.unwrap_or(0), span.most.unwrap_or(i64::MAX));
        span.usual = span.usual.map(|usual| usual.clamp(least, most));
    }
    (!span.is_empty()).then_some(span)
}

/// Reads a length such as `0.2mm` or `8mil`, in nanometers.
fn measure(text: &str) -> Option<i64> {
    let text = text.trim();
    let end = text.find(|c: char| c.is_ascii_alphabetic() || c == '"');
    let (number, unit) = text.split_at(end.unwrap_or(text.len()));
    let millimeters = match unit.trim() {
        "" | "mm" => 1.0,
        "um" => 0.001,
        "mil" | "mils" => 0.0254,
        "in" | "\"" => 25.4,
        _ => return None,
    };
    let number: f64 = number.trim().parse().ok()?;
    let size = number * millimeters;
    (size.abs() < 1e6).then(|| length(size))
}
