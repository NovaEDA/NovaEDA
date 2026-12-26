//! `nova export`: files made from a design.

mod board;
mod step;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::SystemTime;

use nova_core::units::{format_deg, format_mm};
use nova_core::{
    BUILT_IN_COLUMNS, BomColumn, FOOTPRINT, MAKER, PART_NUMBER, PartBook, Place, Project, SYMBOL,
    Schematic, VALUE, places, whole,
};
use nova_layout::fab::{Content, Fabrication, bom_csv, pack, pack_tar, positions_csv};
use nova_parser::parser::netlist::{listed_nets, serialize_netlist};
use nova_parser::utils::fs::write_replacing;
use nova_schematic::{draw, to_pdf, to_svg};
use serde_json::{Value, json};

use crate::check::finding_json;
use crate::output::warn;
use crate::pcb::side_name;
use crate::{Outcome, count, open};

pub(crate) use board::board;
pub(crate) use step::step;

/// Opens a design as it is built in a variant, whatever the case of its name,
/// or without one as it is.
pub(crate) fn open_in(path: &Path, variant: Option<&str>) -> Result<Project, String> {
    let project = open(path)?;
    let Some(wanted) = variant else {
        return Ok(project);
    };
    let variants = &project.schematic.variants;
    if variants.is_empty() {
        return Err("the design has no variants".to_string());
    }
    let mut names = variants.iter().map(|variant| variant.name.as_str());
    let same = names.clone().find(|name| *name == wanted);
    let found = same.or_else(|| names.find(|name| name.to_lowercase() == wanted.to_lowercase()));
    let Some(name) = found else {
        let names: Vec<&str> = (variants.iter())
            .map(|variant| variant.name.as_str())
            .collect();
        let names = names.join(", ");
        return Err(format!("there is no variant {wanted:?}, only {names}"));
    };
    Ok(project.in_variant(Some(name)).into_owned())
}

/// Draws a sheet of the schematic as an SVG picture, the first one if there is
/// no name. One that a block shows is called as the block.
pub(crate) fn svg(
    path: &Path,
    name: Option<&str>,
    variant: Option<&str>,
    output: Option<&Path>,
) -> Result<Outcome, String> {
    let project = open_in(path, variant)?;
    let places = places(&project.schematic);
    let (place, title) = find_place(&project.schematic, &places, name)?;
    let text = to_svg(&draw(&project, place));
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
        project.schematic.page(place.sheet).symbols.len(),
    )?;
    if places.len() > 1 {
        outcome.summary += &format!(", sheet {title} of {}", places.len());
    }
    Ok(outcome)
}

/// The place with this title, whatever its case, or if there is none the first
/// one of the sheet with it. Without a name it is the first of all.
fn find_place<'a>(
    schematic: &Schematic,
    places: &'a [(Place, String)],
    name: Option<&str>,
) -> Result<&'a (Place, String), String> {
    let Some(name) = name else {
        return Ok(&places[0]);
    };
    let is_it = |title: &str| title.to_lowercase() == name.to_lowercase();
    let of_sheet = |place: &Place| {
        let sheet = schematic.sheet(place.sheet);
        sheet.is_some_and(|sheet| is_it(sheet.title()))
    };
    let found = places.iter().find(|(_, title)| is_it(title));
    let found = found.or_else(|| places.iter().find(|(place, _)| of_sheet(place)));
    found.ok_or_else(|| {
        let titles: Vec<&str> = places.iter().map(|(_, title)| title.as_str()).collect();
        format!("there is no sheet {name:?}, only {}", titles.join(", "))
    })
}

/// How many symbols the design has, those of a sheet for each time it is used.
fn count_symbols(project: &Project) -> usize {
    whole(&project.schematic).schematic.symbols.len()
}

