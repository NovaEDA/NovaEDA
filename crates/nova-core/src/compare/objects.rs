//! How the objects of a schematic are compared and merged, each kind by its
//! properties, and what the objects of a board need for it too.

use std::collections::{BTreeMap, BTreeSet};

use crate::units::{Point, format_deg, format_mm};
use crate::{
    Block, BlockPin, BomLayout, Build, Bundle, Contour, Exception, Fields, Frame, Heading, Id, Ink,
    InkShape, Label, LabelKind, Level, Levels, NoConnect, PlacedSymbol, PlacedUnit, Sheet, Side,
    Sketch, Spice, Swaps, Variation, Wire,
};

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
pub(super) fn merge_property<T: Clone + PartialEq>(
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
pub(super) fn merge_placement<T: Clone + PartialEq>(
    base: Option<T>,
    ours: T,
    theirs: T,
    messages: &mut Vec<String>,
) -> T {
    let picked = match base {
        Some(base) => pick(&base, &ours, &theirs).cloned(),
        None => (ours == theirs).then(|| ours.clone()),
    };
    picked.unwrap_or_else(|| {
        messages.push("it is placed differently in ours and theirs".to_string());
        ours
    })
}

pub(super) fn point_text(point: Point) -> String {
    format!("{} {}", format_mm(point.x), format_mm(point.y))
}

pub(super) fn optional_text(text: &Option<String>) -> String {
    text.clone().unwrap_or_else(|| "none".to_string())
}

fn kind_text(kind: LabelKind) -> &'static str {
    match kind {
        LabelKind::Signal => "signal",
        LabelKind::Global => "global",
        LabelKind::Power => "power",
        LabelKind::Ground => "ground",
        LabelKind::Port => "port",
    }
}

pub(super) fn side_text(side: Side) -> &'static str {
    match side {
        Side::Top => "top",
        Side::Bottom => "bottom",
    }
}

fn fitted_text(is_left_out: bool) -> &'static str {
    match is_left_out {
        true => "not fitted",
        false => "fitted",
    }
}

fn fitted_property(build: &Build) -> Property {
    ("fitted", build.is_left_out.then(|| "no".to_string()))
}

/// What is different in a variant, such as `not fitted` or `value 10k`.
fn variation_text(variation: Option<&Variation>) -> String {
    let Some(variation) = variation else {
        return "as in the design".to_string();
    };
    let is_fitted = variation.is_fitted;
    let fitted = is_fitted.map(|is_fitted| fitted_text(!is_fitted).to_string());
    let value = (variation.value.as_ref()).map(|value| format!("value {value}"));
    let lib = (variation.lib.as_ref()).map(|lib| format!("library {lib}"));
    let fields = fields_text(&variation.fields);
    let texts = [fitted, value, lib, fields].into_iter().flatten();
    texts.collect::<Vec<_>>().join(", ")
}

/// Such as `Manufacturer: Acme, Tolerance: 1%`, if something is said.
fn fields_text(fields: &Fields) -> Option<String> {
    let texts = fields.iter().map(|(name, text)| format!("{name}: {text}"));
    let text = texts.collect::<Vec<_>>().join(", ");
    (!text.is_empty()).then_some(text)
}

/// Merges what is said about a part. Each field is a property of its own.
fn merge_fields(
    base: Option<&Fields>,
    ours: &Fields,
    theirs: &Fields,
    messages: &mut Vec<String>,
) -> Fields {
    let names: BTreeSet<_> = ours.keys().chain(theirs.keys()).collect();
    let merged = names.into_iter().filter_map(|name| {
        let text = merge_property(
            &format!("field {name}"),
            base.map(|base| base.get(name)).as_ref(),
            &ours.get(name),
            &theirs.get(name),
            |text| text.map_or_else(|| "none".to_string(), String::clone),
            messages,
        );
        Some((name.clone(), text?.clone()))
    });
    merged.collect()
}

fn variants_property(build: &Build) -> Property {
    let variants = build.variants.iter();
    let texts =
        variants.map(|(name, variation)| format!("{name}: {}", variation_text(Some(variation))));
    let text = texts.collect::<Vec<_>>().join("; ");
    ("variants", Some(text).filter(|text| !text.is_empty()))
}

