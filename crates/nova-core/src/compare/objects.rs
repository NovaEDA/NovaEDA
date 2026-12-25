//! How the objects of a design are compared and merged, each kind by its
//! properties.

use std::collections::{BTreeMap, BTreeSet};

use crate::units::{Point, format_deg, format_mm};
use crate::{
    Barred, Block, BlockPin, Board, Build, Caption, Contour, CustomRule, Dimension, Drawing, Hole,
    Ink, InkShape, Joint, Keepout, Label, LabelKind, NoConnect, Part, PlacedSymbol, Plane, Rules,
    Sheet, Side, Size, Sketch, Spice, Teardrops, Track, Variation, Via, Wire, Zone,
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
        LabelKind::Global => "global",
        LabelKind::Power => "power",
        LabelKind::Ground => "ground",
        LabelKind::Port => "port",
    }
}

fn side_text(side: Side) -> &'static str {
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
    let texts = [fitted, value, lib].into_iter().flatten();
    texts.collect::<Vec<_>>().join(", ")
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

impl Compared for Sheet {
    const NAMED_BY: Option<&'static str> = Some("name");

    fn name(&self) -> String {
        format!("sheet {}", self.title())
    }

    fn properties(&self) -> Vec<Property> {
        let given = |text: &str| Some(text.to_string()).filter(|text| !text.is_empty());
        vec![("name", given(&self.name)), ("file", given(&self.file))]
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
            fitted_property(&self.build),
            variants_property(&self.build),
            ("simulation", simulated(&self.spice)),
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
        PlacedSymbol {
            sheet: self.sheet,
            lib,
            reference,
            value,
            footprint,
            at,
            turn,
            flip,
            build,
            spice,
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

/// What a board has only once, besides its outline.
#[derive(Clone, PartialEq)]
pub(super) struct Setup {
    layers: u8,
    rules: Rules,
}

impl Setup {
    pub(super) fn of(board: &Board) -> Self {
        Setup {
            layers: board.layers,
            rules: board.rules.clone(),
        }
    }
}

impl Compared for Setup {
    fn name(&self) -> String {
        "board".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        let (defaults, limits) = (&self.rules.defaults, &self.rules.limits);
        let making = &self.rules.making;
        let vias = if making.open_vias { "open" } else { "covered" };
        let length = |length| Some(format_mm(length));
        let on = [
            (making.teardrops.pads, "pads"),
            (making.teardrops.vias, "vias"),
        ];
        let on: Vec<&str> = (on.into_iter().filter(|(is_on, _)| *is_on))
            .map(|(_, name)| name)
            .collect();
        let drops = (!on.is_empty()).then(|| {
            let Teardrops { length, width, .. } = making.teardrops;
            format!("{} {length}% {width}%", on.join(" "))
        });
        let classes = self.rules.classes.iter().map(|class| {
            let (nets, sizes) = (class.nets.join(" "), &class.sizes);
            let [clearance, width] = [sizes.clearance, sizes.width].map(format_mm);
            let [via, drill] = [sizes.via, sizes.drill].map(format_mm);
            format!("{} {clearance} {width} {via} {drill} {nets}", class.name)
        });
        let classes = classes.collect::<Vec<_>>().join("; ");
        let custom: Vec<String> = self.rules.custom.iter().map(rule_text).collect();
        let custom = custom.join("; ");
        vec![
            ("layers", Some(self.layers.to_string())),
            ("clearance", length(defaults.clearance)),
            ("track width", length(defaults.width)),
            ("via size", length(defaults.via)),
            ("via drill", length(defaults.drill)),
            ("classes", (!classes.is_empty()).then_some(classes)),
            ("rules", (!custom.is_empty()).then_some(custom)),
            ("least clearance", length(limits.clearance)),
            ("least width", length(limits.width)),
            ("least via", length(limits.via)),
            ("least drill", length(limits.drill)),
            ("least ring", length(limits.ring)),
            ("least hole gap", length(limits.hole_gap)),
            ("least hole clearance", length(limits.hole_clearance)),
            ("least edge clearance", length(limits.edge_clearance)),
            ("mask", length(limits.mask)),
            ("thickness", length(making.thickness)),
            ("paste", length(making.paste)),
            ("teardrops", drops),
            ("vias", Some(vias.to_string())),
        ]
    }
}

/// A rule with all that it says, such as `HV: classes HV, to classes !HV,
/// clearance min 1.5mm`.
fn rule_text(rule: &CustomRule) -> String {
    let mut parts = Vec::new();
    for (to, which) in [("", &rule.one), ("to ", &rule.other)] {
        let kinds: Vec<_> = which.kinds.iter().map(|kind| kind.name()).collect();
        for (what, names) in [
            ("kinds", kinds.join(" ")),
            ("nets", which.nets.join(" ")),
            ("classes", which.classes.join(" ")),
            ("parts", which.parts.join(" ")),
            ("areas", which.areas.join(" ")),
        ] {
            if !names.is_empty() {
                parts.push(format!("{to}{what} {names}"));
            }
        }
    }
    parts.extend(list(&rule.layers).map(|layers| format!("layers {layers}")));
    for (quantity, span) in &rule.values {
        let lengths = span.named();
        let lengths = lengths.map(|(name, length)| format!(" {name} {}", format_mm(length)));
        parts.push(quantity.name().to_string() + &lengths.collect::<String>());
    }
    format!("{}: {}", rule.name, parts.join(", "))
}

/// The line around the board.
#[derive(Clone, PartialEq)]
pub(super) struct Outline(pub(super) Contour);

impl Compared for Outline {
    fn name(&self) -> String {
        "outline".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        contour_properties(&self.0)
    }
}

impl Compared for Contour {
    fn name(&self) -> String {
        "cut".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        contour_properties(self)
    }
}

/// The corners of a line, or two of them if it is a rectangle.
fn contour_properties(contour: &Contour) -> Vec<Property> {
    let area = contour.as_rectangle();
    vec![
        ("from", area.map(|area| point_text(area.from))),
        ("to", area.map(|area| point_text(area.to))),
        ("points", area.is_none().then(|| corners_text(contour))),
    ]
}

fn corners_text(contour: &Contour) -> String {
    let corners = contour.corners.iter().map(|corner| match corner.over {
        None => point_text(corner.at),
        Some(over) => format!("{} over {}", point_text(corner.at), point_text(over)),
    });
    corners.collect::<Vec<_>>().join(" ")
}

fn caption_text(caption: Caption) -> String {
    let (at, size) = (point_text(caption.at), format_mm(caption.size));
    format!("{at} {size} {}", format_deg(caption.turn))
}

/// What something is called that may belong to a net.
fn name_of(what: &str, net: &Option<String>) -> String {
    match net {
        Some(net) => format!("{what} of {net}"),
        None => what.to_string(),
    }
}

/// Things one after the other, if there are any.
fn list<T: ToString>(things: impl IntoIterator<Item = T>) -> Option<String> {
    let things: Vec<String> = things.into_iter().map(|thing| thing.to_string()).collect();
    (!things.is_empty()).then(|| things.join(" "))
}

fn barred_text(barred: Barred) -> &'static str {
    match barred {
        Barred::Tracks => "tracks",
        Barred::Vias => "vias",
        Barred::Lands => "lands",
        Barred::Fill => "fill",
        Barred::Parts => "parts",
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
            ("caption", self.caption.map(caption_text)),
            ("nets", nets_text(&self.nets)),
            ("locked", self.locked.then(|| "yes".to_string())),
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
        let caption = merge_property(
            "caption",
            base.map(|base| &base.caption),
            &self.caption,
            &theirs.caption,
            |caption| caption.map_or("none".to_string(), caption_text),
            messages,
        );
        let nets = merge_property(
            "nets",
            base.map(|base| &base.nets),
            &self.nets,
            &theirs.nets,
            |nets| nets_text(nets).unwrap_or("none".to_string()),
            messages,
        );
        // Of two that differ one has changed it.
        let locked = match base {
            Some(base) if base.locked == self.locked => theirs.locked,
            Some(_) => self.locked,
            None => self.locked || theirs.locked,
        };
        Part {
            symbol,
            footprint,
            reference,
            at,
            turn,
            side,
            caption,
            nets,
            locked,
        }
    }
}

impl Compared for Track {
    const NAMED_BY: Option<&'static str> = Some("net");

    fn name(&self) -> String {
        name_of("track", &self.net)
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("from", Some(point_text(self.from))),
            ("to", Some(point_text(self.to))),
            ("width", Some(format_mm(self.width))),
            ("layer", Some(self.layer.to_string())),
            ("net", self.net.clone()),
        ]
    }
}

impl Compared for Via {
    const NAMED_BY: Option<&'static str> = Some("net");

