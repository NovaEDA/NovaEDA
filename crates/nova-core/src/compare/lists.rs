//! How variants and simulations are compared. They are known by their names.

use super::objects::{Compared, Property};
use crate::{Analysis, Simulation, Source, Variant};

/// A text, unless it says nothing.
fn given(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_string())
}

impl Compared for Variant {
    fn name(&self) -> String {
        format!("variant {}", self.name)
    }

    fn properties(&self) -> Vec<Property> {
        vec![("description", given(&self.about))]
    }
}

impl Compared for Simulation {
    fn name(&self) -> String {
        format!("simulation {}", self.name)
    }

    fn properties(&self) -> Vec<Property> {
        let sources: Vec<String> = self.sources.iter().map(source_text).collect();
        vec![
            ("analysis", Some(analysis_text(&self.analysis))),
            ("ground", given(&self.ground)),
            ("sources", given(&sources.join(", "))),
            ("probes", given(&self.probes.join(" "))),
        ]
    }
}

/// Such as `time stop 5ms step 1us`.
fn analysis_text(analysis: &Analysis) -> String {
    let values: Vec<(&str, &String)> = match analysis {
        Analysis::Point => Vec::new(),
        Analysis::Sweep {
            source,
            from,
            to,
            step,
        } => vec![
            ("source", source),
            ("from", from),
            ("to", to),
            ("step", step),
        ],
        Analysis::Frequency { from, to, points } => {
            vec![("from", from), ("to", to), ("points", points)]
        }
        Analysis::Time { stop, step } => vec![("stop", stop), ("step", step)],
    };
    let mut text = analysis.name().to_string();
    for (name, value) in values.iter().filter(|(_, value)| !value.is_empty()) {
        text += &format!(" {name} {value}");
    }
    text
}

/// Such as `VIN voltage SIN(0 1 1k) from GND to IN`.
fn source_text(source: &Source) -> String {
    let kind = match source.is_current {
        true => "current",
        false => "voltage",
    };
    let minus = match source.minus.as_str() {
        "" => "ground",
        net => net,
    };
    let Source {
        name, plus, drive, ..
    } = source;
    format!("{name} {kind} {drive} from {minus} to {plus}")
}
