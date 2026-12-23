//! `nova pcb`: the board of a project.

use std::path::Path;

use nova_core::Side;
use nova_core::reference::natural_cmp;
use nova_core::units::{format_deg, format_mm};
use serde_json::json;

use crate::{Outcome, cell, count, open, point_json, point_text, table};

/// Lists the parts of the board, then its tracks.
pub(crate) fn list(path: &Path) -> Result<Outcome, String> {
    let board = open(path)?.board;
    let mut parts: Vec<_> = board.parts.iter().collect();
    parts.sort_by(|(_, a), (_, b)| natural_cmp(&a.reference, &b.reference));

    let part_rows: Vec<_> = (parts.iter())
        .map(|(_, part)| {
            vec![
                cell(Some(&part.reference)),
                cell(part.footprint.as_deref()),
                side_name(part.side).to_string(),
                point_text(part.at),
                format_deg(part.turn),
            ]
        })
        .collect();
    let track_rows: Vec<_> = (board.tracks.values())
        .map(|track| {
            vec![
                "track".to_string(),
                format!("{} -> {}", point_text(track.from), point_text(track.to)),
                format_mm(track.width),
                side_name(track.side).to_string(),
            ]
        })
        .collect();
    let mut lines = table(&part_rows);
    lines.extend(table(&track_rows));
    let summary = format!(
        "{}, {}",
        count(part_rows.len(), "part"),
        count(track_rows.len(), "track")
    );

    Ok(Outcome {
        lines,
        summary,
        json: json!({
            "parts": parts.iter().map(|(id, part)| json!({
                "id": id.to_string(),
                "reference": part.reference,
                "footprint": part.footprint,
                "symbol": part.symbol.map(|id| id.to_string()),
                "side": side_name(part.side),
                "at": point_json(part.at),
                "turn": format_deg(part.turn),
            })).collect::<Vec<_>>(),
            "tracks": board.tracks.iter().map(|(id, track)| json!({
                "id": id.to_string(),
                "from": point_json(track.from),
                "to": point_json(track.to),
                "width": format_mm(track.width),
                "side": side_name(track.side),
            })).collect::<Vec<_>>(),
        }),
        found: false,
    })
}

/// A side as written in the files.
pub(crate) fn side_name(side: Side) -> &'static str {
    match side {
        Side::Top => "top",
        Side::Bottom => "bottom",
    }
}
