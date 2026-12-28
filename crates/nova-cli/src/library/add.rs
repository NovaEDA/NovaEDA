//! `nova lib add`: copying parts of the standard library into a project.

use std::collections::BTreeSet;
use std::path::Path;

use nova_parser::parser::project::{lock_path, open_project};
use nova_parser::parser::shelf::{FOLDER_VARIABLE, Shelf, standard_folder};
use nova_parser::utils::fs::try_lock;
use serde_json::json;

use crate::{Outcome, count};

/// Copies the parts called `names` into the project in the current folder.
/// Without names, those are copied that its design names and it does not have.
pub(crate) fn run(names: &[String]) -> Result<Outcome, String> {
    let project = Path::new(".");
    let lock = lock_path(project).map_err(|error| error.to_string())?;
    let _lock = try_lock(&lock)
        .map_err(|error| format!("{}: {error}", lock.display()))?
        .ok_or("the project is open in another program")?;
    let folder = standard_folder().ok_or_else(|| {
        format!(
            "there is no standard library; the editor can load it, or {FOLDER_VARIABLE} can name \
             its folder"
        )
    })?;
    let shelf = Shelf::open(folder);

    let is_there = |name: &String| shelf.symbol(name).is_some() || shelf.footprint(name).is_some();
    let (names, missing) = match names {
        [] => missing_parts(project)?.into_iter().partition(is_there),
        names => (names.to_vec(), Vec::new()),
    };
    let mut files = Vec::new();
    for name in &names {
        for file in shelf.take(name, project)? {
            let file = file.path.strip_prefix(".").unwrap_or(&file.path);
            let file = file.display().to_string();
            // Several symbols can go into one library.
            if !files.contains(&file) {
                files.push(file);
            }
        }
    }

    let added = files.iter().map(|file| format!("added {file}"));
    let not_found = missing.iter().map(|name| format!("not found: {name}"));
    Ok(Outcome {
        lines: added.chain(not_found).collect(),
        summary: match files.len() {
            0 => "nothing to add".to_string(),
            files => format!("added {}", count(files, "file")),
        },
        json: json!({ "files": files, "missing": missing }),
        found: !missing.is_empty(),
    })
}

/// The symbols and footprints that a design names but its project lacks.
fn missing_parts(project: &Path) -> Result<Vec<String>, String> {
    let project = open_project(project)
        .map_err(|error| error.to_string())?
        .project;
    let libraries = &project.libraries;
    let symbols = project.schematic.symbols.values();
    let libs = (symbols.clone().filter_map(|symbol| symbol.lib.as_ref()))
        .filter(|lib| libraries.symbol(lib).is_none());
    let footprints = (symbols.filter_map(|symbol| symbol.footprint.as_ref()))
        .chain(
            project
                .board
                .parts
                .values()
                .filter_map(|part| part.footprint.as_ref()),
        )
        .filter(|name| libraries.footprint(name).is_none());
    let names: BTreeSet<_> = libs.chain(footprints).cloned().collect();
    Ok(names.into_iter().collect())
}
