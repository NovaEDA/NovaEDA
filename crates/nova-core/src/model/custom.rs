//! Rules of a board that are only for some of its copper and holes.

use std::collections::{BTreeMap, BTreeSet};

use super::Layer;
use super::rules::is_name_like;

/// A rule for some of the copper and the holes of a board. It counts instead
/// of what the classes and the limits say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CustomRule {
    /// What it is called.
    pub name: String,
    /// What it is for.
    pub one: Which,
    /// What a distance is measured to. The two can be the other way round.
    /// Sizes do not depend on it.
    pub other: Which,
    /// The layers it is for, or none if it is for all of them.
    pub layers: BTreeSet<Layer>,
    /// What it wants. None of the spans is empty.
    pub values: BTreeMap<Quantity, Span>,
}

/// Some of the things on a board. What is empty is not looked at, and the
/// rest has to be right all together.
///
/// In a name a `*` stands for any letters and a `?` for a single one. With a
/// `!` before it, it is for everything that is not called so.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Which {
    /// What they are.
    pub kinds: BTreeSet<Kind>,
    /// The names of their nets.
    pub nets: Vec<String>,
    /// The names of the signals that their nets carry together with another
    /// one, such as `USB_D` for `USB_D+` and `USB_D-`.
    pub pairs: Vec<String>,
    /// The names of the classes of their nets.
    pub classes: Vec<String>,
    /// The references of the parts they belong to. With a dot and a number
    /// after it, such as `U3.17`, it is only that pad.
    pub parts: Vec<String>,
    /// The names of the areas they are in.
    pub areas: Vec<String>,
}

/// What something on a board is, for a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A track.
    Track,
    /// A via, with its hole.
    Via,
    /// A land of a part, with its hole.
    Pad,
    /// The copper of a zone.
    Zone,
    /// Something drawn in copper.
    Drawing,
    /// A hole without copper.
    Hole,
}

impl Kind {
    /// All of them.
    pub const ALL: [Kind; 6] = [
        Kind::Track,
        Kind::Via,
        Kind::Pad,
        Kind::Zone,
        Kind::Drawing,
        Kind::Hole,
    ];

    /// What it is called in files, such as `track`.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Track => "track",
            Kind::Via => "via",
            Kind::Pad => "pad",
            Kind::Zone => "zone",
            Kind::Drawing => "drawing",
            Kind::Hole => "hole",
        }
    }
}

/// What a rule can want something of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Quantity {
    /// From copper to copper of another net.
    Clearance,
    /// The width of tracks and lines.
    Width,
    /// The diameter of vias.
    Via,
    /// The diameter of holes.
    Drill,
    /// The copper around holes.
    Ring,
    /// From one hole to the next.
    HoleGap,
    /// From a hole to copper that does not belong to it.
    HoleClearance,
    /// From copper to the edge of the board.
    EdgeClearance,
    /// Between the tracks of two nets that carry a signal together.
    PairGap,
    /// How long the tracks of such nets are where they are not side by side.
    Uncoupled,
    /// How long all tracks and vias of a net are.
    Length,
    /// How much longer one of two such nets is than the other one.
    Skew,
    /// How much longer the longest of all nets that a rule is for is than the
    /// shortest one.
    Spread,
}

impl Quantity {
    /// All of them.
    pub const ALL: [Quantity; 13] = [
        Quantity::Clearance,
        Quantity::Width,
        Quantity::Via,
        Quantity::Drill,
        Quantity::Ring,
        Quantity::HoleGap,
        Quantity::HoleClearance,
        Quantity::EdgeClearance,
        Quantity::PairGap,
        Quantity::Uncoupled,
        Quantity::Length,
        Quantity::Skew,
        Quantity::Spread,
    ];

    /// What it is called in files, such as `hole-gap`.
    pub fn name(self) -> &'static str {
        match self {
            Quantity::Clearance => "clearance",
            Quantity::Width => "width",
            Quantity::Via => "via",
            Quantity::Drill => "drill",
            Quantity::Ring => "ring",
            Quantity::HoleGap => "hole-gap",
            Quantity::HoleClearance => "hole-clearance",
            Quantity::EdgeClearance => "edge-clearance",
            Quantity::PairGap => "pair-gap",
            Quantity::Uncoupled => "uncoupled",
            Quantity::Length => "length",
            Quantity::Skew => "skew",
            Quantity::Spread => "spread",
        }
    }

    /// Whether there is a least, a usual one and a most of it. What is chosen
    /// when something is drawn has all of them.
    pub fn has(self) -> [bool; 3] {
        match self {
            Quantity::Width
            | Quantity::Via
            | Quantity::Drill
            | Quantity::PairGap
            | Quantity::Length => [true; 3],
            Quantity::Uncoupled | Quantity::Skew | Quantity::Spread => [false, false, true],
            _ => [true, false, false],
        }
    }

    /// Whether it is from one thing to another one.
    pub fn is_between(self) -> bool {
        matches!(
            self,
            Quantity::Clearance | Quantity::HoleGap | Quantity::HoleClearance
        )
    }
}

