//! How the objects of a design are compared and merged, each kind by its
//! properties.

use crate::units::{Point, format_deg, format_mm};
use crate::{Area, Label, LabelKind, NoConnect, Part, PlacedSymbol, Side, Track, Wire};

/// The name of a property and its value, if it has one.
pub(super) type Property = (&'static str, Option<String>);

/// An object that can be compared and merged.
pub(super) trait Compared: Clone + PartialEq {
    /// The property that is a part of the name.
    const NAMED_BY: Option<&'static str> = None;

    /// What to call it, such as `symbol R1`.
    fn name(&self) -> String;

    /// All properties, always in the same order and number.
    fn properties(&self) -> Vec<Property>;

    /// This object with the changes that `theirs` made to `base`. What cannot
    /// be merged is told in `messages`. `base` is `None` if both sides added
    /// the object.
    fn merge(&self, base: Option<&Self>, theirs: &Self, messages: &mut Vec<String>) -> Self {
        let _ = (base, theirs);
        messages.push("it is different in ours and theirs".to_string());
        self.clone()
    }
}

/// The value that has the changes of both sides, unless they differ.
pub(super) fn pick<'a, T: PartialEq>(base: &T, ours: &'a T, theirs: &'a T) -> Option<&'a T> {
    if ours == theirs || theirs == base {
        Some(ours)
    } else if ours == base {
        Some(theirs)
    } else {
        None
    }
}

/// Merges one property and tells if it cannot be.
fn merge_property<T: Clone + PartialEq>(
    name: &str,
    base: Option<&T>,
    ours: &T,
    theirs: &T,
    text: impl Fn(&T) -> String,
    messages: &mut Vec<String>,
) -> T {
    // Without a base, a property that is not the same on both sides was set
    // differently by each.
    let picked = match base {
        Some(base) => pick(base, ours, theirs),
        None => (ours == theirs).then_some(ours),
    };
    if picked.is_none() {
        let was = base.map_or(String::new(), |base| format!(", was {}", text(base)));
        messages.push(format!(
            "{name} is {} in ours and {} in theirs{was}",
            text(ours),
            text(theirs)
        ));
    }
    picked.unwrap_or(ours).clone()
}

/// Merges where an object is and how it is turned.
fn merge_placement<T: Copy + PartialEq>(
    base: Option<T>,
    ours: T,
    theirs: T,
    messages: &mut Vec<String>,
) -> T {
    let picked = match base {
        Some(base) => pick(&base, &ours, &theirs).copied(),
        None => (ours == theirs).then_some(ours),
    };
    picked.unwrap_or_else(|| {
        messages.push("it is placed differently in ours and theirs".to_string());
        ours
    })
}

fn point_text(point: Point) -> String {
    format!("{} {}", format_mm(point.x), format_mm(point.y))
}

fn optional_text(text: &Option<String>) -> String {
    text.clone().unwrap_or_else(|| "none".to_string())
}

fn kind_text(kind: LabelKind) -> &'static str {
    match kind {
        LabelKind::Signal => "signal",
        LabelKind::Power => "power",
        LabelKind::Ground => "ground",
    }
}

fn side_text(side: Side) -> &'static str {
    match side {
        Side::Top => "top",
        Side::Bottom => "bottom",
    }
}

impl Compared for PlacedSymbol {
    const NAMED_BY: Option<&'static str> = Some("reference");