/// Draws the schematic, each sheet on a page for every time it is used.
pub(crate) fn pdf(path: &Path, variant: Option<&str>, output: &Path) -> Result<Outcome, String> {
    let project = open_in(path, variant)?;
    let places = places(&project.schematic);
    let drawings = places.iter();
    let drawings = drawings.map(|(place, title)| (title, draw(&project, place)));
    let text = to_pdf(drawings).map_err(|error| error.to_string())?;
    picture(output, &text, count_symbols(&project))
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
        count(count_symbols(&project), "part"),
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
/// the symbols that need it. The columns and what the parts in a line have in
/// common can be others than those of the design.
pub(crate) fn bom(
    path: &Path,
    variant: Option<&str>,
    (columns, group_by): (Option<&[String]>, Option<&[String]>),
    output: Option<&Path>,
) -> Result<Outcome, String> {
    let mut project = open_in(path, variant)?;
    let known = field_names(&project);
    let layout = &mut project.schematic.bom;
    if let Some(columns) = columns {
        let columns = columns.iter().filter(|column| !column.trim().is_empty());
        layout.columns = columns.map(|column| column_of(column, &known)).collect();
    }
    if let Some(names) = group_by {
        let names = names.iter().filter(|name| !name.trim().is_empty());
        layout.group_by = names.map(|name| known_name(name, &known)).collect();
    }
    let lines = nova_core::bom(&project);
    let parts = lines.iter().map(|line| line.references.len()).sum();
    let wrote = format!("{} in {}", count(parts, "part"), count(lines.len(), "line"));
    let json = json!({
        "lines": lines.iter().map(|line| json!({
            "references": line.references,
            "quantity": line.references.len(),
            "value": line.cell(VALUE),
            "footprint": line.about.get(FOOTPRINT),
            "symbol": line.about.get(SYMBOL),
            "manufacturer": line.about.get(MAKER),
            "part_number": line.about.get(PART_NUMBER),
            "properties": (line.about.iter())
                .filter(|(name, _)| ![VALUE, FOOTPRINT, SYMBOL].contains(&name.as_str()))
                .collect::<BTreeMap<_, _>>(),
        })).collect::<Vec<_>>(),
    });
    emit(&bom_csv(&project), output, &wrote, json)
}

/// The names of all that is known about some part.
fn field_names(project: &Project) -> BTreeSet<String> {
    let mut book = PartBook::new(&project.libraries);
    let symbols = project.schematic.symbols.values();
    let names = symbols.flat_map(|symbol| book.fields(symbol).into_keys());
    names.collect()
}

/// A column from what was typed, such as `Part number=MPN`.
fn column_of(text: &str, known: &BTreeSet<String>) -> BomColumn {
    // A name can have the sign in it too.
    let whole = known.contains(text.trim());
    let (name, title) = match text.split_once('=').filter(|_| !whole) {
        Some((name, title)) => (name, title.trim()),
        None => (text, ""),
    };
    BomColumn {
        name: known_name(name, known),
        title: title.to_string(),
    }
}

/// The name that was meant, whatever its case. If nothing is called so, that is
/// told, as a list without it may be what is wanted.
fn known_name(name: &str, known: &BTreeSet<String>) -> String {
    let name = name.trim();
    let wanted = name.to_lowercase();
    let usual = BUILT_IN_COLUMNS.into_iter().chain([MAKER, PART_NUMBER]);
    let all: Vec<&str> = usual.chain(known.iter().map(String::as_str)).collect();
    let same = all.iter().find(|own| **own == name);
    let found = same.or_else(|| all.iter().find(|own| own.to_lowercase() == wanted));
    if found.is_none() {
        let all: BTreeSet<&str> = all.iter().copied().collect();
        let all = Vec::from_iter(all).join(", ");
        warn(&format!("no part has {name:?}; there are {all}"));
    }
    found.map_or_else(|| name.to_string(), |own| own.to_string())
}

/// Where each part of the board is, for placing them. The positions fit the
/// Gerber files, where `y` grows upward.
pub(crate) fn pos(
    path: &Path,
    variant: Option<&str>,
    output: Option<&Path>,
) -> Result<Outcome, String> {
    let project = open_in(path, variant)?;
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
pub(crate) fn emit(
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
    let mut outcome = made(&project, &fab);
    outcome.json["files"] = names(&files);
    outcome.json["folder"] = shown.to_string().into();
    outcome.summary = format!("wrote {} to {shown}", count(files.len(), "file"));
    Ok(outcome)
}

/// Writes all that a factory needs into one ZIP file.
pub(crate) fn fab(path: &Path, variant: Option<&str>, output: &Path) -> Result<Outcome, String> {
    let project = open_in(path, variant)?;
    let fab = Fabrication::new(&project);
    let files = fab.files(&project.name, |_| true);
    let shown = output.display();
    write_new_output(output, pack(&files))?;
    let mut outcome = made(&project, &fab);
    outcome.json["files"] = names(&files);
    outcome.json["file"] = shown.to_string().into();
    outcome.summary = format!("wrote {shown}: {}", count(files.len(), "file"));
    Ok(outcome)
}

/// Writes all of the board into one file of the format IPC-2581.
pub(crate) fn ipc2581(
    path: &Path,
    variant: Option<&str>,
    output: &Path,
) -> Result<Outcome, String> {
    into_one(path, variant, output, |fab, name| {
        fab.ipc2581(name, SystemTime::now()).into_bytes()
    })
}

/// Writes all of the board as a packed folder of the format ODB++.
pub(crate) fn odb(path: &Path, variant: Option<&str>, output: &Path) -> Result<Outcome, String> {
    into_one(path, variant, output, |fab, name| {
        let now = SystemTime::now();
        pack_tar(&fab.odb(name, now), now)
    })
}

/// Writes a file that has all of the board in it.
fn into_one(
    path: &Path,
    variant: Option<&str>,
    output: &Path,
    content: impl FnOnce(&Fabrication, &str) -> Vec<u8>,
) -> Result<Outcome, String> {
    let project = open_in(path, variant)?;
    let fab = Fabrication::new(&project);
    let shown = output.display();
    write_new_output(output, content(&fab, &project.name))?;
    let mut outcome = made(&project, &fab);
    outcome.json["file"] = shown.to_string().into();
    outcome.summary = format!("wrote {shown}: {}", size(&project, &fab));
    Ok(outcome)
}

/// How much there is on a board.
fn size(project: &Project, fab: &Fabrication) -> String {
    let parts = count(project.board.parts.len(), "part");
    format!("{parts}, {}", count(fab.nets.len(), "net"))
}

fn names(files: &[(String, String)]) -> Value {
    files.iter().map(|(name, _)| name.as_str()).collect()
}

/// What one should know about what was made of a board.
fn made(project: &Project, fab: &Fabrication) -> Outcome {
    let errors = nova_layout::review_drc(project).errors().count();
    let mut lines = fab.notes.clone();
    if errors > 0 {
        let errors = count(errors, "error");
        lines.push(format!("{errors} against the rules; `nova drc` lists them"));
    }
    Outcome {
        lines,
        summary: String::new(),
        json: json!({ "notes": fab.notes, "errors": errors }),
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
