//! `nova info`: what a project holds.

use std::path::Path;

use nova_parser::parser::project::open_project;
use serde_json::json;

use crate::Outcome;

/// Shows the size of a project and, if `verbose` is set, its libraries by
/// name.
pub(crate) fn run(path: &Path, verbose: bool) -> Result<Outcome, String> {
    let project = open_project(path)
        .map_err(|error| error.to_string())?
        .project;
    let (schematic, board) = (&project.schematic, &project.board);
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

    let rows = [
        ("name", project.name.clone()),
        ("id", project.id.to_string()),
        ("symbols", schematic.symbols.len().to_string()),
        ("wires", schematic.wires.len().to_string()),
        ("parts", board.parts.len().to_string()),
        ("tracks", board.tracks.len().to_string()),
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
        .map(|(label, value)| format!("{:<11}{value}", format!("{label}:")))
        .collect();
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
            "symbols": schematic.symbols.len(),
            "wires": schematic.wires.len(),
            "parts": board.parts.len(),
            "tracks": board.tracks.len(),
            "outline": outline,
            "libraries": {
                "symbols": symbols,
                "footprints": footprints,
                "modules": modules,
            },
        }),
        found: false,
    })
}