/// From where to where a length may be, in nanometers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Span {
    /// The least that is enough.
    pub least: Option<i64>,
    /// What it is unless it is chosen otherwise.
    pub usual: Option<i64>,
    /// The most that it may be.
    pub most: Option<i64>,
}

impl Span {
    /// A span without an end.
    pub fn from(least: i64) -> Self {
        Span {
            least: Some(least),
            ..Span::default()
        }
    }

    /// Whether it says nothing.
    pub fn is_empty(&self) -> bool {
        *self == Span::default()
    }

    /// Whether none of its lengths is less than one before it.
    pub fn is_in_order(&self) -> bool {
        self.named().map(|(_, length)| length).is_sorted()
    }

    /// The lengths that are given, with what each is called in files.
    pub fn named(&self) -> impl Iterator<Item = (&'static str, i64)> {
        let all = [
            ("min", self.least),
            ("usual", self.usual),
            ("max", self.most),
        ];
        let given = all.into_iter();
        given.filter_map(|(name, length)| Some((name, length?)))
    }
}

/// What a rule can ask about something on a board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thing<'t> {
    /// What it is.
    pub kind: Kind,
    /// Its net.
    pub net: Option<&'t str>,
    /// The signal that its net carries together with another one.
    pub pair: Option<&'t str>,
    /// The class of its net.
    pub class: Option<&'t str>,
    /// The reference of the part it belongs to.
    pub part: Option<&'t str>,
    /// Its number, if it is a pad.
    pub pad: Option<&'t str>,
    /// The names of the areas it is in.
    pub areas: Vec<&'t str>,
}

impl Which {
    /// Whether this is all that there is.
    pub fn is_all(&self) -> bool {
        *self == Which::default()
    }

    /// Whether something is one of them.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Kind, Thing, Which};
    ///
    /// let track = |net| Thing {
    ///     kind: Kind::Track,
    ///     net: Some(net),
    ///     pair: None,
    ///     class: None,
    ///     part: None,
    ///     pad: None,
    ///     areas: vec![],
    /// };
    /// let which = Which {
    ///     nets: vec!["USB_*".into(), "!USB_GND".into()],
    ///     ..Which::default()
    /// };
    /// assert!(which.has(&track("USB_D+")));
    /// assert!(!which.has(&track("USB_GND")));
    /// assert!(!which.has(&track("GND")));
    /// ```
    pub fn has(&self, thing: &Thing) -> bool {
        (self.kinds.is_empty() || self.kinds.contains(&thing.kind))
            && is_called(&self.nets, thing.net.as_slice())
            && is_called(&self.pairs, thing.pair.as_slice())
            && is_called(&self.classes, thing.class.as_slice())
            && self.has_part(thing)
            && is_called(&self.areas, &thing.areas)
    }
}

impl Which {
    /// Whether this names single pads of parts.
    pub fn is_about_pads(&self) -> bool {
        self.parts.iter().any(|part| part.contains('.'))
    }

    fn has_part(&self, thing: &Thing) -> bool {
        match (thing.part, thing.pad) {
            (Some(part), Some(pad)) if self.is_about_pads() => {
                is_called(&self.parts, &[part, &format!("{part}.{pad}")])
            }
            (part, _) => is_called(&self.parts, part.as_slice()),
        }
    }
}

/// Whether one of the names is wanted, and none of them is not.
fn is_called(wanted: &[String], names: &[&str]) -> bool {
    let is_like = |pattern: &str| names.iter().any(|name| is_name_like(pattern, name));
    let (mut is_one, mut is_any) = (false, true);
    for pattern in wanted {
        match pattern.strip_prefix('!') {
            Some(pattern) if is_like(pattern) => return false,
            Some(_) => {}
            None => (is_one, is_any) = (is_one || is_like(pattern), false),
        }
    }
    is_one || is_any
}

