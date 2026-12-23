//! `nova export`: files made from a design.

use std::collections::HashMap;
use std::path::Path;

use nova_core::FindingKind;
use nova_core::reference::natural_cmp;
use nova_core::units::{format_deg, format_mm};
use nova_parser::parser::netlist::{listed_nets, serialize_netlist};
use nova_parser::utils::fs::write_replacing;
use nova_schematic::{draw, to_pdf, to_svg};
use serde_json::{Value, json};

use crate::check::finding_json;
use crate::pcb::side_name;
use crate::{Outcome, count, open};

/// Draws the schematic as an SVG picture.
pub(crate) fn svg(path: &Path, output: Option<&Path>) -> Result<Outcome, String> {
    let project = open(path)?;
    let text = to_svg(&draw(&project));
    let Some(output) = output else {
        return Ok(Outcome {
            lines: text.lines().map(str::to_string).collect(),
            summary: String::new(),
            json: json!({ "file": null, "svg": text }),
            found: false,
        });
    };
    picture(output, &text, project.schematic.symbols.len())
}

/// Draws the schematic on a page.
pub(crate) fn pdf(path: &Path, output: &Path) -> Result<Outcome, String> {
    let project = open(path)?;
    let text = to_pdf(&draw(&project));
    picture(output, &text, project.schematic.symbols.len())
}

fn picture(output: &Path, text: &str, symbols: usize) -> Result<Outcome, String> {
    write_new_output(output, text)?;
    let shown = output.display();
    Ok(Outcome {
        lines: Vec::new(),
        summary: format!("wrote {shown}: {}", count(symbols, "symbol")),
        json: json!({ "file": shown.to_string() }),
        found: false,
    })
}

/// Writes what the schematic connects.
pub(crate) fn netlist(path: &Path, output: Option<&Path>) -> Result<Outcome, String> {
    let project = open(path)?;
    // With these, the netlist would not say what the circuit is.
    let problems: Vec<_> = (nova_core::erc(&project).into_iter())
        .filter(|finding| {
            matches!(
                finding.kind,
                FindingKind::MissingLibrarySymbol
                    | FindingKind::UnsupportedTurn
                    | FindingKind::DuplicateReference
                    | FindingKind::UnnumberedReference
            )
        })
        .collect();
    let mut outcome = Outcome {
        lines: Vec::new(),
        summary: String::new(),
        json: json!({
            "file": null,
            "findings": problems.iter().map(finding_json).collect::<Vec<_>>(),
        }),
        found: !problems.is_empty(),
    };
    if !problems.is_empty() {
        outcome.lines = problems
            .into_iter()
            .map(|finding| finding.message)
            .collect();
        let found = count(outcome.lines.len(), "problem");
        outcome.summary = format!("not written: {found}");
        return Ok(outcome);
    }

    let text = serialize_netlist(&project);
    let Some(output) = output else {
        outcome.json["netlist"] = text.clone().into();
        outcome.lines = text.lines().map(str::to_string).collect();
        return Ok(outcome);
    };
    write_new_output(output, &text)?;
    let shown = output.display();
    outcome.json["file"] = shown.to_string().into();
    outcome.summary = format!(
        "wrote {shown}: {}, {}",
        count(project.schematic.symbols.len(), "part"),
        count(listed_nets(&project).len(), "net")
    );
    Ok(outcome)
}

/// Writes an exported file, which must never take the place of a part of a
/// design.
pub(crate) fn write_new_output(output: &Path, text: &str) -> Result<(), String> {
    let shown = output.display();
    if is_nova_file(output) {
        return Err(format!("{shown}: not writing over a Nova file"));
    }
    write_replacing(output, text).map_err(|error| format!("{shown}: {error}"))
}

/// The bill of materials: one line for each part to buy, with the references of
/// the symbols that need it.
pub(crate) fn bom(path: &Path, output: Option<&Path>) -> Result<Outcome, String> {
    let project = open(path)?;
    let mut symbols: Vec<_> = project.schematic.symbols.iter().collect();
    symbols.sort_by(|(_, a), (_, b)| natural_cmp(&a.reference, &b.reference));

    // Each line is a part and the references that use it.
    let mut lines: Vec<([String; 5], Vec<&str>)> = Vec::new();
    let mut line_of = HashMap::new();
    for &(id, symbol) in &symbols {
        let lib = symbol.lib.as_deref();
        let found = lib.and_then(|lib| project.libraries.symbol(lib));
        // What is on the board is what gets assembled.
        let on_board = (project.board.parts.values())
            .find(|part| part.symbol == Some(*id))
            .and_then(|part| part.footprint.clone());
        let footprint = (on_board.or_else(|| symbol.footprint.clone()))
            .or_else(|| found.as_ref()?.footprint.clone());
        let (maker, code) = (found.and_then(|found| found.order))
            .map_or_else(Default::default, |order| (order.maker, order.code));
        let part = [
            symbol.value.clone(),
            footprint.unwrap_or_default(),
            symbol.lib.clone().unwrap_or_default(),
            maker,
            code,
        ];
        let index = *line_of.entry(part.clone()).or_insert_with(|| {
            lines.push((part, Vec::new()));
            lines.len() - 1
        });
        lines[index].1.push(&symbol.reference);
    }

    let header = "References,Quantity,Value,Footprint,Symbol,Manufacturer,Part number";
    let mut rows = vec![header.split(',').map(str::to_string).collect()];
    rows.extend(lines.iter().map(|(part, references)| {
        let mut row = vec![references.join(" "), references.len().to_string()];
        row.extend(part.iter().cloned());
        row
    }));
    let wrote = format!(
        "{} in {}",
        count(symbols.len(), "part"),
        count(lines.len(), "line")
    );
    let optional = |text: &String| Some(text.clone()).filter(|text| !text.is_empty());
    let json = json!({
        "lines": lines.iter().map(|([value, footprint, lib, maker, code], references)| json!({
            "references": references,
            "quantity": references.len(),
            "value": value,
            "footprint": optional(footprint),
            "symbol": optional(lib),
            "manufacturer": optional(maker),
            "part_number": optional(code),
        })).collect::<Vec<_>>(),
    });
    emit(&rows, output, &wrote, json)
}

