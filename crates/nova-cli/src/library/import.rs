//! `nova lib import`: taking over libraries of other programs.

use std::path::Path;

use nova_parser::import::kicad::import_kicad_sym;
use nova_parser::parser::sym_parser::serialize_sym;
use nova_parser::utils::fs::write_new;
use serde_json::json;

use crate::{Outcome, count};

/// Writes the symbols of a KiCad library as a Nova library, named after the
/// new file. A file that is there already is left alone.
pub(crate) fn run(file: &Path, output: &Path) -> Result<Outcome, String> {
    let shown = output.display();
    let name = (output.file_stem())
        .filter(|_| output.extension().is_some_and(|found| found == "nva_sym"))
        .ok_or_else(|| format!("{shown}: the output must be a .nva_sym file"))?;

    let imported = import_kicad_sym(file, &name.to_string_lossy())
        .map_err(|error| format!("{}: {error}", file.display()))?;
    let text = serialize_sym(&imported.library).map_err(|error| error.to_string())?;
    write_new(output, &text).map_err(|error| format!("{shown}: {error}"))?;

    let symbols = imported.library.entries.len();
    Ok(Outcome {
        lines: (imported.skipped.iter())
            .map(|name| format!("left out the power symbol {name}; use a power label"))
            .collect(),
        summary: format!("wrote {shown}: {}", count(symbols, "symbol")),
        json: json!({
            "file": shown.to_string(),
            "symbols": symbols,
            "skipped": imported.skipped,
        }),
        found: false,
    })
}
