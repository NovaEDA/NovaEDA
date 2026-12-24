//! `nova export`: files made from a design.

use std::path::Path;

use nova_core::units::{format_deg, format_mm};
use nova_core::{Project, Sheet};
use nova_layout::Level;
use nova_layout::fab::{Content, Fabrication, bom_csv, pack, positions_csv};
use nova_parser::parser::netlist::{listed_nets, serialize_netlist};
use nova_parser::utils::fs::write_replacing;
use nova_schematic::{draw, to_pdf, to_svg};
use serde_json::{Value, json};

use crate::check::finding_json;
use crate::pcb::side_name;
use crate::{Outcome, count, open};

/// Draws a sheet of the schematic as an SVG picture, the first one if there is
/// no name.
pub(crate) fn svg(
    path: &Path,
    name: Option<&str>,
    output: Option<&Path>,
) -> Result<Outcome, String> {
    let project = open(path)?;
    let sheets = &project.schematic.sheets;
    let sheet = find_sheet(sheets, name)?;
    let text = to_svg(&draw(&project, sheet.id));
    let Some(output) = output else {
        return Ok(Outcome {
            lines: text.lines().map(str::to_string).collect(),
            summary: String::new(),
            json: json!({ "file": null, "svg": text }),
            found: false,
        });
    };
    let mut outcome = picture(
        output,
        &text,
        project.schematic.page(sheet.id).symbols.len(),
    )?;
    if sheets.len() > 1 {
        outcome.summary += &format!(", sheet {} of {}", sheet.title(), sheets.len());
    }
    Ok(outcome)
}

/// The sheet of this name, whatever its case, or the first one.
fn find_sheet<'a>(sheets: &'a [Sheet], name: Option<&str>) -> Result<&'a Sheet, String> {
    let wanted = name.map(str::to_lowercase);
    let mut sheets_named = (sheets.iter()).filter(|sheet| {
        wanted
            .as_ref()
            .is_none_or(|it| *it == sheet.title().to_lowercase())
    });
    sheets_named.next().ok_or_else(|| {
        let titles: Vec<&str> = sheets.iter().map(Sheet::title).collect();
        let name = name.unwrap_or_default();
        format!("there is no sheet {name:?}, only {}", titles.join(", "))
    })
}