impl CustomRule {
    /// Whether it says something about a layer.
    pub fn is_on(&self, layer: Layer) -> bool {
        self.layers.is_empty() || self.layers.contains(&layer)
    }

    /// Sets what it wants of a quantity, or nothing if the span is empty.
    pub fn set(&mut self, quantity: Quantity, span: Span) {
        match span.is_empty() {
            true => self.values.remove(&quantity),
            false => self.values.insert(quantity, span),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thing() -> Thing<'static> {
        Thing {
            kind: Kind::Pad,
            net: Some("VBUS"),
            pair: Some("USB"),
            class: Some("power"),
            part: Some("U3"),
            pad: Some("17"),
            areas: vec!["left", "BGA"],
        }
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn everything_that_is_asked_has_to_be_right() {
        assert!(Which::default().has(&thing()));
        let mut which = Which {
            kinds: [Kind::Pad, Kind::Via].into(),
            nets: names(&["GND", "V*"]),
            pairs: names(&["*"]),
            classes: names(&["power"]),
            parts: names(&["U?"]),
            areas: names(&["BGA"]),
        };
        assert!(which.has(&thing()));
        for change in [
            |which: &mut Which| which.kinds = [Kind::Track].into(),
            |which: &mut Which| which.nets = names(&["GND"]),
            |which: &mut Which| which.pairs = names(&["!USB"]),
            |which: &mut Which| which.classes = names(&["signal"]),
            |which: &mut Which| which.parts = names(&["R*"]),
            |which: &mut Which| which.areas = names(&["right"]),
        ] {
            let mut other = which.clone();
            change(&mut other);
            assert!(!other.has(&thing()), "{other:?}");
        }
        which.nets.clear();
        assert!(which.has(&Thing {
            net: None,
            ..thing()
        }));
    }

    #[test]
    fn a_name_can_be_left_out() {
        let with = |classes: &[&str]| Which {
            classes: names(classes),
            ..Which::default()
        };
        let nameless = Thing {
            class: None,
            ..thing()
        };
        for (classes, has, has_nameless) in [
            (&["!power"][..], false, true),
            (&["!signal"], true, true),
            // Nets that no class has.
            (&["!*"], false, true),
            (&["*"], true, false),
            (&["p*", "!power"], false, false),
            (&["!signal", "power"], true, false),
        ] {
            assert_eq!(with(classes).has(&thing()), has, "{classes:?}");
            assert_eq!(with(classes).has(&nameless), has_nameless, "{classes:?}");
        }
        // It is in no area of that name, whatever else it is in.
        let outside = Which {
            areas: names(&["!BGA"]),
            ..Which::default()
        };
        assert!(!outside.has(&thing()));
    }

    #[test]
    fn a_pad_is_named_with_its_part() {
        let with = |parts: &[&str]| Which {
            parts: names(parts),
            ..Which::default()
        };
        for (parts, has) in [
            (&["U3.17"][..], true),
            (&["U3.1"], false),
            (&["*.17"], true),
            (&["U3"], true),
            (&["U3", "!U3.17"], false),
            (&["U3", "!U3.1"], true),
        ] {
            assert_eq!(with(parts).has(&thing()), has, "{parts:?}");
        }
        assert!(with(&["U3.17"]).is_about_pads() && !with(&["U3"]).is_about_pads());
        // A hole of a part is no pad of it.
        let hole = Thing {
            kind: Kind::Hole,
            pad: None,
            ..thing()
        };
        assert!(!with(&["U3.17"]).has(&hole) && with(&["U3"]).has(&hole));
    }

    #[test]
    fn a_span_has_its_lengths_in_order() {
        let span = |least, usual, most| Span { least, usual, most };
        assert!(span(Some(1), Some(2), Some(2)).is_in_order());
        assert!(span(None, Some(2), None).is_in_order());
        assert!(Span::default().is_in_order());
        assert!(!span(Some(3), None, Some(2)).is_in_order());
        assert!(!span(Some(3), Some(2), None).is_in_order());
    }

    #[test]
    fn an_empty_span_is_not_kept() {
        let mut rule = CustomRule::default();
        rule.set(Quantity::Width, Span::from(5));
        assert_eq!(rule.values[&Quantity::Width].least, Some(5));
        rule.set(Quantity::Width, Span::default());
        assert!(rule.values.is_empty());
        assert!(rule.is_on(Layer::Bottom));
        rule.layers.insert(Layer::Top);
        assert!(rule.is_on(Layer::Top) && !rule.is_on(Layer::Bottom));
    }
}
