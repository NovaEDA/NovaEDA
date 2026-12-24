//! `nova git`: using git with a project.

pub(crate) mod hook;
pub(crate) mod merge;
pub(crate) mod setup;

use std::io;
use std::path::Path;
use std::process::{Command, Output};

use nova_parser::utils::fs::write_replacing;
use serde_json::json;

use crate::Outcome;

/// Files for git to leave out: lock files, copies with changes that are not
/// saved, and files left by a failed save.
const IGNORED: &[&str] = &["*.nva_lck", "*.autosave", "*.tmp"];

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
    let repository = !is_repository(folder)?;
    if repository {
        let made = git(folder, &["init"])?;
        if !made.status.success() {
            let why = String::from_utf8_lossy(&made.stderr);
            return Err(format!("git init failed: {}", why.trim()));
        }
    }
    let mut files = Vec::new();
    for (name, wanted) in [(".gitignore", IGNORED), (".gitattributes", ATTRIBUTES)] {
        if add_lines(&folder.join(name), wanted)? {
            files.push(name);
        }
    }
    Ok(Setup { repository, files })
}

/// Runs `git` in a folder. That it failed is for the caller to see.
pub(crate) fn git(folder: &Path, arguments: &[&str]) -> Result<Output, String> {
    Command::new("git")
        .args(arguments)
        .current_dir(folder)
        .output()
        .map_err(|error| format!("cannot run git: {error}"))
}

/// What `git` prints. It is an error if it fails.
pub(crate) fn git_text(folder: &Path, arguments: &[&str]) -> Result<String, String> {
    let output = git(folder, arguments)?;
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr);
        let name = arguments.first().unwrap_or(&"");
        return Err(format!("git {name} failed: {}", why.trim()));
    }
    String::from_utf8(output.stdout).map_err(|_| "git printed text that is not UTF-8".to_string())
}

/// Whether the folder is in a repository.
pub(crate) fn is_repository(folder: &Path) -> Result<bool, String> {
    Ok(git(folder, &["rev-parse", "--git-dir"])?.status.success())
}

/// Adds the lines that the file does not have yet. Returns whether it wrote.
fn add_lines(path: &Path, wanted: &[&str]) -> Result<bool, String> {
    let fail = |error: io::Error| format!("{}: {error}", path.display());
    let mut text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(fail(error)),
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
    write_replacing(path, &text).map_err(fail)?;
    Ok(true)
}
