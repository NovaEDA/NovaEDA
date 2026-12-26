//! `nova sch`: the schematic of a project.

use std::collections::HashMap;
use std::path::Path;

use nova_core::reference::{natural_cmp, unit_reference};
use nova_core::units::format_deg;
use nova_core::{FindingKind, History, Id, PlacedUnit, nets_of, whole};
use nova_parser::parser::pcb_parser::save_pcb;
use nova_parser::parser::project::{lock_path, open_project, save_schematic};
use nova_parser::utils::fs::try_lock;
use serde_json::json;

use crate::check::finding_json;
use crate::review::{self, Told};
use crate::{Outcome, cell, count, open, point_json, point_text, table};

/// Lists the symbols of the schematic and their further units, those of a sheet
/// that is used several times once for each.
pub(crate) fn list(path: &Path) -> Result<Outcome, String> {
    let schematic = open(path)?.schematic;
    let schematic = whole(&schematic).schematic;
    let mut symbols: Vec<_> = schematic.symbols.iter().collect();
    symbols.sort_by(|(_, a), (_, b)| natural_cmp(&a.reference, &b.reference));

    let title = |id| schematic.sheet(id).map(|sheet| sheet.title());
    // One sheet needs no name.
    let has_sheets = schematic.sheets.len() > 1;
    let row = |name: &str, value, lib, at, turn, sheet| -> Vec<String> {
        let sheet = has_sheets.then(|| cell(title(sheet)));
        let cells = [
            cell(Some(name)),
            cell(Some(value)),
            cell(lib),
            point_text(at),
            format_deg(turn),
        ];
        cells.into_iter().chain(sheet).collect()
    };
    let mut further: HashMap<Id, Vec<&PlacedUnit>> = HashMap::new();
    for unit in schematic.units.values() {
        further.entry(unit.symbol).or_default().push(unit);
    }
    for units in further.values_mut() {
        units.sort_by(|a, b| natural_cmp(&a.unit, &b.unit));
    }
    let rows: Vec<_> = (symbols.iter())
        .flat_map(|(id, symbol)| {
            let name = unit_reference(&symbol.reference, symbol.unit.as_deref());
            let (value, lib) = (symbol.value.as_str(), symbol.lib.as_deref());
            let own = row(&name, value, lib, symbol.at, symbol.turn, symbol.sheet);
            let units = further.get(id).into_iter().flatten().map(|unit| {
                let name = unit_reference(&symbol.reference, Some(&unit.unit));
                row(&name, value, lib, unit.at, unit.turn, unit.sheet)
            });
            [own].into_iter().chain(units.collect::<Vec<_>>())
        })
        .collect();
    let wires = schematic.wires.len();

    Ok(Outcome {
        lines: table(&rows),
        summary: format!(
            "{}, {}",
            count(symbols.len(), "symbol"),
            count(wires, "wire")
        ),
        json: json!({
            "symbols": symbols.iter().map(|(id, symbol)| json!({
                "id": id.to_string(),
                "reference": symbol.reference,
                "value": symbol.value,
                "lib": symbol.lib,
                "unit": symbol.unit,
                "footprint": symbol.footprint,
                "sheet": title(symbol.sheet),
                "at": point_json(symbol.at),
                "turn": format_deg(symbol.turn),
                "flip": symbol.flip,
            })).collect::<Vec<_>>(),
            "units": schematic.units.iter().map(|(id, unit)| json!({
                "id": id.to_string(),
                "symbol": unit.symbol.to_string(),
                "unit": unit.unit,
                "sheet": title(unit.sheet),
                "at": point_json(unit.at),
                "turn": format_deg(unit.turn),
                "flip": unit.flip,
            })).collect::<Vec<_>>(),
            "wires": wires,
        }),
        found: false,
    })
}