    fn name(&self) -> String {
        name_of("via", &self.net)
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("at", Some(point_text(self.at))),
            ("size", Some(format_mm(self.size))),
            ("drill", Some(format_mm(self.drill))),
            ("from", Some(self.from.to_string())),
            ("to", Some(self.to.to_string())),
            ("net", self.net.clone()),
        ]
    }
}

impl Compared for Zone {
    const NAMED_BY: Option<&'static str> = Some("net");

    fn name(&self) -> String {
        name_of("zone", &self.net)
    }

    fn properties(&self) -> Vec<Property> {
        let joint = match self.joint {
            Joint::Solid => "solid".to_string(),
            Joint::Apart => "apart".to_string(),
            Joint::Thermal { gap, spoke } => {
                format!("thermal {} {}", format_mm(gap), format_mm(spoke))
            }
        };
        let mut properties = vec![("layers", list(&self.layers))];
        properties.extend(contour_properties(&self.contour));
        properties.extend([
            ("clearance", Some(format_mm(self.clearance))),
            ("width", Some(format_mm(self.width))),
            ("joint", Some(joint)),
            ("rank", Some(self.rank.to_string())),
            ("net", self.net.clone()),
        ]);
        properties
    }
}

impl Compared for Keepout {
    fn name(&self) -> String {
        "keepout".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        let barred = self.barred.iter().map(|barred| barred_text(*barred));
        let mut properties = vec![
            ("called", (!self.name.is_empty()).then(|| self.name.clone())),
            ("layers", list(&self.layers)),
            ("no", list(barred)),
        ];
        properties.extend(contour_properties(&self.contour));
        properties
    }
}

