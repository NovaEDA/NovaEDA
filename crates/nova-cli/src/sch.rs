//! `nova sch`: the schematic of a project.

use std::path::Path;

use nova_core::reference::natural_cmp;
use nova_core::units::format_deg;
use serde_json::json;

use crate::{Outcome, cell, count, open, point_json, point_text, table};

/// Lists the symbols of the schematic.
pub(crate) fn list(path: &Path) -> Result<Outcome, String> {
    let schematic = open(path)?.schematic;
    let mut symbols: Vec<_> = schematic.symbols.iter().collect();
    symbols.sort_by(|(_, a), (_, b)| natural_cmp(&a.reference, &b.reference));

    let rows: Vec<_> = (symbols.iter())
        .map(|(_, symbol)| {
            vec![
                cell(Some(&symbol.reference)),
                cell(Some(&symbol.value)),
                cell(symbol.lib.as_deref()),
                point_text(symbol.at),
                format_deg(symbol.turn),
            ]
        })
        .collect();
    let wires = schematic.wires.len();

    Ok(Outcome {
        lines: table(&rows),
        summary: format!("{}, {}", count(rows.len(), "symbol"), count(wires, "wire")),
        json: json!({
            "symbols": symbols.iter().map(|(id, symbol)| json!({
                "id": id.to_string(),
                "reference": symbol.reference,
                "value": symbol.value,
                "lib": symbol.lib,
                "at": point_json(symbol.at),
                "turn": format_deg(symbol.turn),
            })).collect::<Vec<_>>(),
            "wires": wires,
        }),
        found: false,
    })
}
