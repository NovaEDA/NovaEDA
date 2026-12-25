//! `nova lib model`: linking footprints to the 3D models of their parts.

use std::path::Path;

use nova_core::Footprint;
use nova_parser::parser::project::{Library, load_libraries};
use nova_parser::parser::solid::link_solid;
use serde_json::json;

use crate::output::{cell, table};
use crate::{Outcome, count};

/// Says which model each footprint of a file has, or only the one called
/// `name`. A model that is not there is a finding.
pub(crate) fn show(file: &Path, name: Option<&str>) -> Result<Outcome, String> {
    let footprints = chosen(file, footprints_of(file)?, name)?;
    let folder = file.parent().unwrap_or(Path::new(""));
    let models: Vec<(String, Option<String>, bool)> = (footprints.into_iter())
        .map(|Footprint { name, solid, .. }| {
            let is_there = (solid.as_ref()).is_some_and(|solid| folder.join(solid).is_file());
            (name, solid, is_there)
        })
        .collect();
    let rows: Vec<_> = (models.iter())
        .map(|(name, solid, is_there)| {
            let is_missing = solid.is_some() && !is_there;
            let state = if is_missing { "not there" } else { "" };
            vec![name.clone(), cell(solid.as_deref()), state.to_string()]
        })
        .collect();
    let linked = models.iter().filter(|(_, solid, _)| solid.is_some());
    let linked = linked.count();
    let missing = linked - models.iter().filter(|(.., is_there)| *is_there).count();
    let mut summary = format!(
        "{}, {linked} with a 3D model",
        count(models.len(), "footprint")
    );
    if missing > 0 {
        summary += &format!(", {missing} not there");
    }
    let models = models
        .iter()
        .map(|(name, solid, is_there)| json!({ "name": name, "model": solid, "exists": is_there }));
    Ok(Outcome {
        lines: table(&rows),
        summary,
        json: json!({ "file": file.display().to_string(), "models": models.collect::<Vec<_>>() }),
        found: missing > 0,
    })
}

/// Links a footprint of a file to a model, or to none. The footprint has to be
/// named if there are several.
pub(crate) fn link(
    file: &Path,
    name: Option<&str>,
    model: Option<&Path>,
) -> Result<Outcome, String> {
    let shown = file.display();
    let footprints = chosen(file, footprints_of(file)?, name)?;
    let [Footprint { name, .. }] = &footprints[..] else {
        let names: Vec<_> = footprints.iter().map(|one| &*one.name).collect();
        return Err(format!(
            "{shown}: has several footprints, so say which one with --name: {}",
            names.join(", ")
        ));
    };
    let library = link_solid(file, name, model)?;
    let linked = in_library(library).into_iter();
    let solid = linked
        .filter(|one| one.name == *name)
        .find_map(|one| one.solid);
    let summary = match (&solid, model) {
        (Some(solid), Some(_)) => format!("linked {name} to {solid}"),
        (Some(solid), None) => {
            format!("{name} has no link, and uses {solid} beside the file")
        }
        (None, _) => format!("{name} has no 3D model"),
    };
    Ok(Outcome {
        lines: Vec::new(),
        summary,
        json: json!({ "file": shown.to_string(), "name": name, "model": solid }),
        found: false,
    })
}

fn footprints_of(file: &Path) -> Result<Vec<Footprint>, String> {
    if !file.is_file() {
        return Err(format!("{}: this is not a file", file.display()));
    }
    let files = load_libraries(file).map_err(|error| error.to_string())?;
    let all = files.into_iter().map(|file| in_library(file.library));
    Ok(all.flatten().collect())
}

fn in_library(library: Library) -> Vec<Footprint> {
    match library {
        Library::Symbols(_) => Vec::new(),
        Library::Footprint(footprint) => vec![footprint],
        Library::Modules(modules) => {
            let footprints = modules.into_iter().map(|module| module.footprint);
            footprints.collect()
        }
    }
}

/// The footprint of this name, or all without a name.
fn chosen(
    file: &Path,
    mut footprints: Vec<Footprint>,
    name: Option<&str>,
) -> Result<Vec<Footprint>, String> {
    footprints.retain(|footprint| name.is_none_or(|name| footprint.name == name));
    match (footprints.is_empty(), name) {
        (false, _) => Ok(footprints),
        (true, Some(name)) => {
            let file = file.display();
            Err(format!("{file}: there is no footprint {name:?}"))
        }
        (true, None) => Err(format!("{}: there is no footprint in it", file.display())),
    }
}
