//! `nova pcb`: the board of a project.

use std::path::Path;

use nova_core::reference::natural_cmp;
use nova_core::units::{format_deg, format_mm};
use nova_core::{Area, Layer, Side, Zone};
use nova_layout::{BoardItem, Fault, Level};
use serde_json::{Value, json};

use crate::{Outcome, cell, count, open, point_json, point_text, table};

/// Lists the parts of the board, then its tracks, vias and zones.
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
    let tracks = board.tracks.values().map(|track| {
        vec![
            "track".to_string(),
            format!("{} -> {}", point_text(track.from), point_text(track.to)),
            format_mm(track.width),
            track.layer.to_string(),
            cell(track.net.as_deref()),
        ]
    });
    let vias = board.vias.values().map(|via| {
        vec![
            "via".to_string(),
            point_text(via.at),
            format!("{}/{}", format_mm(via.size), format_mm(via.drill)),
            names(&[via.from, via.to]).join(" "),
            cell(via.net.as_deref()),
        ]
    });
    let zones = board.zones.values().map(|zone| {
        let area = area_of(zone);
        vec![
            "zone".to_string(),
            format!("{} -> {}", point_text(area.from), point_text(area.to)),
            format_mm(zone.width),
            names(&zone.layers).join(" "),
            cell(zone.net.as_deref()),
        ]
    });
    let copper: Vec<_> = tracks.chain(vias).chain(zones).collect();
    let mut lines = table(&part_rows);
    lines.extend(table(&copper));
    let summary = [
        count(board.parts.len(), "part"),
        count(board.tracks.len(), "track"),
        count(board.vias.len(), "via"),
        count(board.zones.len(), "zone"),
    ]
    .join(", ");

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
                "layer": track.layer.to_string(),
                "net": track.net,
            })).collect::<Vec<_>>(),
            "vias": board.vias.iter().map(|(id, via)| json!({
                "id": id.to_string(),
                "at": point_json(via.at),
                "size": format_mm(via.size),
                "drill": format_mm(via.drill),
                "layers": names(&[via.from, via.to]),
                "net": via.net,
            })).collect::<Vec<_>>(),
            "zones": board.zones.iter().map(|(id, zone)| json!({
                "id": id.to_string(),
                "from": point_json(area_of(zone).from),
                "to": point_json(area_of(zone).to),
                "width": format_mm(zone.width),
                "layers": names(&zone.layers),
                "net": zone.net,
            })).collect::<Vec<_>>(),
        }),
        found: false,
    })
}

/// Checks the design rules.
pub(crate) fn drc(path: &Path, only_errors: bool) -> Result<Outcome, String> {
    let mut faults = nova_layout::drc(&open(path)?);
    if only_errors {
        faults.retain(|fault| fault.level() == Level::Error);
    }
    let rows: Vec<_> = (faults.iter())
        .map(|fault| {
            vec![
                level_name(fault.level()).to_string(),
                cell(fault.at.map(point_text).as_deref()),
                cell(fault.layer.map(|layer| layer.to_string()).as_deref()),
                fault.message.clone(),
            ]
        })
        .collect();
    let errors = (faults.iter())
        .filter(|fault| fault.level() == Level::Error)
        .count();
    let counts = [(errors, "error"), (faults.len() - errors, "warning")];
    let counts = counts.into_iter().filter(|(number, _)| *number > 0);
    let counts: Vec<_> = counts.map(|(number, noun)| count(number, noun)).collect();
    Ok(Outcome {
        lines: table(&rows),
        summary: match counts.is_empty() {
            true => "no problems".to_string(),
            false => counts.join(", "),
        },
        json: json!({
            "faults": faults.iter().map(fault_json).collect::<Vec<_>>(),
        }),
        found: !faults.is_empty(),
    })
}

fn fault_json(fault: &Fault) -> Value {
    let ids = fault.items.iter().filter_map(|item| match item {
        BoardItem::Outline => None,
        BoardItem::Caption(id) | BoardItem::Object(id) => Some(id.to_string()),
    });
    json!({
        "rule": fault.rule.name(),
        "level": level_name(fault.level()),
        "ids": ids.collect::<Vec<_>>(),
        "at": fault.at.map(point_json),
        "layer": fault.layer.map(|layer| layer.to_string()),
        "message": fault.message,
    })
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Error => "error",
        Level::Warning => "warning",
    }
}

/// Layers as written in the files.
fn names<'a>(layers: impl IntoIterator<Item = &'a Layer>) -> Vec<String> {
    layers.into_iter().map(Layer::to_string).collect()
}

/// The rectangle around a zone.
fn area_of(zone: &Zone) -> Area {
    Area::around(zone.contour.points()).unwrap_or_default()
}

/// A side as written in the files.
pub(crate) fn side_name(side: Side) -> &'static str {
    match side {
        Side::Top => "top",
        Side::Bottom => "bottom",
    }
}