/// Where each part of the board is, for placing them. The positions are those
/// of the board file, where `y` grows downward.
pub(crate) fn pos(path: &Path, output: Option<&Path>) -> Result<Outcome, String> {
    let project = open(path)?;
    let mut parts: Vec<_> = project.board.parts.values().collect();
    parts.sort_by(|a, b| natural_cmp(&a.reference, &b.reference));

    let header = "Reference,Value,Footprint,X (mm),Y (mm),Rotation (deg),Side";
    let mut rows = vec![header.split(',').map(str::to_string).collect()];
    let number = |text: String, unit: &str| text.trim_end_matches(unit).to_string();
    let mut listed = Vec::new();
    for part in &parts {
        let value = (part.symbol)
            .and_then(|id| project.schematic.symbols.get(&id))
            .map_or("", |symbol| symbol.value.as_str());
        let footprint = part.footprint.as_deref().unwrap_or_default();
        let x = number(format_mm(part.at.x), "mm");
        let y = number(format_mm(part.at.y), "mm");
        let turn = number(format_deg(part.turn), "deg");
        let side = side_name(part.side);
        listed.push(json!({
            "reference": part.reference,
            "value": value,
            "footprint": part.footprint,
            "x_mm": x,
            "y_mm": y,
            "rotation_deg": turn,
            "side": side,
        }));
        rows.push(vec![
            part.reference.clone(),
            value.to_string(),
            footprint.to_string(),
            x,
            y,
            turn,
            side.to_string(),
        ]);
    }
    let wrote = count(parts.len(), "part");
    emit(&rows, output, &wrote, json!({ "parts": listed }))
}

/// Writes a table as CSV to `output`, or prints it if no file is named.
/// `wrote` says what was written.
fn emit(
    rows: &[Vec<String>],
    output: Option<&Path>,
    wrote: &str,
    mut json: Value,
) -> Result<Outcome, String> {
    let lines: Vec<String> = (rows.iter())
        .map(|row| {
            let fields: Vec<_> = row.iter().map(|text| csv_field(text)).collect();
            fields.join(",")
        })
        .collect();
    let mut outcome = Outcome {
        lines,
        summary: String::new(),
        json: Value::Null,
        found: false,
    };
    json["file"] = Value::Null;
    if let Some(output) = output {
        let shown = output.display();
        write_new_output(output, &(outcome.lines.join("\n") + "\n"))?;
        json["file"] = shown.to_string().into();
        outcome.lines.clear();
        outcome.summary = format!("wrote {shown}: {wrote}");
    }
    outcome.json = json;
    Ok(outcome)
}

/// Whether the name is that of a Nova file, in any letter case, as some file
/// systems do not tell the cases apart.
fn is_nova_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        let extension = extension.to_string_lossy().to_ascii_lowercase();
        extension.starts_with("nva_")
    })
}

fn csv_field(text: &str) -> String {
    // Some spreadsheets split cells at `;` or a tab rather than at commas, and
    // quotes in the middle of a cell do not protect it. So every piece that
    // could become a cell of its own is looked at.
    let mut safe = String::with_capacity(text.len());
    let mut start = 0;
    for piece in text.split_inclusive(['\t', '\r', '\n', ';', ',']) {
        if is_formula(&text[start..]) {
            safe.push('\'');
        }
        safe.push_str(piece);
        start += piece.len();
    }
    match safe.contains([',', ';', '\t', '"', '\n', '\r']) {
        true => format!("\"{}\"", safe.replace('"', "\"\"")),
        false => safe,
    }
}

/// Whether a spreadsheet would run a cell starting with this. Signed values
/// such as `+5V` are not formulas.
fn is_formula(cell: &str) -> bool {
    let cell = cell.trim_start_matches(|first: char| first.is_whitespace() || first == '"');
    cell.starts_with(['=', '@'])
        || (cell.starts_with(['+', '-']) && cell.contains(['(', '|', '!', '=']))
}