/// Draws the schematic, each sheet on a page.
pub(crate) fn pdf(path: &Path, output: &Path) -> Result<Outcome, String> {
    let project = open(path)?;
    let sheets = project.schematic.sheets.iter();
    let drawings: Vec<_> = sheets
        .map(|sheet| (sheet.title(), draw(&project, sheet.id)))
        .collect();
    let text = to_pdf(&drawings);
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
    let problems = nova_core::netlist_errors(&project);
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
pub(crate) fn write_new_output(output: &Path, text: impl AsRef<[u8]>) -> Result<(), String> {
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
    let lines = nova_core::bom(&project);
    let wrote = format!(
        "{} in {}",
        count(project.schematic.symbols.len(), "part"),
        count(lines.len(), "line")
    );
    let json = json!({
        "lines": lines.iter().map(|line| json!({
            "references": line.references,
            "quantity": line.references.len(),
            "value": line.value,
            "footprint": optional(&line.footprint),
            "symbol": optional(&line.symbol),
            "manufacturer": optional(&line.maker),
            "part_number": optional(&line.code),
        })).collect::<Vec<_>>(),
    });
    emit(&bom_csv(&project), output, &wrote, json)
}

/// Where each part of the board is, for placing them. The positions fit the
/// Gerber files, where `y` grows upward.
pub(crate) fn pos(path: &Path, output: Option<&Path>) -> Result<Outcome, String> {
    let project = open(path)?;
    let parts = nova_core::positions(&project);
    let number = |text: String, unit: &str| text.trim_end_matches(unit).to_string();
    let json = json!({
        "parts": parts.iter().map(|part| json!({
            "reference": part.reference,
            "value": part.value,
            "footprint": optional(&part.footprint),
            "x_mm": number(format_mm(part.at.x), "mm"),
            "y_mm": number(format_mm(part.at.y), "mm"),
            "rotation_deg": number(format_deg(part.turn), "deg"),
            "side": side_name(part.side),
        })).collect::<Vec<_>>(),
    });
    let wrote = count(parts.len(), "part");
    emit(&positions_csv(&project), output, &wrote, json)
}

fn optional(text: &str) -> Option<&str> {
    Some(text).filter(|text| !text.is_empty())
}

/// Writes a table to `output`, or prints it if no file is named. `wrote` says
/// what was written.
fn emit(
    table: &str,
    output: Option<&Path>,
    wrote: &str,
    mut json: Value,
) -> Result<Outcome, String> {
    let mut outcome = Outcome {
        lines: Vec::new(),
        summary: String::new(),
        json: Value::Null,
        found: false,
    };
    json["file"] = Value::Null;
    match output {
        None => outcome.lines = table.lines().map(str::to_string).collect(),
        Some(output) => {
            let shown = output.display();
            write_new_output(output, table)?;
            json["file"] = shown.to_string().into();
            outcome.summary = format!("wrote {shown}: {wrote}");
        }
    }
    outcome.json = json;
    Ok(outcome)
}

/// Writes the pictures of the board as Gerber files into a folder.
pub(crate) fn gerber(path: &Path, folder: &Path) -> Result<Outcome, String> {
    let is_wanted = |content| matches!(content, Content::Sheet(_));
    into_folder(path, folder, is_wanted)
}

/// Writes the places to drill as Excellon files into a folder.
pub(crate) fn drill(path: &Path, folder: &Path) -> Result<Outcome, String> {
    into_folder(path, folder, |content| content == Content::Holes)
}

fn into_folder(
    path: &Path,
    folder: &Path,
    is_wanted: impl Fn(Content) -> bool,
) -> Result<Outcome, String> {
    let project = open(path)?;
    let fab = Fabrication::new(&project);
    let files = fab.files(&project.name, is_wanted);
    let shown = folder.display();
    std::fs::create_dir_all(folder).map_err(|error| format!("{shown}: {error}"))?;
    for (name, text) in &files {
        write_new_output(&folder.join(name), text)?;
    }
    let mut outcome = made(&project, &fab, &files);
    outcome.json["folder"] = shown.to_string().into();
    outcome.summary = format!("wrote {} to {shown}", count(files.len(), "file"));
    Ok(outcome)
}

/// Writes all that a factory needs into one ZIP file.
pub(crate) fn fab(path: &Path, output: &Path) -> Result<Outcome, String> {
    let project = open(path)?;
    let fab = Fabrication::new(&project);
    let files = fab.files(&project.name, |_| true);
    let shown = output.display();
    write_new_output(output, pack(&files))?;
    let mut outcome = made(&project, &fab, &files);
    outcome.json["file"] = shown.to_string().into();
    outcome.summary = format!("wrote {shown}: {}", count(files.len(), "file"));
    Ok(outcome)
}

/// What was made of a board, with what one should know about it.
fn made(project: &Project, fab: &Fabrication, files: &[(String, String)]) -> Outcome {
    let faults = nova_layout::drc(project);
    let errors = (faults.iter())
        .filter(|fault| fault.level() == Level::Error)
        .count();
    let mut lines = fab.notes.clone();
    if errors > 0 {
        let errors = count(errors, "error");
        lines.push(format!("{errors} against the rules; `nova drc` lists them"));
    }
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    Outcome {
        lines,
        summary: String::new(),
        json: json!({ "files": names, "notes": fab.notes, "errors": errors }),
        found: errors > 0,
    }
}

/// Whether the name is that of a Nova file, in any letter case, as some file
/// systems do not tell the cases apart.
fn is_nova_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        let extension = extension.to_string_lossy().to_ascii_lowercase();
        extension.starts_with("nva_")
    })
}
