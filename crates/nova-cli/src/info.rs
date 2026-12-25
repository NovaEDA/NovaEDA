//! `nova info`: what a project holds.

use std::path::Path;

use nova_core::whole;
use serde_json::json;

use crate::{Outcome, labeled, open};

/// Shows the size of a project and, if `verbose` is set, its libraries by
/// name.
pub(crate) fn run(path: &Path, verbose: bool) -> Result<Outcome, String> {
    let project = open(path)?;
    let schematic = whole(&project.schematic).schematic;
    let board = &project.board;
    let libraries = &project.libraries;
    let symbols: Vec<_> = libraries.symbols.iter().map(|found| &found.name).collect();
    let footprints: Vec<_> = libraries
        .footprints
        .iter()
        .map(|found| &found.name)
        .collect();
    let modules: Vec<_> = (libraries.modules.modules.iter())
        .map(|found| &found.name)
        .collect();
    let outline = board.outline.is_some();

    let variants = project.schematic.variants.iter();
    let variants: Vec<_> = variants.map(|variant| variant.name.as_str()).collect();

    let simulations = project.schematic.simulations.iter();
    let simulations: Vec<_> = simulations.map(|one| one.name.as_str()).collect();

    let rows = [
        ("name", project.name.clone()),
        ("id", project.id.to_string()),
        ("sheets", schematic.sheets.len().to_string()),
        ("symbols", schematic.symbols.len().to_string()),
        ("wires", schematic.wires.len().to_string()),
        ("parts", board.parts.len().to_string()),
        ("tracks", board.tracks.len().to_string()),
        ("vias", board.vias.len().to_string()),
        ("zones", board.zones.len().to_string()),
        ("layers", board.layers.to_string()),
        ("outline", if outline { "yes" } else { "no" }.to_string()),
        (
            "libraries",
            format!(
                "{} symbol, {} footprint, {} module",
                symbols.len(),
                footprints.len(),
                modules.len()
            ),
        ),
    ];
    let mut lines: Vec<String> = rows
        .iter()
        .map(|(label, value)| labeled(label, value))
        .collect();
    if !variants.is_empty() {
        lines.push(labeled("variants", &variants.join(", ")));
    }
    if !simulations.is_empty() {
        lines.push(labeled("simulated", &simulations.join(", ")));
    }
    if verbose {
        for (what, names) in [
            ("symbol library", &symbols),
            ("footprint", &footprints),
            ("module", &modules),
        ] {
            lines.extend(names.iter().map(|name| format!("{what}: {name}")));
        }
    }

    Ok(Outcome {
        lines,
        summary: String::new(),
        json: json!({
            "name": project.name,
            "id": project.id.to_string(),
            "sheets": schematic.sheets.len(),
            "symbols": schematic.symbols.len(),
            "wires": schematic.wires.len(),
            "parts": board.parts.len(),
            "tracks": board.tracks.len(),
            "vias": board.vias.len(),
            "zones": board.zones.len(),
            "layers": board.layers,
            "outline": outline,
            "variants": variants,
            "simulations": simulations,
            "libraries": {
                "symbols": symbols,
                "footprints": footprints,
                "modules": modules,
            },
        }),
        found: false,
    })
}
