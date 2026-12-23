//! `nova git`: setting up git for a project.

use std::io;
use std::path::Path;
use std::process::{Command, Output};

use nova_parser::utils::fs::write_replacing;
use serde_json::json;

use crate::Outcome;

/// Files for git to leave out: lock files and files left by a failed save.
const IGNORED: &[&str] = &["*.nva_lck", "*.tmp"];

/// Nova files are text with LF line ends on every system, so that saving a
/// file on another system does not change every line of it.
const ATTRIBUTES: &[&str] = &[
    "*.nva_prj text eol=lf",
    "*.nva_sch text eol=lf",
    "*.nva_pcb text eol=lf",
    "*.nva_sym text eol=lf",
    "*.nva_fp text eol=lf",
    "*.nva_mod text eol=lf",
];

/// What [`set_up`] changed.
pub(crate) struct Setup {
    /// Whether a repository was created.
    pub(crate) repository: bool,
    /// The files that were written.
    pub(crate) files: Vec<&'static str>,
}

/// `nova git init`
pub(crate) fn init(verbose: bool) -> Result<Outcome, String> {
    let setup = set_up(Path::new("."))?;
    let mut lines = Vec::new();
    if verbose {
        if setup.repository {
            lines.push("created a repository".to_string());
        }
        lines.extend(setup.files.iter().map(|file| format!("wrote {file}")));
    }
    let summary = if !setup.repository && setup.files.is_empty() {
        "git is already set up"
    } else {
        "set up git"
    };
    Ok(Outcome {
        lines,
        summary: summary.to_string(),
        json: json!({
            "repository_created": setup.repository,
            "files_written": setup.files,
        }),
        found: false,
    })
}

/// Makes `folder` ready for git. A repository is created unless the folder is
/// already in one. Lines are added to `.gitignore` and `.gitattributes`;
/// what is in them stays.
pub(crate) fn set_up(folder: &Path) -> Result<Setup, String> {
    let repository = !git(folder, &["rev-parse", "--git-dir"])?.status.success();
    if repository {
        let made = git(folder, &["init"])?;
        if !made.status.success() {
            let why = String::from_utf8_lossy(&made.stderr);
            return Err(format!("git init failed: {}", why.trim()));
        }
    }
    let mut files = Vec::new();
    for (name, wanted) in [(".gitignore", IGNORED), (".gitattributes", ATTRIBUTES)] {
        let path = folder.join(name);
        let wrote = add_lines(&path, wanted);
        if wrote.map_err(|error| format!("{}: {error}", path.display()))? {
            files.push(name);
        }
    }
    Ok(Setup { repository, files })
}

fn git(folder: &Path, arguments: &[&str]) -> Result<Output, String> {
    Command::new("git")
        .args(arguments)
        .current_dir(folder)
        .output()
        .map_err(|error| format!("cannot run git: {error}"))
}

/// Adds the lines that the file does not have yet. Returns whether it wrote.
fn add_lines(path: &Path, wanted: &[&str]) -> io::Result<bool> {
    let mut text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let missing: Vec<&str> = (wanted.iter().copied())
        .filter(|wanted| !text.lines().any(|line| line.trim() == *wanted))
        .collect();
    if missing.is_empty() {
        return Ok(false);
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    for line in missing {
        text.push_str(line);
        text.push('\n');
    }
    write_replacing(path, &text)?;
    Ok(true)
}
