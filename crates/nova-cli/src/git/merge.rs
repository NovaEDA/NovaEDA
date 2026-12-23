//! `nova git merge`: putting the changes of two sides together.

use std::path::Path;

use nova_core::{Conflict, Merged, merge_boards, merge_schematics};
use nova_parser::parser::check_parse::FileKind;
use nova_parser::parser::pcb_parser::{parse_pcb_str, serialize_pcb};
use nova_parser::parser::sch_parser::{parse_sch_str, serialize_sch};
use nova_parser::parser::sexpr::FileError;
use nova_parser::utils::fs::write_replacing;
use serde_json::json;

use super::git;
use crate::{Outcome, count};

/// Merges the files into `ours`. `name` says what kind of files they are, as
/// git gives them to merge under other names.
pub(crate) fn run(base: &Path, ours: &Path, theirs: &Path, name: &Path) -> Result<Outcome, String> {
    let read = |path: &Path| {
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
    };
    let merge = match FileKind::from_path(name) {
        Some(FileKind::Schematic) => {
            |texts: &[String; 3]| merge_texts(texts, parse_sch_str, merge_schematics, serialize_sch)
        }
        Some(FileKind::Board) => {
            |texts: &[String; 3]| merge_texts(texts, parse_pcb_str, merge_boards, serialize_pcb)
        }
        _ => {
            let name = name.display();
            return Err(format!("{name}: only schematics and boards are merged"));
        }
    };
    let texts = [read(base)?, read(ours)?, read(theirs)?];
    let (text, conflicts) = match merge(&texts) {
        Ok(merged) => merged,
        Err(error) => return merge_as_text(base, ours, theirs, name, &error),
    };
    write_replacing(ours, &text).map_err(|error| format!("{}: {error}", ours.display()))?;

    let messages: Vec<String> = (conflicts.into_iter())
        .map(|conflict| conflict.message)
        .collect();
    let summary = match messages.len() {
        0 => String::new(),
        found => format!(
            "{}: {}; the file has what ours has",
            name.display(),
            count(found, "conflict")
        ),
    };
    Ok(Outcome {
        lines: (messages.iter())
            .map(|message| format!("{}: {message}", name.display()))
            .collect(),
        summary,
        found: !messages.is_empty(),
        json: json!({ "conflicts": messages }),
    })
}

/// The text with the changes of both sides, and what conflicts.
fn merge_texts<T: Default>(
    [base, ours, theirs]: &[String; 3],
    parse: fn(&str) -> Result<T, FileError>,
    merge: fn(&T, &T, &T) -> Merged<T>,
    serialize: fn(&T) -> Result<String, FileError>,
) -> Result<(String, Vec<Conflict>), FileError> {
    // A file that both sides added has no base, for which git gives an empty
    // file.
    let base = match base.trim().is_empty() {
        true => T::default(),
        false => parse(base)?,
    };
    let merged = merge(&base, &parse(ours)?, &parse(theirs)?);
    Ok((serialize(&merged.design)?, merged.conflicts))
}

/// Merges files that cannot be read as designs the way git does, with marks
/// around what conflicts, so that nothing of either side is lost.
fn merge_as_text(
    base: &Path,
    ours: &Path,
    theirs: &Path,
    name: &Path,
    error: &FileError,
) -> Result<Outcome, String> {
    let [base, ours, theirs] = [base, ours, theirs].map(|path| path.to_string_lossy());
    let mut arguments = vec!["merge-file", "-L", "ours", "-L", "base", "-L", "theirs"];
    arguments.extend(["--", &*ours, &*base, &*theirs]);
    let output = git(Path::new("."), &arguments)?;
    // The exit code is the number of conflicts, up to 127.
    if output.status.code().is_none_or(|code| code > 127) {
        let why = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git merge-file failed: {}", why.trim()));
    }
    let message = format!(
        "{}: merged as text, as it cannot be read: {error}",
        name.display()
    );
    Ok(Outcome {
        json: json!({ "conflicts": [message] }),
        lines: vec![message],
        summary: String::new(),
        // For a person to look at, even if the lines went together.
        found: true,
    })
}
