//! Checking the syntax of Nova files.
//!
//! [`check`] takes a path. A file is checked according to its extension, and a
//! folder has every Nova file below it checked.
//!
//! | Extension | What is checked |
//! |---|---|
//! | `.nva_prj` | As [`parse_prj_str`] reads it |
//! | `.nva_sch` | As [`parse_sch_str`] reads it |
//! | `.nva_pcb` | As [`parse_pcb_str`] reads it |
//! | `.nva_sym` | As [`parse_sym_str`] reads it |
//! | `.nva_fp` | As [`parse_fp_str`] reads it |
//! | `.nva_mod` | The JSON, each `sym` and `fp` inside, and that they belong together |
//!
//! Only the form of each file is checked, not the design: a missing document,
//! a wire that connects nothing or a reference used twice is not reported.
//! The lock file `.nva_lck` has no format yet.

use std::collections::HashSet;
use std::fmt;
use std::io;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use semver::Version;
use serde::Deserialize;

use crate::parser::fp_parser::parse_fp_str;
use crate::parser::pcb_parser::parse_pcb_str;
use crate::parser::prj_parser::{ProjectError, parse_prj_str};
use crate::parser::sch_parser::parse_sch_str;
use crate::parser::sexpr::FileError;
use crate::parser::sym_parser::parse_sym_str;

/// The major version of the `.nva_mod` format that is understood.
const MODULE_FORMAT: u64 = 1;

/// The kinds of Nova files that can be checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// `.nva_prj`
    Project,
    /// `.nva_sch`
    Schematic,
    /// `.nva_pcb`
    Board,
    /// `.nva_sym`
    SymbolLibrary,
    /// `.nva_fp`
    Footprint,
    /// `.nva_mod`
    Module,
}

impl FileKind {
    /// The kind a file has by its extension, which is matched exactly.
    pub fn from_path(path: &Path) -> Option<Self> {
        Some(match path.extension()?.to_str()? {
            "nva_prj" => Self::Project,
            "nva_sch" => Self::Schematic,
            "nva_pcb" => Self::Board,
            "nva_sym" => Self::SymbolLibrary,
            "nva_fp" => Self::Footprint,
            "nva_mod" => Self::Module,
            _ => return None,
        })
    }
}

/// Something wrong with a file or folder.
///
/// It is shown as `path:line:column: message`, or `path: message` when no
/// place in the file is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The file or folder.
    pub path: PathBuf,
    /// Line number, from 1.
    pub line: Option<usize>,
    /// Column, from 1.
    pub column: Option<usize>,
    /// What is wrong.
    pub message: String,
}

impl Problem {
    /// A problem with no known place in the file.
    fn new(path: &Path, message: impl Into<String>) -> Self {
        Problem {
            path: path.to_path_buf(),
            line: None,
            column: None,
            message: message.into(),
        }
    }

    fn at(path: &Path, line: usize, column: usize, message: impl Into<String>) -> Self {
        Problem {
            line: Some(line),
            column: Some(column),
            ..Self::new(path, message)
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.path.display())?;
        if let (Some(line), Some(column)) = (self.line, self.column) {
            write!(f, ":{line}:{column}")?;
        }
        write!(f, ": {}", self.message)
    }
}

/// The result of a check.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// The files that were checked, in path order.
    pub checked: Vec<PathBuf>,
    /// Files with an `nva_` extension that there is no check for, such as
    /// `.nva_lck` or a misspelled extension. Only filled for a folder.
    pub skipped: Vec<PathBuf>,
    /// Everything that is wrong.
    pub problems: Vec<Problem>,
}

impl Report {
    /// Whether nothing is wrong. This is also true if no file was found, so
    /// look at [`Report::checked`] as well.
    pub fn is_ok(&self) -> bool {
        self.problems.is_empty()
    }

    fn failed(problem: Problem) -> Self {
        Report {
            problems: vec![problem],
            ..Report::default()
        }
    }
}