/// Merges what is built. Each variant is a property of its own.
fn merge_build(
    base: Option<&Build>,
    ours: &Build,
    theirs: &Build,
    messages: &mut Vec<String>,
) -> Build {
    let is_left_out = merge_property(
        "it",
        base.map(|base| &base.is_left_out),
        &ours.is_left_out,
        &theirs.is_left_out,
        |is_left_out| fitted_text(*is_left_out).to_string(),
        messages,
    );
    let mut variants = BTreeMap::new();
    let names: BTreeSet<_> = ours.variants.keys().chain(theirs.variants.keys()).collect();
    for name in names {
        let old = base.map(|base| base.variants.get(name));
        let variation = merge_property(
            &format!("variant {name}"),
            old.as_ref(),
            &ours.variants.get(name),
            &theirs.variants.get(name),
            |variation| variation_text(*variation),
            messages,
        );
        variants.extend(variation.map(|variation| (name.clone(), variation.clone())));
    }
    Build {
        is_left_out,
        variants,
    }
}

/// What a symbol is in a simulation, if something is said about it.
fn simulated(spice: &Spice) -> Option<String> {
    (!spice.is_empty()).then(|| spice.to_string())
}

/// Which pins of a symbol have changed places, if some have.
fn swapped(swaps: &Swaps) -> Option<String> {
    (!swaps.is_empty()).then(|| swaps.to_string())
}

impl Compared for Sheet {
    const NAMED_BY: Option<&'static str> = Some("name");

    fn name(&self) -> String {
        format!("sheet {}", self.title())
    }

    fn properties(&self) -> Vec<Property> {
        let given = |text: &str| Some(text.to_string()).filter(|text| !text.is_empty());
        let paper = |frame: Frame| {
            let is_upright = frame.size.height > frame.size.width;
            let way = if is_upright { " upright" } else { "" };
            format!("{}{way} at {}", frame.paper_name(), point_text(frame.at))
        };
        vec![
            ("name", given(&self.name)),
            ("file", given(&self.file)),
            ("paper", self.frame.map(paper)),
        ]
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
            ("unit", self.unit.clone()),
            ("value", Some(self.value.clone())),
            ("footprint", self.footprint.clone()),
            ("fields", fields_text(&self.fields)),
            ("at", Some(point_text(self.at))),
            ("turn", Some(format_deg(self.turn))),
            ("flip", self.flip.then(|| "yes".to_string())),
            fitted_property(&self.build),
            variants_property(&self.build),
            ("simulation", simulated(&self.spice)),
            ("swapped pins", swapped(&self.swaps)),
        ]
    }

    fn merge(&self, base: Option<&Self>, theirs: &Self, messages: &mut Vec<String>) -> Self {
        // Its pins are where they are by all of this.
        let placement = |symbol: &Self| (symbol.unit.clone(), symbol.at, symbol.turn, symbol.flip);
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
        let fields = merge_fields(
            base.map(|base| &base.fields),
            &self.fields,
            &theirs.fields,
            messages,
        );
        let (unit, at, turn, flip) = merge_placement(
            base.map(placement),
            placement(self),
            placement(theirs),
            messages,
        );
        let build = merge_build(
            base.map(|base| &base.build),
            &self.build,
            &theirs.build,
            messages,
        );
        let spice = merge_property(
            "simulation",
            base.map(|base| &base.spice),
            &self.spice,
            &theirs.spice,
            |spice| simulated(spice).unwrap_or_else(|| "none".to_string()),
            messages,
        );
        let swaps = merge_property(
            "swapped pins",
            base.map(|base| &base.swaps),
            &self.swaps,
            &theirs.swaps,
            |swaps| swapped(swaps).unwrap_or_else(|| "none".to_string()),
            messages,
        );
        PlacedSymbol {
            sheet: self.sheet,
            lib,
            unit,
            reference,
            value,
            footprint,
            fields,
            at,
            turn,
            flip,
            build,
            spice,
            swaps,
        }
    }
}

impl Compared for PlacedUnit {
    fn name(&self) -> String {
        format!("unit {}", self.unit)
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("unit", Some(self.unit.clone())),
            ("at", Some(point_text(self.at))),
            ("turn", Some(format_deg(self.turn))),
            ("flip", self.flip.then(|| "yes".to_string())),
        ]
    }

    fn merge(&self, base: Option<&Self>, theirs: &Self, messages: &mut Vec<String>) -> Self {
        // Its pins are where they are by all of this.
        let placement = |unit: &Self| Self {
            sheet: self.sheet,
            ..unit.clone()
        };
        merge_placement(
            base.map(placement),
            placement(self),
            placement(theirs),
            messages,
        )
    }
}

