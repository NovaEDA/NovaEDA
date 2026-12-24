//! `nova new`: creating a project.

use std::path::{Path, PathBuf};

use nova_parser::parser::prj_parser::create_prj;
use nova_parser::utils::fs::write_new;
use nova_parser::utils::path::is_valid_file_name;
use nova_schematic::DEFAULT_SYMBOLS;
use serde_json::json;

use crate::{Outcome, git};

/// Creates the project `name` in a new folder of the same name, set up for
/// git if `with_git` is set.
pub(crate) fn run(name: &str, with_git: bool, verbose: bool) -> Result<Outcome, String> {
    let folder = free_folder(name)?;
    let project = create_prj(folder, name).map_err(|error| error.to_string())?;
    let symbols = add_default_symbols(folder)?;
    let git = with_git && set_up_git(folder);

    let mut lines = Vec::new();
    if verbose {
        let documents = &project.manifest().documents;
        for path in [&documents.main_schematic, &documents.board] {
            let path = path.strip_prefix(".").unwrap_or(path);
            lines.push(folder.join(path).display().to_string());
        }
        lines.push(project.manifest_path().display().to_string());
        lines.push(symbols.display().to_string());
    }
    Ok(Outcome {
        lines,
        summary: format!("created {name}"),
        json: json!({ "name": name, "folder": folder, "git": git }),
        found: false,
    })
}

/// The folder for a new project of this name, which must not be there yet.
pub(crate) fn free_folder(name: &str) -> Result<&Path, String> {
    if !is_valid_file_name(name) {
        return Err(format!("{name:?} cannot be used as a project name"));
    }
    let folder = Path::new(name);
    // A link that leads nowhere is in the way as much as a folder is.
    if folder.symlink_metadata().is_ok() {
        return Err(format!("{name} already exists"));
    }
    Ok(folder)
}

/// Writes the symbols every project starts with, and returns their file.
pub(crate) fn add_default_symbols(folder: &Path) -> Result<PathBuf, String> {
    let file = folder.join("lib").join("std.nva_sym");
    write_new(&file, DEFAULT_SYMBOLS).map_err(|error| format!("{}: {error}", file.display()))?;
    Ok(file)
}

/// Whether git could be set up. The project is there by now; git not working
/// does not undo that.
pub(crate) fn set_up_git(folder: &Path) -> bool {
    git::set_up(folder)
        .inspect_err(|why| eprintln!("warning: git was not set up: {why}"))
        .is_ok()
}
