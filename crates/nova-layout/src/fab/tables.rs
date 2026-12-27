//! The lists of parts as text, for spreadsheets and for the machines that
//! place them.

use std::borrow::Cow;

use nova_core::units::{format_deg, format_mm};
use nova_core::{BomColumn, Project, bom, positions};

use super::side_name;

/// The bill of materials as CSV, with the columns and lines that the design has
/// [for it](nova_core::Schematic::bom).
pub fn bom_csv(project: &Project) -> String {
    let columns = &project.schematic.bom.columns;
    let titles: Vec<&str> = columns.iter().map(BomColumn::title).collect();
    let lines = bom(project).into_iter().map(|line| {
        let cells = columns.iter().map(|column| line.cell(&column.name));
        cells.map(Cow::into_owned).collect()
    });
    csv(&titles, lines)
}

/// Where each part goes as CSV. As in the Gerber files `y` grows upward.
pub fn positions_csv(project: &Project) -> String {
    let titles = [
        "Reference",
        "Value",
        "Footprint",
        "X (mm)",
        "Y (mm)",
        "Rotation (deg)",
        "Side",
    ];
    let number = |text: String, unit: &str| text.trim_end_matches(unit).to_string();
    let lines = positions(project).into_iter().map(|part| {
        [
            part.reference,
            part.value,
            part.footprint,
            number(format_mm(part.at.x), "mm"),
            number(format_mm(part.at.y), "mm"),
            number(format_deg(part.turn), "deg"),
            side_name(part.side).to_string(),
        ]
        .to_vec()
    });
    csv(&titles, lines)
}

fn csv(titles: &[&str], lines: impl Iterator<Item = Vec<String>>) -> String {
    let line = |cells: Vec<String>| cells.join(",") + "\n";
    let titles = line(titles.iter().map(|title| csv_field(title)).collect());
    let lines = lines.map(|cells| line(cells.iter().map(|cell| csv_field(cell)).collect()));
    std::iter::once(titles).chain(lines).collect()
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
