//! `nova export step`: the board as a solid body for other programs.

use std::time::SystemTime;

use nova_core::left_out_parts;
use nova_layout::{StepOptions, board_step};
use nova_parser::parser::project::load_libraries;
use nova_parser::parser::solid::{footprint_folders, read_step_solids, solid_files};
use serde_json::json;

use super::{open_in, write_new_output};
use crate::args::StepExport;
use crate::{Outcome, count};

/// Writes the board with the models of its parts as a STEP file.
pub(crate) fn step(asked: &StepExport) -> Result<Outcome, String> {
    let project = open_in(&asked.path, asked.variant.as_deref())?;
    let libraries = load_libraries(&asked.path).map_err(|error| error.to_string())?;
    let folders = footprint_folders(&libraries);
    let left_out = left_out_parts(&project);
    let parts = project.board.parts.iter();
    let parts = parts.filter(|(id, _)| !left_out.contains(id));
    let names = parts.filter_map(|(_, part)| part.footprint.as_deref());
    let files = solid_files(&project.libraries, names, |name| folders.get(name).copied());
    let solids = read_step_solids(files);
    let options = StepOptions {
        is_centered: asked.centered,
        with_boxes: asked.boxes,
    };
    let model_of = |name: &str| solids.numbers.get(name).copied();
    let now = SystemTime::now();
    let made = board_step(&project, &left_out, options, now, &solids.files, model_of)?;
    write_new_output(&asked.output, &made.text)?;
    let shown = asked.output.display();
    let notes: Vec<_> = solids.problems.iter().chain(&made.notes).collect();
    Ok(Outcome {
        lines: notes.iter().map(ToString::to_string).collect(),
        summary: format!("wrote {shown}: {}", count(made.parts, "part")),
        json: json!({ "file": shown.to_string(), "parts": made.parts, "notes": notes }),
        found: false,
    })
}
