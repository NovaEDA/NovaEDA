//! `nova migrate`: bringing files of an older format up to date.
//!
//! Format 1 is the only format so far, so there is nothing to convert: a file
//! that can be read is up to date, and one that cannot is a problem.

use std::path::Path;

use nova_parser::parser::check_parse::Problem;
use serde_json::json;

use crate::{Outcome, check, count};

/// Looks at the file or folder for files that need converting.
pub(crate) fn run(path: &Path) -> Result<Outcome, String> {
    let report = check::find(path)?;
    let lines: Vec<String> = report.problems.iter().map(Problem::to_string).collect();
    let summary = if lines.is_empty() {
        let checked = count(report.checked.len(), "file");
        format!("{checked} checked, nothing to migrate")
    } else {
        count(lines.len(), "problem")
    };
    Ok(Outcome {
        found: !lines.is_empty(),
        json: json!({
            "files": report.checked.len(),
            "migrated": [],
            "problems": report.problems.iter().map(check::problem_json).collect::<Vec<_>>(),
        }),
        lines,
        summary,
    })
}