    fn name(&self) -> String {
        format!("symbol {}", self.reference)
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("reference", Some(self.reference.clone())),
            ("library", self.lib.clone()),
            ("value", Some(self.value.clone())),
            ("footprint", self.footprint.clone()),
            ("at", Some(point_text(self.at))),
            ("turn", Some(format_deg(self.turn))),
            ("flip", self.flip.then(|| "yes".to_string())),
        ]
    }

    fn merge(&self, base: Option<&Self>, theirs: &Self, messages: &mut Vec<String>) -> Self {
        let placement = |symbol: &Self| (symbol.at, symbol.turn, symbol.flip);
        let reference = merge_property(
            "reference",
            base.map(|base| &base.reference),
            &self.reference,
            &theirs.reference,
            String::clone,
            messages,
        );
        let lib = merge_property(
            "library",
            base.map(|base| &base.lib),
            &self.lib,
            &theirs.lib,
            optional_text,
            messages,
        );
        let value = merge_property(
            "value",
            base.map(|base| &base.value),
            &self.value,
            &theirs.value,
            String::clone,
            messages,
        );
        let footprint = merge_property(
            "footprint",
            base.map(|base| &base.footprint),
            &self.footprint,
            &theirs.footprint,
            optional_text,
            messages,
        );
        let (at, turn, flip) = merge_placement(
            base.map(placement),
            placement(self),
            placement(theirs),
            messages,
        );
        PlacedSymbol {
            lib,
            reference,
            value,
            footprint,
            at,
            turn,
            flip,
        }
    }
}

impl Compared for Wire {
    fn name(&self) -> String {
        "wire".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("from", Some(point_text(self.from))),
            ("to", Some(point_text(self.to))),
        ]
    }
}

impl Compared for Label {
    const NAMED_BY: Option<&'static str> = Some("name");

    fn name(&self) -> String {
        format!("label {}", self.name)
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("name", Some(self.name.clone())),
            ("kind", Some(kind_text(self.kind).to_string())),
            ("at", Some(point_text(self.at))),
        ]
    }

    fn merge(&self, base: Option<&Self>, theirs: &Self, messages: &mut Vec<String>) -> Self {
        let name = merge_property(
            "name",
            base.map(|base| &base.name),
            &self.name,
            &theirs.name,
            String::clone,
            messages,
        );
        let kind = merge_property(
            "kind",
            base.map(|base| &base.kind),
            &self.kind,
            &theirs.kind,
            |kind| kind_text(*kind).to_string(),
            messages,
        );
        let at = merge_placement(base.map(|base| base.at), self.at, theirs.at, messages);
        Label { name, kind, at }
    }
}

impl Compared for NoConnect {
    fn name(&self) -> String {
        "no-connect".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        vec![("at", Some(point_text(self.at)))]
    }
}

impl Compared for Area {
    fn name(&self) -> String {
        "outline".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("from", Some(point_text(self.from))),
            ("to", Some(point_text(self.to))),
        ]
    }
}

impl Compared for Part {
    const NAMED_BY: Option<&'static str> = Some("reference");

    fn name(&self) -> String {
        format!("part {}", self.reference)
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("reference", Some(self.reference.clone())),
            ("symbol", self.symbol.map(|id| id.to_string())),
            ("footprint", self.footprint.clone()),
            ("at", Some(point_text(self.at))),
            ("turn", Some(format_deg(self.turn))),
            ("side", Some(side_text(self.side).to_string())),
        ]
    }

    fn merge(&self, base: Option<&Self>, theirs: &Self, messages: &mut Vec<String>) -> Self {
        let placement = |part: &Self| (part.at, part.turn, part.side);
        let reference = merge_property(
            "reference",
            base.map(|base| &base.reference),
            &self.reference,
            &theirs.reference,
            String::clone,
            messages,
        );
        let symbol = merge_property(
            "symbol",
            base.map(|base| &base.symbol),
            &self.symbol,
            &theirs.symbol,
            |id| id.map_or("none".to_string(), |id| id.to_string()),
            messages,
        );
        let footprint = merge_property(
            "footprint",
            base.map(|base| &base.footprint),
            &self.footprint,
            &theirs.footprint,
            optional_text,
            messages,
        );
        let (at, turn, side) = merge_placement(
            base.map(placement),
            placement(self),
            placement(theirs),
            messages,
        );
        Part {
            symbol,
            footprint,
            reference,
            at,
            turn,
            side,
        }
    }
}

impl Compared for Track {
    fn name(&self) -> String {
        "track".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("from", Some(point_text(self.from))),
            ("to", Some(point_text(self.to))),
            ("width", Some(format_mm(self.width))),
            ("side", Some(side_text(self.side).to_string())),
        ]
    }
}
