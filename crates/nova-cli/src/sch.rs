//! `nova sch`: the schematic of a project.

use std::path::Path;

use nova_core::reference::natural_cmp;
use nova_core::units::format_deg;
use nova_core::{FindingKind, check_design};
use serde_json::json;

use crate::check::finding_json;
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

/// Lists which pins of the schematic are connected, one net to a line.
pub(crate) fn nets(path: &Path) -> Result<Outcome, String> {
    let project = open(path)?;
    let nets = nova_core::nets(&project);
    // These leave pins out or unconnected, so the list is not the whole circuit.
    let findings: Vec<_> = (check_design(&project).into_iter())
        .filter(|finding| {
            matches!(
                finding.kind,
                FindingKind::MissingLibrarySymbol | FindingKind::UnsupportedTurn
            )
        })
        .collect();
    let symbols = &project.schematic.symbols;

    let rows: Vec<_> = (nets.iter())
        .map(|net| {
            let pins: Vec<_> = (net.pins.iter())
                .map(|pin| format!("{}.{}", symbols[&pin.symbol].reference, pin.number))
                .collect();
            let note = match pins.len() {
                0 => format!("{} without pins", count(net.wires.len(), "wire")),
                1 => "not connected".to_string(),
                _ => String::new(),
            };
            vec![cell(Some(&pins.join(" "))), note]
        })
        .collect();
    let with_pins =
        |wanted: fn(usize) -> bool| nets.iter().filter(move |net| wanted(net.pins.len()));
    let connected = with_pins(|pins| pins > 1).count();
    let alone = with_pins(|pins| pins == 1).count();

    let mut lines = table(&rows);
    lines.extend(findings.iter().map(|finding| finding.message.clone()));
    Ok(Outcome {
        lines,
        summary: format!(
            "{}, {}",
            count(connected, "net"),
            count(alone, "unconnected pin")
        ),
        json: json!({
            "nets": nets.iter().map(|net| json!({
                "pins": net.pins.iter().map(|pin| json!({
                    "reference": symbols[&pin.symbol].reference,
                    "number": pin.number,
                    "symbol": pin.symbol.to_string(),
                })).collect::<Vec<_>>(),
                "wires": net.wires.iter().map(ToString::to_string).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "findings": findings.iter().map(finding_json).collect::<Vec<_>>(),
        }),
        found: !findings.is_empty(),
    })
}