/// Checks a file, or every Nova file in a folder.
///
/// This looks at what `path` is and calls [`check_dir`] for a folder and
/// [`check_file`] for anything else. A path that does not exist is reported as
/// a problem.
///
/// # Examples
///
/// ```no_run
/// use nova_parser::parser::check_parse::check;
///
/// let report = check("example/files");
/// for problem in &report.problems {
///     println!("{problem}");
/// }
/// println!("{} files checked", report.checked.len());
/// ```
pub fn check(path: impl AsRef<Path>) -> Report {
    let path = path.as_ref();
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => check_dir(path),
        Ok(_) => check_file(path),
        Err(error) => Report::failed(Problem::new(path, format!("cannot read: {error}"))),
    }
}

/// Checks one file. Its extension says which kind it is.
///
/// A file of another kind is reported as a problem and not read.
pub fn check_file(path: impl AsRef<Path>) -> Report {
    let path = path.as_ref();
    let Some(kind) = FileKind::from_path(path) else {
        return Report::failed(Problem::new(path, "not a Nova file that can be checked"));
    };
    let problems = match std::fs::read_to_string(path) {
        Ok(text) => check_text(kind, path, &text),
        Err(error) => vec![Problem::new(path, format!("cannot read: {error}"))],
    };
    Report {
        checked: vec![path.to_path_buf()],
        skipped: Vec::new(),
        problems,
    }
}

/// Checks every Nova file in a folder and the folders inside it.
///
/// Other files are ignored. Links to folders are not followed, so a link that
/// leads back up cannot make the check run forever.
///
/// Files are checked on all processors at once. The report is the same as if
/// they were checked one after another.
pub fn check_dir(path: impl AsRef<Path>) -> Report {
    let mut report = Report::default();
    let mut folders = vec![path.as_ref().to_path_buf()];
    while let Some(folder) = folders.pop() {
        let entries =
            std::fs::read_dir(&folder).and_then(|entries| entries.collect::<io::Result<Vec<_>>>());
        let entries = match entries {
            Ok(entries) => entries,
            Err(error) => {
                let message = format!("cannot read the folder: {error}");
                report.problems.push(Problem::new(&folder, message));
                continue;
            }
        };
        for entry in entries {
            let path = entry.path();
            // The type of a link is not that of its target.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push(path);
            } else if FileKind::from_path(&path).is_some() {
                report.checked.push(path);
            } else if has_nova_extension(&path) {
                report.skipped.push(path);
            }
        }
    }
    report.checked.sort();
    report.skipped.sort();
    report.problems.extend(check_all(&report.checked));
    report
}

/// Checks the files, several at a time. The problems are in the order of
/// `files`.
fn check_all(files: &[PathBuf]) -> Vec<Problem> {
    let next = AtomicUsize::new(0);
    // Each worker takes the next file that no other has taken, so that one
    // large file does not hold up the rest.
    let work = || {
        let mut found = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(file) = files.get(index) else {
                return found;
            };
            found.push((index, check_file(file).problems));
        }
    };
    let workers = thread::available_parallelism()
        .map_or(1, NonZeroUsize::get)
        .min(files.len());
    let mut found = thread::scope(|scope| {
        // This thread is one of the workers. A thread that cannot be started
        // is done without.
        let others: Vec<_> = (1..workers)
            .filter_map(|_| thread::Builder::new().spawn_scoped(scope, work).ok())
            .collect();
        let mut found = work();
        for other in others {
            match other.join() {
                Ok(theirs) => found.extend(theirs),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        found
    });
    found.sort_by_key(|(index, _)| *index);
    found
        .into_iter()
        .flat_map(|(_, problems)| problems)
        .collect()
}

fn has_nova_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.starts_with("nva_"))
}

/// Checks the contents of a file of a known kind.
fn check_text(kind: FileKind, path: &Path, text: &str) -> Vec<Problem> {
    match kind {
        FileKind::Project => check_project(path, text),
        FileKind::Schematic => problems_of(path, parse_sch_str(text)),
        FileKind::Board => problems_of(path, parse_pcb_str(text)),
        FileKind::SymbolLibrary => problems_of(path, parse_sym_str(text)),
        FileKind::Footprint => problems_of(path, parse_fp_str(text)),
        FileKind::Module => check_module(path, text),
    }
}