/// A unit with what its part is called.
#[derive(Clone, PartialEq)]
pub(super) struct UnitOf {
    pub(super) unit: PlacedUnit,
    pub(super) reference: String,
}

impl Compared for UnitOf {
    fn name(&self) -> String {
        match &*self.reference {
            "" => self.unit.name(),
            reference => format!("unit {} of {reference}", self.unit.unit),
        }
    }

    fn properties(&self) -> Vec<Property> {
        self.unit.properties()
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

/// A line that stands for several nets.
#[derive(Clone, PartialEq)]
pub(super) struct Bus(pub(super) Wire);

impl Compared for Bus {
    fn name(&self) -> String {
        "bus".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        self.0.properties()
    }
}

/// The columns of the bill of materials, and what its lines have in common.
impl Compared for BomLayout {
    fn name(&self) -> String {
        "bill of materials".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        let columns = self.columns.iter().map(|column| match &*column.title {
            "" => column.name.clone(),
            title => format!("{} as {title}", column.name),
        });
        let columns: Vec<String> = columns.collect();
        let given = |names: &[String]| (!names.is_empty()).then(|| names.join(", "));
        vec![
            ("columns", given(&columns)),
            ("grouped by", given(&self.group_by)),
        ]
    }
}

/// What is written in the title block of the sheets.
impl Compared for Heading {
    fn name(&self) -> String {
        "title block".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        let given = |text: &str| Some(text.to_string()).filter(|text| !text.is_empty());
        vec![
            ("title", given(&self.title)),
            ("company", given(&self.company)),
            ("revision", given(&self.revision)),
            ("date", given(&self.date)),
            ("notes", given(&self.notes.join(" / "))),
        ]
    }
}

/// How bad it is to be against the electrical rules.
#[derive(Clone, PartialEq)]
pub(super) struct ErcLevels(pub(super) Levels);

impl Compared for ErcLevels {
    fn name(&self) -> String {
        "electrical rules".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        vec![("severities", levels_text(&self.0))]
    }
}

/// Such as `loose-end off; print error`, if something is said.
pub(super) fn levels_text(levels: &Levels) -> Option<String> {
    let words = levels.iter().map(|(rule, level)| match level {
        Some(Level::Error) => format!("{rule} error"),
        Some(Level::Warning) => format!("{rule} warning"),
        None => format!("{rule} off"),
    });
    let text = words.collect::<Vec<_>>().join("; ");
    (!text.is_empty()).then_some(text)
}

impl Compared for Exception {
    fn name(&self) -> String {
        format!("exception to {}", self.rule)
    }

    fn properties(&self) -> Vec<Property> {
        let about: Vec<String> = self.about.iter().map(Id::to_string).collect();
        vec![
            ("about", Some(about.join(" "))),
            ("says", Some(self.says.clone())),
            ("note", (!self.note.is_empty()).then(|| self.note.clone())),
        ]
    }
}

impl Compared for Bundle {
    const NAMED_BY: Option<&'static str> = Some("name");

    fn name(&self) -> String {
        format!("group {}", self.name).trim_end().to_string()
    }

    fn properties(&self) -> Vec<Property> {
        let members: Vec<String> = self.members.iter().map(Id::to_string).collect();
        vec![
            ("name", Some(self.name.clone())),
            ("members", Some(members.join(" "))),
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
        // What one side put in is in it, and what one side took out is not.
        let is_old = |id: &Id| base.is_some_and(|base| base.members.contains(id));
        let all = self.members.union(&theirs.members);
        let both = |id: &Id| self.members.contains(id) && theirs.members.contains(id);
        let is_moved = base.is_some_and(|base| base.sheet != self.sheet);
        Bundle {
            sheet: if is_moved { self.sheet } else { theirs.sheet },
            name,
            members: (all.filter(|id| both(id) || !is_old(id)).copied()).collect(),
        }
    }
}

impl Compared for Block {
    const NAMED_BY: Option<&'static str> = Some("name");

    fn name(&self) -> String {
        format!("block {}", self.name)
    }

    fn properties(&self) -> Vec<Property> {
        let size = format!(
            "{} {}",
            format_mm(self.size.width),
            format_mm(self.size.height)
        );
        let references: Vec<&str> = self.references.values().map(String::as_str).collect();
        let given = Some(references.join(" ")).filter(|text| !text.is_empty());
        vec![
            ("name", Some(self.name.clone())),
            ("sheet", Some(self.file.clone())),
            ("at", Some(point_text(self.at))),
            ("size", Some(size)),
            ("pins", Some(pins_text(&self.pins))),
            ("references", given),
            fitted_property(&self.build),
            variants_property(&self.build),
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
        let file = merge_property(
            "sheet",
            base.map(|base| &base.file),
            &self.file,
            &theirs.file,
            String::clone,
            messages,
        );
        // The pins are where the block is.
        let frame = |block: &Self| (block.at, block.size, block.pins.clone());
        let base_frame = base.map(frame);
        let (ours_frame, theirs_frame) = (frame(self), frame(theirs));
        let picked = match &base_frame {
            Some(base) => pick(base, &ours_frame, &theirs_frame),
            None => (ours_frame == theirs_frame).then_some(&ours_frame),
        };
        if picked.is_none() {
            messages.push("it is drawn differently in ours and theirs".to_string());
        }
        let (at, size, pins) = picked.unwrap_or(&ours_frame).clone();
        let mut references = BTreeMap::new();
        let keys: BTreeSet<_> = (self.references.keys())
            .chain(theirs.references.keys())
            .collect();
        for key in keys {
            let (ours, theirs) = (self.references.get(key), theirs.references.get(key));
            let old = base.map(|base| base.references.get(key));
            let reference = merge_property(
                "reference",
                old.as_ref(),
                &ours,
                &theirs,
                |reference| reference.cloned().unwrap_or("none".to_string()),
                messages,
            );
            references.extend(reference.map(|reference| (key.clone(), reference.clone())));
        }
        let build = merge_build(
            base.map(|base| &base.build),
            &self.build,
            &theirs.build,
            messages,
        );
        Block {
            sheet: self.sheet,
            file,
            name,
            at,
            size,
            pins,
            references,
            build,
        }
    }
}

fn pins_text(pins: &[BlockPin]) -> String {
    let pins = pins.iter();
    let pins = pins.map(|pin| format!("{} at {}", pin.name, point_text(pin.at)));
    match pins.collect::<Vec<_>>().join(", ") {
        text if text.is_empty() => "none".to_string(),
        text => text,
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
        Label {
            sheet: self.sheet,
            name,
            kind,
            at,
        }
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

impl Compared for Sketch {
    fn name(&self) -> String {
        ink_name(&self.ink)
    }

    fn properties(&self) -> Vec<Property> {
        ink_properties(&self.ink)
    }
}

pub(super) fn ink_name(ink: &Ink) -> String {
    match &ink.shape {
        InkShape::Text(text) => format!("text {}", text.text),
        _ => "drawing".to_string(),
    }
}

/// As many for each shape, so that two of them can be compared.
pub(super) fn ink_properties(ink: &Ink) -> Vec<Property> {
    let point = |point: &Point| Some(point_text(*point));
    let yes = |is: bool| is.then(|| "yes".to_string());
    let (mut points, mut corners) = ([None, None, None], None);
    let (mut size, mut turn, mut filled) = (None, None, None);
    match &ink.shape {
        InkShape::Line { from, to } => points = [point(from), None, point(to)],
        InkShape::Arc { from, over, to } => {
            points = [point(from), point(over), point(to)];
        }
        InkShape::Circle {
            at,
            radius,
            filled: is_filled,
        } => {
            points[0] = point(at);
            (size, filled) = (Some(format_mm(*radius)), yes(*is_filled));
        }
        InkShape::Polygon {
            contour,
            filled: is_filled,
        } => (corners, filled) = (Some(corners_text(contour)), yes(*is_filled)),
        InkShape::Text(text) => {
            points[0] = point(&text.at);
            (size, turn) = (Some(format_mm(text.size)), Some(format_deg(text.turn)));
        }
    }
    let [at, over, to] = points;
    vec![
        ("at", at),
        ("over", over),
        ("to", to),
        ("size", size),
        ("turn", turn),
        ("filled", filled),
        ("points", corners),
        ("width", Some(format_mm(ink.width))),
    ]
}

pub(super) fn corners_text(contour: &Contour) -> String {
    let corners = contour.corners.iter().map(|corner| match corner.over {
        None => point_text(corner.at),
        Some(over) => format!("{} over {}", point_text(corner.at), point_text(over)),
    });
    corners.collect::<Vec<_>>().join(" ")
}
