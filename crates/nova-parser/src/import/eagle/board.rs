//! Reading `.brd` boards.

use nova_core::{Board, Part, Side};

use super::library::{Libraries, downward};
use super::{Wrong, Xml, children, members, number, outline, rotation, spot, text};
use crate::import::build::board::{self, Footprints, add_tracks};
use crate::import::build::schematic::upward_point;
use crate::import::build::{
    BOARD_DRAWING, BOARD_TEXT, HOLE, INNER_TRACK, Ids, NOT_FITTED, Notes, VIA, ZONE, clean, length,
};
use crate::import::curves::Spot;

pub(super) fn read(
    node: Xml,
    board: &mut Board,
    footprints: &mut Footprints,
    notes: &mut Notes,
) -> Result<(), Wrong> {
    let libraries = Libraries::new(node);
    let mut ids = Ids::default();

    let mut edges: Vec<Vec<Spot>> = Vec::new();
    for node in children(node, "plain").flat_map(|plain| plain.children()) {
        match node.tag_name().name() {
            "" => {}
            "text" => notes.left_out(BOARD_TEXT),
            "hole" => notes.left_out(HOLE),
            _ if node.attribute("layer") == Some("20") => {
                edges.extend(outline(node)?.map(downward));
            }
            _ => notes.left_out(BOARD_DRAWING),
        }
    }
    board.outline = board::outline(&edges, notes);

    for node in members(node, "elements", "element") {
        let rotation = rotation(node)?;
        let package = text(node, "package")?;
        let part = Part {
            symbol: None,
            footprint: Some(libraries.footprint(node, package, footprints, notes)?),
            reference: clean(text(node, "name")?),
            at: upward_point(spot(node, "x", "y")?),
            turn: rotation.after_mirror(),
            side: match rotation.mirror {
                true => Side::Bottom,
                false => Side::Top,
            },
        };
        if node.attribute("populate") == Some("no") {
            notes.say(NOT_FITTED);
        }
        board.parts.insert(ids.take(None), part);
    }

    for node in members(node, "signals", "signal").flat_map(|signal| signal.children()) {
        match node.tag_name().name() {
            "wire" => {
                let side = match text(node, "layer")? {
                    "1" => Side::Top,
                    "16" => Side::Bottom,
                    // A line to something that is not connected yet.
                    "19" => continue,
                    _ => {
                        notes.left_out(INNER_TRACK);
                        continue;
                    }
                };
                let width = length(number(node, "width")?);
                if width <= 0 {
                    return Err(Wrong::new(node, "a track must have a width"));
                }
                let spots = outline(node)?.map(downward).unwrap_or_default();
                add_tracks(board, &mut ids, &spots, width, side, None);
            }
            "via" => notes.left_out(VIA),
            "polygon" => notes.left_out(ZONE),
            _ => {}
        }
    }
    Ok(())
}
