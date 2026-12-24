//! `nova check`: looking for mistakes in files and in the design.

use std::path::Path;

use nova_core::{Finding, FindingKind, check_design};
use nova_parser::parser::check_parse::{self, Problem, Report};
use nova_parser::parser::project::open_project;
use serde_json::{Value, json};

use crate::{Outcome, count};

/// Checks a file, or every Nova file in a folder. A project is then also
/// opened and its design checked, unless `syntax_only` is set.
pub(crate) fn run(path: &Path, syntax_only: bool, verbose: bool) -> Result<Outcome, String> {
    let report = find(path)?;

    let mut problems = report.problems;
    let mut findings = Vec::new();
    // Opening a project with unreadable files would report them a second time.
    if problems.is_empty() && !syntax_only && is_project(path) {
        match open_project(path) {
            Ok(opened) => findings = check_design(&opened.project),
            Err(error) => problems = error.problems,
        }
    }

    let mut lines = Vec::new();
    if verbose {
        let checked = report.checked.iter().map(|file| ("checked", file));
        let skipped = report.skipped.iter().map(|file| ("skipped", file));
        lines.extend(
            (checked.chain(skipped)).map(|(what, file)| format!("{what} {}", file.display())),
        );
    }
    lines.extend(problems.iter().map(Problem::to_string));
    lines.extend((findings.iter()).map(|finding| format!("design: {}", finding.message)));

    let found = problems.len() + findings.len();
    let summary = match found {
        0 => format!("no problems in {}", count(report.checked.len(), "file")),
        _ => count(found, "problem"),
    };
    Ok(Outcome {
        lines,
        summary,
        json: json!({
            "files": report.checked.len(),
            "problems": problems.iter().map(problem_json).collect::<Vec<_>>(),
            "findings": findings.iter().map(finding_json).collect::<Vec<_>>(),
        }),
        found: found > 0,
    })
}

/// Checks how the files at `path` are written. It is an error if there is no
/// Nova file there.
pub(crate) fn find(path: &Path) -> Result<Report, String> {
    std::fs::metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let report = check_parse::check(path);
    if report.checked.is_empty() && report.is_ok() {
        return Err(format!("no Nova files in {}", path.display()));
    }
    Ok(report)
}

/// Whether the path is a project file or a folder holding one.
fn is_project(path: &Path) -> bool {
    let is_manifest = |path: &Path| path.extension().is_some_and(|found| found == "nva_prj");
    if !path.is_dir() {
        return is_manifest(path);
    }
    std::fs::read_dir(path)
        .is_ok_and(|entries| entries.flatten().any(|entry| is_manifest(&entry.path())))
}

pub(crate) fn problem_json(problem: &Problem) -> Value {
    json!({
        "path": problem.path.display().to_string(),
        "line": problem.line,
        "column": problem.column,
        "message": problem.message,
    })
}

pub(crate) fn finding_json(finding: &Finding) -> Value {
    let kind = match finding.kind {
        FindingKind::DuplicateReference => "duplicate-reference",
        FindingKind::ZeroLength => "zero-length",
        FindingKind::NonPositiveWidth => "non-positive-width",
        FindingKind::MissingLayer => "missing-layer",
        FindingKind::MissingLibrarySymbol => "missing-library-symbol",
        FindingKind::MissingFootprint => "missing-footprint",
        FindingKind::MissingSymbol => "missing-symbol",
        FindingKind::PinWithoutLand => "pin-without-land",
        FindingKind::LandWithoutPin => "land-without-pin",
        FindingKind::UnsupportedTurn => "unsupported-turn",
        FindingKind::UnnumberedReference => "unnumbered-reference",
        FindingKind::PinNotConnected => "pin-not-connected",
        FindingKind::NoConnectConnected => "no-connect-connected",
        FindingKind::StrayNoConnect => "stray-no-connect",
        FindingKind::LabelConnectsNothing => "label-connects-nothing",
        FindingKind::NetNameConflict => "net-name-conflict",
        FindingKind::OutputConflict => "output-conflict",
        FindingKind::PowerNotDriven => "power-not-driven",
    };
    let ids: Vec<_> = finding.ids.iter().map(ToString::to_string).collect();
    json!({ "kind": kind, "ids": ids, "message": finding.message })
}
