//! `nova fmt`: rewriting files in the form Nova writes them.

use std::path::{Path, PathBuf};

use nova_parser::parser::check_parse::{FileKind, Problem};
use nova_parser::parser::fp_parser::{parse_fp_str, serialize_fp};
use nova_parser::parser::mod_parser::{parse_mod_str, serialize_mod};
use nova_parser::parser::pcb_parser::{parse_pcb_str, serialize_pcb};
use nova_parser::parser::sch_parser::{parse_sch_str, serialize_sch};
use nova_parser::parser::sym_parser::{parse_sym_str, serialize_sym};
use nova_parser::utils::fs::write_replacing;
use serde_json::json;

use crate::{Outcome, check, count};

/// Rewrites a file, or every Nova file in a folder, or with `only_check` set
/// tells which of them would change. Nothing is written if one of the files
/// has a problem.
///
/// Project files are left alone: they are written by hand and may hold
/// comments.
pub(crate) fn run(path: &Path, only_check: bool) -> Result<Outcome, String> {
    let report = check::find(path)?;

    let mut changes = Vec::new();
    if report.problems.is_empty() {
        for file in &report.checked {
            if let Some(text) = standard_form(file)? {
                changes.push((file.clone(), text));
            }
        }
    }
    if !only_check {
        for (file, text) in &changes {
            write_replacing(file, text).map_err(|error| format!("{}: {error}", file.display()))?;
        }
    }

    let files: Vec<PathBuf> = changes.into_iter().map(|(file, _)| file).collect();
    let mut lines: Vec<String> = report.problems.iter().map(Problem::to_string).collect();
    lines.extend(files.iter().map(|file| match only_check {
        true => format!("{} is not formatted", file.display()),
        false => format!("formatted {}", file.display()),
    }));
    let summary = if !report.problems.is_empty() {
        let found = count(report.problems.len(), "problem");
        format!("{found}, nothing was written")
    } else if files.is_empty() {
        "nothing to format".to_string()
    } else if only_check {
        format!("{} not formatted", count(files.len(), "file"))
    } else {
        format!("{} formatted", count(files.len(), "file"))
    };
    Ok(Outcome {
        lines,
        summary,
        found: !report.problems.is_empty() || (only_check && !files.is_empty()),
        json: json!({
            "files": files.iter().map(|file| file.display().to_string()).collect::<Vec<_>>(),
            "written": !only_check,
            "problems": report.problems.iter().map(check::problem_json).collect::<Vec<_>>(),
        }),
    })
}

/// The text the file should have, if that is not the text it has.
fn standard_form(path: &Path) -> Result<Option<String>, String> {
    let failed = |why: String| format!("{}: {why}", path.display());
    let kind = FileKind::from_path(path).ok_or_else(|| failed("not a Nova file".to_string()))?;
    let text = std::fs::read_to_string(path).map_err(|error| failed(error.to_string()))?;
    let standard = match kind {
        FileKind::Project => return Ok(None),
        FileKind::Schematic => parse_sch_str(&text)
            .and_then(|read| serialize_sch(&read))
            .map_err(|error| error.to_string()),
        FileKind::Board => parse_pcb_str(&text)
            .and_then(|read| serialize_pcb(&read))
            .map_err(|error| error.to_string()),
        FileKind::SymbolLibrary => parse_sym_str(&text)
            .and_then(|read| serialize_sym(&read))
            .map_err(|error| error.to_string()),
        FileKind::Footprint => parse_fp_str(&text)
            .and_then(|read| serialize_fp(&read))
            .map_err(|error| error.to_string()),
        FileKind::Module => parse_mod_str(&text)
            .and_then(|read| serialize_mod(&read))
            .map_err(|error| error.to_string()),
    }
    .map_err(failed)?;
    Ok((standard != text).then_some(standard))
}
