//! `nova lib check`: looking for mistakes in libraries.

use std::path::Path;

use nova_core::{Libraries, check_libraries};
use nova_parser::parser::check_parse::Problem;
use nova_parser::parser::project::{Library, load_libraries};
use serde_json::json;

use crate::check::{finding_json, problem_json};
use crate::{Outcome, count};

/// Looks for files that cannot be read, names used twice and parts that do not
/// go with their footprint.
pub(crate) fn run(path: &Path) -> Result<Outcome, String> {
    std::fs::metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;

    let mut problems = Vec::new();
    let mut findings = Vec::new();
    let mut files = 0;
    match load_libraries(path) {
        Ok(found) => {
            files = found.len();
            if files == 0 {
                return Err(format!("no library files in {}", path.display()));
            }
            let mut libraries = Libraries::default();
            for file in found {
                match file.library {
                    Library::Symbols(library) => libraries.symbols.push(library),
                    Library::Footprint(footprint) => libraries.footprints.push(footprint),
                    Library::Modules(modules) => libraries.modules.modules.extend(modules),
                }
            }
            findings = check_libraries(&libraries);
        }
        Err(error) => problems = error.problems,
    }

    let mut lines: Vec<String> = problems.iter().map(Problem::to_string).collect();
    lines.extend(findings.iter().map(|finding| finding.message.clone()));
    let summary = match lines.len() {
        0 => format!("no problems in {}", count(files, "library file")),
        found => count(found, "problem"),
    };
    Ok(Outcome {
        found: !lines.is_empty(),
        lines,
        summary,
        json: json!({
            "files": files,
            "problems": problems.iter().map(problem_json).collect::<Vec<_>>(),
            "findings": findings.iter().map(finding_json).collect::<Vec<_>>(),
        }),
    })
}
