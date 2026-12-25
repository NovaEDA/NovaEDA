//! Reading what the copper of a board has to keep to.

use std::collections::HashMap;

use nova_core::{NetClass, Rules, Sizes};

use super::{Wrong, Xml, children, members, optional, text, without_bars};
use crate::import::build::{clean, length};

/// What `<designrules>` says, by name.
pub(super) struct DesignRules<'a>(HashMap<&'a str, &'a str>);

impl<'a> DesignRules<'a> {
    pub(super) fn new(board: Xml<'a>) -> Self {
        let named = |node: Xml<'a>| Some((node.attribute("name")?, node.attribute("value")?));
        DesignRules(
            members(board, "designrules", "param")
                .filter_map(named)
                .collect(),
        )
    }

    /// A length such as `8mil`, in millimeters.
    fn length(&self, name: &str) -> Option<f64> {
        let text = self.0.get(name)?.trim();
        let digits = text.trim_end_matches(|letter: char| letter.is_alphabetic());
        let unit = match &text[digits.len()..] {
            "" | "mm" => 1.0,
            "mic" => 0.001,
            "mil" => 0.0254,
            "inch" | "in" => 25.4,
            _ => return None,
        };
        let size = digits.trim().parse::<f64>().ok()? * unit;
        (0.0..1e6).contains(&size).then_some(size)
    }

    /// The numbers of the layers of copper, such as those in `(1+2*15+16)`.
    pub(super) fn layers(&self) -> Vec<u8> {
        let setup = self.0.get("layerSetup").copied().unwrap_or_default();
        let numbers = setup.split(|letter: char| !letter.is_ascii_digit());
        let numbers = numbers.filter_map(|number| number.parse().ok());
        numbers.filter(|number| (1..=16).contains(number)).collect()
    }

    /// The copper around the hole of a via that has no size of its own.
    pub(super) fn ring(&self, drill: f64) -> f64 {
        let ratio = self.0.get("rvViaOuter").and_then(|text| text.parse().ok());
        let ratio = ratio
            .filter(|ratio| (0.0..10.0).contains(ratio))
            .unwrap_or(0.25);
        let least = self.length("rlMinViaOuter").unwrap_or(0.2032);
        let most = self.length("rlMaxViaOuter").unwrap_or(0.508);
        (drill * ratio).min(most).max(least)
    }

    /// How far a zone stays from its lands, where bridges lead to them.
    pub(super) fn thermal_gap(&self) -> i64 {
        length(self.length("slThermalIsolate").unwrap_or(0.254))
    }

    /// Writes the rules of the board, without the classes.
    fn apply(&self, rules: &mut Rules) {
        if self.0.is_empty() {
            return;
        }
        let limits = &mut rules.limits;
        for (name, limit) in [
            ("mdWireWire", &mut limits.clearance),
            ("msWidth", &mut limits.width),
            ("msDrill", &mut limits.drill),
            ("rlMinViaOuter", &mut limits.ring),
            ("mdDrill", &mut limits.hole_gap),
            ("mdCopperDimension", &mut limits.edge_clearance),
            ("mlMinStopFrame", &mut limits.mask),
            ("mlMinCreamFrame", &mut rules.making.paste),
        ] {
            *limit = self.length(name).map_or(*limit, length);
        }
        limits.via = limits.drill + 2 * limits.ring;
        let usual = Sizes::default();
        let drill = usual.drill.max(limits.drill);
        rules.defaults = Sizes {
            clearance: limits.clearance,
            width: usual.width.max(limits.width),
            via: drill + 2 * length(self.ring(drill as f64 / 1e6)),
            drill,
            ..usual
        };
    }
}

/// Reads the rules of a board and the classes that its signals are in.
pub(super) fn read(board: Xml, design: &DesignRules, rules: &mut Rules) -> Result<(), Wrong> {
    design.apply(rules);
    let mut nets: HashMap<&str, Vec<String>> = HashMap::new();
    for signal in members(board, "signals", "signal") {
        let class = signal.attribute("class").unwrap_or(DEFAULT);
        if class != DEFAULT {
            nets.entry(class)
                .or_default()
                .push(without_bars(text(signal, "name")?));
        }
    }
    for class in members(board, "classes", "class") {
        let number = text(class, "number")?;
        let own = children(class, "clearance").find(|node| node.attribute("class") == Some(number));
        let clearance = own
            .map(|node| optional(node, "value"))
            .transpose()?
            .flatten();
        let mut sizes = rules.defaults;
        for (found, slot) in [
            (clearance, &mut sizes.clearance),
            (optional(class, "width")?, &mut sizes.width),
            (optional(class, "drill")?, &mut sizes.drill),
        ] {
            // Zero says that the usual ones are taken.
            *slot = found.map(length).filter(|size| *size > 0).unwrap_or(*slot);
        }
        sizes.via = sizes.drill + 2 * length(design.ring(sizes.drill as f64 / 1e6));
        if number == DEFAULT {
            rules.defaults = sizes;
        } else if let Some(nets) = nets.remove(number) {
            let name = clean(class.attribute("name").unwrap_or(number));
            rules.classes.push(NetClass { name, nets, sizes });
        }
    }
    Ok(())
}

/// The number of the class that a signal is in unless it says otherwise.
const DEFAULT: &str = "0";
