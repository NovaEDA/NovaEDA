//! `nova git hook`: what git runs at certain times.

use std::path::Path;

use nova_parser::parser::check_parse::{FileKind, Problem, check_text};
use serde_json::json;

use super::git_text;
use crate::check::problem_json;
use crate::{Outcome, count};

/// Checks how the files that are about to be committed are written.
///
/// What is checked is what git will commit, which is not always what is in the
/// folder. The design itself is not checked, as it may be unfinished.
pub(crate) fn pre_commit() -> Result<Outcome, String> {
    let folder = Path::new(".");
    let staged = git_text(
        folder,
        &[
            "diff",
            "--cached",
            "--name-only",
            "--no-renames",
            "--diff-filter=AM",
            "-z",
        ],
    )?;
    let mut checked = 0;
    let mut problems = Vec::new();
    // Between zero bytes the names are not quoted.
    for name in staged.split_terminator('\0') {
        if FileKind::from_path(Path::new(name)).is_none() {
            continue;
        }
        let text = git_text(folder, &["show", &format!(":{name}")])?;
        problems.extend(check_text(name, &text).problems);
        checked += 1;
    }
    let summary = match problems.len() {
        // Nothing to say at every commit.
        0 => String::new(),
        found => format!("{}, not committed", count(found, "problem")),
    };
    Ok(Outcome {
        lines: problems.iter().map(Problem::to_string).collect(),
        summary,
        json: json!({
            "files": checked,
            "problems": problems.iter().map(problem_json).collect::<Vec<_>>(),
        }),
        found: !problems.is_empty(),
    })
}