impl Compared for Hole {
    fn name(&self) -> String {
        "hole".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        let Size { width, height } = self.drill;
        vec![
            ("at", Some(point_text(self.at))),
            ("drill", list([width, height].map(format_mm))),
            ("turn", Some(format_deg(self.turn))),
        ]
    }
}

impl Compared for Drawing {
    fn name(&self) -> String {
        ink_name(&self.ink)
    }

    fn properties(&self) -> Vec<Property> {
        let mut properties = vec![
            ("on", Some(plane_text(self.plane))),
            ("net", self.net.clone()),
        ];
        properties.extend(ink_properties(&self.ink));
        properties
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

impl Compared for Dimension {
    fn name(&self) -> String {
        "dimension".to_string()
    }

    fn properties(&self) -> Vec<Property> {
        vec![
            ("on", Some(plane_text(self.plane))),
            ("measures", Some(self.measure.as_str().to_string())),
            ("from", Some(point_text(self.from))),
            ("to", Some(point_text(self.to))),
            ("away", Some(format_mm(self.away))),
            ("size", Some(format_mm(self.size))),
            ("width", Some(format_mm(self.width))),
        ]
    }
}

fn plane_text(plane: Plane) -> String {
    match plane {
        Plane::Copper(layer) => layer.to_string(),
        Plane::Ink(side) => format!("ink {}", side_text(side)),
        Plane::Note => "note".to_string(),
    }
}

fn ink_name(ink: &Ink) -> String {
    match &ink.shape {
        InkShape::Text(text) => format!("text {}", text.text),
        _ => "drawing".to_string(),
    }
}

/// As many for each shape, so that two of them can be compared.
fn ink_properties(ink: &Ink) -> Vec<Property> {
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

/// The lands with their nets, such as `1 GND, 2 VCC`.
fn nets_text(nets: &BTreeMap<String, String>) -> Option<String> {
    let nets: Vec<String> = (nets.iter())
        .map(|(land, net)| format!("{land} {net}"))
        .collect();
    (!nets.is_empty()).then(|| nets.join(", "))
}
