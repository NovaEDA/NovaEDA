//! What a command did, and printing it.

use std::io::{self, Write};

use nova_core::Point;
use nova_core::units::format_mm;
use serde_json::{Value, json};

use crate::args::Cli;

/// What a command did.
pub(crate) struct Outcome {
    /// The result, one line each.
    pub(crate) lines: Vec<String>,
    /// A closing line, left out with `--quiet`.
    pub(crate) summary: String,
    /// The same result for `--json`.
    pub(crate) json: Value,
    /// Whether problems were found, which gives exit code 1.
    pub(crate) found: bool,
}

/// A line that says what its value is.
pub(crate) fn labeled(label: &str, value: &str) -> String {
    format!("{:<11}{value}", format!("{label}:"))
}

/// A text for a column, which is never left empty.
pub(crate) fn cell(text: Option<&str>) -> String {
    text.filter(|text| !text.is_empty())
        .unwrap_or("-")
        .to_string()
}

pub(crate) fn point_text(point: Point) -> String {
    format!("{} {}", format_mm(point.x), format_mm(point.y))
}

/// A position as two lengths, written as in the files.
pub(crate) fn point_json(point: Point) -> Value {
    json!([format_mm(point.x), format_mm(point.y)])
}

/// Lines with their cells in columns, two spaces apart.
pub(crate) fn table(rows: &[Vec<String>]) -> Vec<String> {
    // Measured as printed, so that escapes do not move the columns.
    let rows: Vec<Vec<String>> = (rows.iter())
        .map(|row| row.iter().map(|cell| printable(cell)).collect())
        .collect();
    let mut widths = Vec::new();
    for row in &rows {
        widths.resize(widths.len().max(row.len()), 0);
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = cell.chars().count().max(*width);
        }
    }
    rows.iter()
        .map(|row| {
            let cells = row.iter().zip(&widths);
            let padded: Vec<_> = cells
                .map(|(cell, &width)| format!("{cell:width$}"))
                .collect();
            padded.join("  ").trim_end().to_string()
        })
        .collect()
}

/// A number with its noun, which takes an `s` unless there is one of it.
pub(crate) fn count(number: usize, noun: &str) -> String {
    let s = if number == 1 { "" } else { "s" };
    format!("{number} {noun}{s}")
}

/// Names and messages come from files and may hold control characters, which a
/// terminal would obey. They are shown as escapes instead.
pub(crate) fn printable(line: &str) -> String {
    let mut text = String::with_capacity(line.len());
    for character in line.chars() {
        if character.is_control() {
            text.extend(character.escape_default());
        } else {
            text.push(character);
        }
    }
    text
}

/// Says something that may not be as it should, which does not stop a command.
pub(crate) fn warn(message: &str) {
    eprintln!("warning: {}", printable(message));
}

pub(crate) fn print(cli: &Cli, outcome: &Outcome) -> io::Result<()> {
    let mut out = io::stdout().lock();
    if cli.json {
        return writeln!(out, "{:#}", outcome.json);
    }
    for line in &outcome.lines {
        writeln!(out, "{}", printable(line))?;
    }
    if !cli.quiet && !outcome.summary.is_empty() {
        writeln!(out, "{}", printable(&outcome.summary))?;
    }
    Ok(())
}
