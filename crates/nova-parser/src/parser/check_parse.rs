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
//! | `.nva_mod` | As [`parse_mod_str`] reads it, including each `sym` and `fp` inside |
//!
//! Only the form of each file is checked, not the design: a missing document,
//! a wire that connects nothing or a reference used twice is not reported.
//! The lock file `.nva_lck` has no format yet.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::parser::fp_parser::parse_fp_str;
use crate::parser::mod_parser::{ModError, parse_mod_str};
use crate::parser::pcb_parser::parse_pcb_str;
use crate::parser::prj_parser::{ProjectError, parse_prj_str};
use crate::parser::sch_parser::parse_sch_str;
use crate::parser::sexpr::FileError;
use crate::parser::sym_parser::parse_sym_str;
use crate::utils::parallel;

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
    pub(crate) fn new(path: &Path, message: impl Into<String>) -> Self {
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
        Ok(text) => text_problems(kind, path, &text),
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
    walk(path.as_ref(), &mut report.problems, &mut |path| {
        if FileKind::from_path(&path).is_some() {
            report.checked.push(path);
        } else if has_nova_extension(&path) {
            report.skipped.push(path);
        }
    });
    report.checked.sort();
    report.skipped.sort();
    let problems = parallel::map(&report.checked, usize::MAX, |file| {
        check_file(file).problems
    });
    report.problems.extend(problems.into_iter().flatten());
    report
}

/// Calls `found` for every file in `folder` and the folders inside it. Links to
/// folders are not followed. A folder that cannot be read is a problem.
pub(crate) fn walk(folder: &Path, problems: &mut Vec<Problem>, found: &mut impl FnMut(PathBuf)) {
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let entries =
            std::fs::read_dir(&folder).and_then(|entries| entries.collect::<io::Result<Vec<_>>>());
        let entries = match entries {
            Ok(entries) => entries,
            Err(error) => {
                let message = format!("cannot read the folder: {error}");
                problems.push(Problem::new(&folder, message));
                continue;
            }
        };
        for entry in entries {
            // The type of a link is not that of its target.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push(entry.path());
            } else {
                found(entry.path());
            }
        }
    }
}

fn has_nova_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.starts_with("nva_"))
}

/// Checks text that is not in a file, such as an older state of one. `path`
/// says which kind of file it would be, and is what the problems name.
///
/// # Examples
///
/// ```
/// use nova_parser::parser::check_parse::check_text;
///
/// assert!(check_text("old.nva_sch", "(schematic (format 1))").is_ok());
/// let report = check_text("old.nva_sch", "(schematic");
/// assert_eq!(report.problems.len(), 1);
/// ```
pub fn check_text(path: impl AsRef<Path>, text: &str) -> Report {
    let path = path.as_ref();
    let Some(kind) = FileKind::from_path(path) else {
        return Report::failed(Problem::new(path, "not a Nova file that can be checked"));
    };
    Report {
        checked: vec![path.to_path_buf()],
        skipped: Vec::new(),
        problems: text_problems(kind, path, text),
    }
}

/// Finds the mistakes in the contents of a file of a known kind.
fn text_problems(kind: FileKind, path: &Path, text: &str) -> Vec<Problem> {
    let problems = match kind {
        FileKind::Project => parse_prj_str(text)
            .err()
            .map(|error| prj_problems(path, text, error)),
        FileKind::Schematic => parse_sch_str(text)
            .err()
            .map(|error| file_problems(path, error)),
        FileKind::Board => parse_pcb_str(text)
            .err()
            .map(|error| file_problems(path, error)),
        FileKind::SymbolLibrary => parse_sym_str(text)
            .err()
            .map(|error| file_problems(path, error)),
        FileKind::Footprint => parse_fp_str(text)
            .err()
            .map(|error| file_problems(path, error)),
        FileKind::Module => parse_mod_str(text)
            .err()
            .map(|error| mod_problems(path, error)),
    };
    problems.unwrap_or_default()
}

/// What an S-expression parser found.
pub(crate) fn file_problems(path: &Path, error: FileError) -> Vec<Problem> {
    vec![match error {
        FileError::Parse(error) => Problem::at(path, error.line, error.column, error.message),
        FileError::Io(error) => Problem::new(path, format!("cannot read: {error}")),
        error => Problem::new(path, error.to_string()),
    }]
}

/// What the project file parser found in `text`.
pub(crate) fn prj_problems(path: &Path, text: &str, error: ProjectError) -> Vec<Problem> {
    vec![match error {
        ProjectError::Parse(error) => match error.span() {
            Some(span) => {
                let (line, column) = position(text, span.start);
                Problem::at(path, line, column, error.message())
            }
            None => Problem::new(path, error.message()),
        },
        ProjectError::Io(error) => Problem::new(path, format!("cannot read: {error}")),
        error => Problem::new(path, error.to_string()),
    }]
}

/// The line and column of a byte offset.
fn position(text: &str, offset: usize) -> (usize, usize) {
    let before = text.get(..offset).unwrap_or(text);
    let line_start = before.rfind('\n').map_or(0, |at| at + 1);
    let line = before.matches('\n').count() + 1;
    (line, before[line_start..].chars().count() + 1)
}

/// What the module parser found.
pub(crate) fn mod_problems(path: &Path, error: ModError) -> Vec<Problem> {
    match error {
        ModError::Parse(error) => {
            vec![Problem::at(path, error.line, error.column, error.message)]
        }
        ModError::Modules(messages) => messages
            .into_iter()
            .map(|message| Problem::new(path, message))
            .collect(),
        ModError::Io(error) => vec![Problem::new(path, format!("cannot read: {error}"))],
        error => vec![Problem::new(path, error.to_string())],
    }
}
