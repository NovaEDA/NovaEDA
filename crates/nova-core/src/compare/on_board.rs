//! How what is on a board is compared and merged.

use std::collections::BTreeMap;

use super::objects::{
    Compared, Property, corners_text, ink_name, ink_properties, levels_text, merge_placement,
    merge_property, optional_text, point_text, side_text,
};
use crate::units::{format_deg, format_mm};
use crate::{
    Barred, Board, Caption, Contour, CustomRule, Dimension, Drawing, Hatch, Hole, Joint, Keepout,
    Part, Plane, Rules, Size, Teardrops, Track, Via, Zone,
};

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
            ("severities", levels_text(&self.rules.levels)),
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
        let hatch = self.hatch.map(|Hatch { width, gap, turn }| {
            format!(
                "{} {} {}",
                format_mm(width),
                format_mm(gap),
                format_deg(turn)
            )
        });
        let mut properties = vec![("layers", list(&self.layers))];
        properties.extend(contour_properties(&self.contour));
        properties.extend([
            ("clearance", Some(format_mm(self.clearance))),
            ("width", Some(format_mm(self.width))),
            ("joint", Some(joint)),
            ("hatch", hatch),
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

/// The lands with their nets, such as `1 GND, 2 VCC`.
fn nets_text(nets: &BTreeMap<String, String>) -> Option<String> {
    let nets: Vec<String> = (nets.iter())
        .map(|(land, net)| format!("{land} {net}"))
        .collect();
    (!nets.is_empty()).then(|| nets.join(", "))
}
