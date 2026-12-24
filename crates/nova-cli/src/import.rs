//! `nova import`: taking over designs of other programs.

use std::path::Path;

use nova_core::whole;
use nova_parser::import::{import_design, save_design};
use serde_json::json;

use crate::new::{add_default_symbols, free_folder, set_up_git};
use crate::{Outcome, count};

/// Makes a new project of the design `file` belongs to. It is named after the
/// design unless there is a `name`.
pub(crate) fn run(file: &Path, name: Option<&str>, with_git: bool) -> Result<Outcome, String> {
    let design = import_design(file).map_err(|error| error.to_string())?;
    let name = name.unwrap_or(&design.project.name);
    let folder =
        free_folder(name).map_err(|error| format!("{error}; choose another name with --name"))?;
    save_design(folder, name, &design.project).map_err(|error| error.to_string())?;
    add_default_symbols(folder)?;
    let git = with_git && set_up_git(folder);

    let schematic = whole(&design.project.schematic).schematic;
    let board = &design.project.board;
    let sheets = schematic.sheets.len();
    let symbols = schematic.symbols.len();
    let wires = schematic.wires.len();
    let (parts, tracks) = (board.parts.len(), board.tracks.len());
    Ok(Outcome {
        summary: format!(
            "created {name}: {}, {}, {}, {}, {}",
            count(sheets, "sheet"),
            count(symbols, "symbol"),
            count(wires, "wire"),
            count(parts, "part"),
            count(tracks, "track"),
        ),
        json: json!({
            "name": name,
            "folder": folder,
            "git": git,
            "sheets": sheets,
            "symbols": symbols,
            "wires": wires,
            "parts": parts,
            "tracks": tracks,
            "notes": design.notes,
        }),
        lines: design.notes,
        found: false,
    })
}