/// The problem an S-expression parser found, if any.
fn problems_of<T>(path: &Path, result: Result<T, FileError>) -> Vec<Problem> {
    match result {
        Ok(_) => Vec::new(),
        Err(FileError::Parse(error)) => {
            vec![Problem::at(path, error.line, error.column, error.message)]
        }
        Err(error) => vec![Problem::new(path, error.to_string())],
    }
}

fn check_project(path: &Path, text: &str) -> Vec<Problem> {
    match parse_prj_str(text) {
        Ok(_) => Vec::new(),
        Err(ProjectError::Parse(error)) => {
            vec![match error.span() {
                Some(span) => {
                    let (line, column) = position(text, span.start);
                    Problem::at(path, line, column, error.message())
                }
                None => Problem::new(path, error.message()),
            }]
        }
        Err(error) => vec![Problem::new(path, error.to_string())],
    }
}

/// The line and column of a byte offset.
fn position(text: &str, offset: usize) -> (usize, usize) {
    let before = text.get(..offset).unwrap_or(text);
    let line_start = before.rfind('\n').map_or(0, |at| at + 1);
    let line = before.matches('\n').count() + 1;
    (line, before[line_start..].chars().count() + 1)
}

/// The contents of a `.nva_mod` file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModuleFile {
    format_version: Version,
    modules: Vec<Module>,
}

/// One part: a symbol library and its footprint, as lines of text.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Module {
    name: String,
    sym: Vec<String>,
    fp: Vec<String>,
}

fn check_module(path: &Path, text: &str) -> Vec<Problem> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let unsupported = |version: &Version| {
        let message = format!("Unsupported module format version: {version}");
        vec![Problem::new(path, message)]
    };
    let file: ModuleFile = match serde_json::from_str(text) {
        Ok(file) => file,
        Err(error) => {
            // A newer format may not match at all; its version explains more.
            let version = serde_json::from_str::<serde_json::Value>(text)
                .ok()
                .and_then(|value| Version::parse(value.get("format_version")?.as_str()?).ok());
            return match version {
                Some(version) if version.major != MODULE_FORMAT => unsupported(&version),
                _ => vec![json_problem(path, &error)],
            };
        }
    };
    if file.format_version.major != MODULE_FORMAT {
        return unsupported(&file.format_version);
    }

    let mut problems = Vec::new();
    let mut names = HashSet::new();
    for module in &file.modules {
        let name = module.name.as_str();
        let mut report = |message: String| {
            let message = format!("module \"{name}\": {message}");
            problems.push(Problem::new(path, message));
        };
        if !names.insert(name) {
            report("the name is used twice".to_string());
        }
        // A line of an error is the number of the string in the list.
        match parse_fp_str(&module.fp.join("\n")) {
            Ok(footprint) if footprint.name != name => {
                let found = footprint.name;
                report(format!("the footprint in `fp` is named \"{found}\""));
            }
            Ok(_) => {}
            Err(error) => report(format!("`fp`: {error}")),
        }
        match parse_sym_str(&module.sym.join("\n")) {
            Ok(library) => {
                let symbols = library.resolve_all();
                if symbols.is_empty() {
                    report("`sym` has no symbol".to_string());
                }
                for (symbol, info) in symbols {
                    if info.footprint.as_deref() != Some(name) {
                        report(format!(
                            "symbol {symbol} in `sym` does not name the footprint \"{name}\""
                        ));
                    }
                }
            }
            Err(error) => report(format!("`sym`: {error}")),
        }
    }
    problems
}

fn json_problem(path: &Path, error: &serde_json::Error) -> Problem {
    let text = error.to_string();
    // The place is kept apart from the message.
    let message = text
        .rsplit_once(" at line ")
        .map_or(text.as_str(), |(message, _)| message);
    Problem::at(path, error.line(), error.column(), message)
}