/// Lists which pins of the schematic are connected, one net to a line.
pub(crate) fn nets(path: &Path) -> Result<Outcome, String> {
    let project = open(path)?;
    let whole = whole(&project.schematic);
    let nets = nets_of(&whole, &project.libraries);
    // These leave pins out or unconnected, so the list is not the whole circuit.
    let findings: Vec<_> = (nova_core::erc(&project).into_iter())
        .filter(|finding| {
            matches!(
                finding.kind,
                FindingKind::MissingLibrarySymbol
                    | FindingKind::MissingSymbol
                    | FindingKind::UnknownUnit
                    | FindingKind::UnitPlacedTwice
                    | FindingKind::UnsupportedTurn
            )
        })
        .collect();
    let symbols = &whole.schematic.symbols;

    let rows: Vec<_> = (nets.iter())
        .map(|net| {
            let pins: Vec<_> = (net.pins.iter())
                .map(|pin| format!("{}.{}", symbols[&pin.symbol].reference, pin.number))
                .collect();
            let note = match pins.len() {
                0 if net.wires.is_empty() => "label without pins".to_string(),
                0 => format!("{} without pins", count(net.wires.len(), "wire")),
                1 if net.labels.is_empty() => "not connected".to_string(),
                1 => "only one pin".to_string(),
                _ => String::new(),
            };
            // A name made for a lone pin would say nothing.
            let named = pins.len() > 1 || !net.labels.is_empty();
            let name = named.then_some(net.name.as_str());
            vec![cell(name), cell(Some(&pins.join(" "))), note]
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
                "name": net.name,
                "labels": net.labels.iter().map(ToString::to_string).collect::<Vec<_>>(),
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

/// Checks the electrical rules.
pub(crate) fn erc(path: &Path, told: Told) -> Result<Outcome, String> {
    let project = open(path)?;
    Ok(review::outcome(
        nova_core::review_erc(&project),
        &project.schematic.exceptions,
        told,
        "findings",
        |finding| vec![finding.message.clone()],
        finding_json,
    ))
}

/// Numbers the symbols, and the parts on the board that stand for them.
pub(crate) fn annotate(path: &Path, all: bool) -> Result<Outcome, String> {
    // Locked before reading, so that nothing changes what was read.
    let lock = lock_path(path).map_err(|error| error.to_string())?;
    let _lock = try_lock(&lock)
        .map_err(|error| format!("{}: {error}", lock.display()))?
        .ok_or_else(|| format!("{}: the project is open in another program", path.display()))?;
    let mut opened = open_project(path).map_err(|error| error.to_string())?;
    let changes = nova_core::annotate(&opened.project, all);
    let commands = nova_core::annotation_commands(&opened.project, all);
    let whole = whole(&opened.project.schematic);
    let symbols = &whole.schematic.symbols;
    let renamed: Vec<(String, String)> = (changes.iter())
        .map(|(id, new)| (symbols[id].reference.clone(), new.clone()))
        .collect();
    drop(whole);

    let board = opened.project.board.clone();
    History::default()
        .execute_group(&mut opened.project, "Number the symbols", commands)
        .map_err(|error| error.to_string())?;
    let shown = |path: &Path, error| format!("{}: {error}", path.display());
    if !renamed.is_empty() {
        save_schematic(&mut opened.file, &opened.project.schematic)
            .map_err(|problem| problem.to_string())?;
    }
    if opened.project.board != board {
        let file = opened.board_path();
        save_pcb(&file, &opened.project.board).map_err(|error| shown(&file, error))?;
    }

    let summary = match renamed.len() {
        0 => "every symbol has a number".to_string(),
        changed => format!("numbered {}", count(changed, "symbol")),
    };
    Ok(Outcome {
        lines: (renamed.iter())
            .map(|(old, new)| format!("{} -> {new}", cell(Some(old))))
            .collect(),
        summary,
        json: json!({
            "renamed": (renamed.iter())
                .map(|(old, new)| json!({ "from": old, "to": new }))
                .collect::<Vec<_>>(),
        }),
        found: false,
    })
}
