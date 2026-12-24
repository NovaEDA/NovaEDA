//! Reading `.kicad_pcb` boards and `.kicad_mod` footprints.

use std::collections::HashMap;

use nova_core::{Board, Footprint, Id, Land, LandKind, LandShape, Part, Side, Size};

use super::{children, find, list, number, outlines, pair, word};
use crate::import::build::board::{Footprints, add_ink, add_tracks, area_around, outline, turned};
use crate::import::build::{
    BOARD_DRAWING, BOARD_TEXT, HOLE, INNER_TRACK, Ids, Notes, PADS_ON_BOTH_SIDES, VIA, ZONE, clean,
    clean_number, length, millidegrees, point,
};
use crate::import::curves::Spot;
use crate::parser::sexpr::{self, FileError, Node, ParseError};

/// The name of a footprint without that of its library.
pub(super) fn short_name(full_name: &str) -> String {
    let name = full_name
        .split_once(':')
        .map_or(full_name, |(_, name)| name);
    clean(name).replace('/', "_")
}

/// Reads a board. Returns its parts with the paths of the symbols they stand
/// for, such as `/<sheet>/<symbol>`.
pub(super) fn read(
    text: &str,
    board: &mut Board,
    footprints: &mut Footprints,
    notes: &mut Notes,
) -> Result<HashMap<Id, String>, FileError> {
    let root = sexpr::parse(text)?;
    let Some(("kicad_pcb", items)) = list(&root) else {
        return Err(root.error("this is not a KiCad board").into());
    };
    let mut ids = Ids::default();
    let mut paths = HashMap::new();
    let mut edges: Vec<Vec<Spot>> = Vec::new();
    for node in items {
        let Some((name, items)) = list(node) else {
            continue;
        };
        match name {
            "footprint" | "module" => {
                let (part, path) = placed(node, items, footprints, notes)?;
                let id = ids.take(id_of(items));
                paths.extend(path.map(|path| (id, path)));
                board.parts.insert(id, part);
            }
            "segment" => {
                let ends = vec![pair(node, items, "start")?, pair(node, items, "end")?];
                add_track(node, items, ends, board, &mut ids, notes)?;
            }
            "arc" => {
                if let Some(ends) = outlines(node, name, items)? {
                    add_track(node, items, ends, board, &mut ids, notes)?;
                }
            }
            "via" => notes.left_out(VIA),
            "zone" => notes.left_out(ZONE),
            "gr_text" | "gr_text_box" | "table" => {
                notes.left_out(BOARD_TEXT);
            }
            "dimension" | "image" => {
                notes.left_out(("picture or dimension", "a Nova board has none"));
            }
            _ => {
                let Some(kind) = name.strip_prefix("gr_") else {
                    continue;
                };
                if layer(items) != Some("Edge.Cuts") {
                    notes.left_out(BOARD_DRAWING);
                } else if let Some(spots) = outlines(node, kind, items)? {
                    edges.push(spots);
                }
            }
        }
    }
    board.outline = outline(&edges, notes);
    Ok(paths)
}

/// Reads the footprint `name` from the text of a `.kicad_mod` file.
pub(super) fn read_footprint(
    text: &str,
    name: String,
    notes: &mut Notes,
) -> Result<Footprint, FileError> {
    let root = sexpr::parse(text)?;
    let Some(("footprint" | "module", items)) = list(&root) else {
        return Err(root.error("this is not a KiCad footprint").into());
    };
    Ok(footprint(name, items, Side::Top, 0, notes)?)
}

/// The ID of a thing, which had another name before KiCad 8.
pub(super) fn id_of<'b>(items: &'b [Node]) -> Option<&'b str> {
    find(items, "uuid")
        .or_else(|| find(items, "tstamp"))
        .and_then(|rest| word(rest.first()?))
}

fn layer<'b>(items: &'b [Node]) -> Option<&'b str> {
    find(items, "layer").and_then(|rest| word(rest.first()?))
}

fn add_track(
    node: &Node,
    items: &[Node],
    spots: Vec<Spot>,
    board: &mut Board,
    ids: &mut Ids,
    notes: &mut Notes,
) -> Result<(), ParseError> {
    let side = match layer(items) {
        Some("F.Cu") => Side::Top,
        Some("B.Cu") => Side::Bottom,
        _ => {
            notes.left_out(INNER_TRACK);
            return Ok(());
        }
    };
    let width = match find(items, "width") {
        Some([width, ..]) => length(number(width)?),
        _ => return Err(node.error("a track needs `width`")),
    };
    if width <= 0 {
        return Err(node.error("a track must have a width"));
    }
    add_tracks(board, ids, &spots, width, side, id_of(items));
    Ok(())
}

/// Reads a footprint that is on a board, and the path of its symbol.
fn placed(
    node: &Node,
    items: &[Node],
    footprints: &mut Footprints,
    notes: &mut Notes,
) -> Result<(Part, Option<String>), ParseError> {
    let full_name = items.first().and_then(word).unwrap_or_default();
    let side = match layer(items) {
        Some("B.Cu") => Side::Bottom,
        _ => Side::Top,
    };
    let at = pair(node, items, "at")?;
    let angle = match find(items, "at") {
        Some([_, _, angle, ..]) => millidegrees(number(angle)?),
        _ => 0,
    };
    let footprint = footprint(short_name(full_name), items, side, angle, notes)?;

    let property = children(items, "property").find_map(|(_, rest)| match rest {
        [name, value, ..] if word(name) == Some("Reference") => word(value),
        _ => None,
    });
    // Before KiCad 8 the reference was a text of the drawing.
    let text = || {
        children(items, "fp_text").find_map(|(_, rest)| match rest {
            [name, value, ..] if word(name) == Some("reference") => word(value),
            _ => None,
        })
    };
    let part = Part {
        symbol: None,
        footprint: Some(footprints.add(full_name, footprint)),
        reference: clean(property.or_else(text).unwrap_or_default()),
        at: point(at),
        // On the back KiCad mirrors top to bottom and Nova left to right,
        // which is half a turn apart.
        turn: match side {
            Side::Top => angle,
            Side::Bottom => (angle + 180_000) % 360_000,
        },
        side,
    };
    let path = find(items, "path").and_then(|rest| word(rest.first()?));
    Ok((part, path.map(str::to_string)))
}

/// Reads the drawing of a footprint as it is seen from its own side. On a
/// board the angles of the pads include that of the footprint, `angle`.
fn footprint(
    name: String,
    items: &[Node],
    side: Side,
    angle: u32,
    notes: &mut Notes,
) -> Result<Footprint, ParseError> {
    // On the back everything is mirrored top to bottom.
    let own = |(x, y): Spot| match side {
        Side::Top => (x, y),
        Side::Bottom => (x, -y),
    };
    let (silk, courtyard) = match side {
        Side::Top => ("F.SilkS", "F.CrtYd"),
        Side::Bottom => ("B.SilkS", "B.CrtYd"),
    };
    let about = find(items, "descr").and_then(|rest| word(rest.first()?));
    let mut footprint = Footprint {
        name,
        about: about.map(clean).filter(|about| !about.is_empty()),
        lands: Vec::new(),
        ink: Vec::new(),
        keepout: None,
        solid: None,
    };
    let mut around: Vec<Spot> = Vec::new();
    for node in items {
        let Some((name, items)) = list(node) else {
            continue;
        };
        if name == "pad" {
            footprint
                .lands
                .extend(land(node, items, side, angle, notes)?);
            continue;
        }
        let Some(kind) = name.strip_prefix("fp_") else {
            continue;
        };
        let layer = layer(items);
        if layer != Some(silk) && layer != Some(courtyard) {
            continue;
        }
        let Some(spots) = outlines(node, kind, items)? else {
            continue;
        };
        if layer == Some(courtyard) {
            around.extend(spots.into_iter().map(own));
            continue;
        }
        let stroke = find(items, "stroke").and_then(|stroke| find(stroke, "width"));
        let width = match stroke.or_else(|| find(items, "width")) {
            Some([width, ..]) => length(number(width)?),
            _ => 0,
        };
        let spots: Vec<Spot> = spots.into_iter().map(own).collect();
        add_ink(&mut footprint.ink, &spots, width);
    }
    footprint.keepout = area_around(&around);
    Ok(footprint)
}

/// Reads `(pad "1" smd rect (at x y angle) (size w h) (drill d) (layers …))`.
/// Openings without copper and holes that no pin is in give `None`.
fn land(
    node: &Node,
    items: &[Node],
    side: Side,
    angle: u32,
    notes: &mut Notes,
) -> Result<Option<Land>, ParseError> {
    let mut words = items.iter().map_while(word);
    let (number_text, kind, shape) = (words.next(), words.next(), words.next());
    let number_text = clean_number(number_text.unwrap_or_default());

    let layers = find(items, "layers").unwrap_or_default();
    let is_on = |layer: &str| layers.iter().any(|node| word(node) == Some(layer));
    let has_copper = layers
        .iter()
        .filter_map(word)
        .any(|layer| layer.ends_with(".Cu"));
    if kind == Some("np_thru_hole") {
        notes.left_out(HOLE);
        return Ok(None);
    }
    if !has_copper {
        return Ok(None);
    }
    if number_text.is_empty() {
        notes.left_out(("pad", "without a number they belong to no pin"));
        return Ok(None);
    }

    let (x, y) = pair(node, items, "at")?;
    let (width, height) = pair(node, items, "size")?;
    if width <= 0.0 || height <= 0.0 {
        return Err(node.error("a pad must have a size"));
    }
    let own_angle = match find(items, "at") {
        Some([_, _, angle, ..]) => millidegrees(number(angle)?),
        _ => 0,
    };
    let size = turned((width, height), own_angle + 360_000 - angle, notes);
    let drill = match kind {
        Some("thru_hole") => {
            // `(drill 0.8)` or `(drill oval 0.8 1.6)`, of which the smaller
            // one is taken.
            let sizes = (find(items, "drill").unwrap_or_default().iter())
                .filter(|node| list(node).is_none())
                .filter_map(|node| number(node).ok());
            let drill = sizes.fold(f64::INFINITY, f64::min);
            let drill = if drill.is_finite() { drill } else { 0.0 };
            Some(length(drill)).filter(|drill| *drill > 0)
        }
        _ => None,
    };
    let other_side = match side {
        Side::Top => "B.Cu",
        Side::Bottom => "F.Cu",
    };
    if drill.is_none() && is_on(other_side) {
        notes.say(PADS_ON_BOTH_SIDES);
    }
    if shape == Some("custom") {
        notes.say("pads with a shape of their own became rectangles");
    }
    Ok(Some(Land {
        number: number_text,
        kind: match drill {
            Some(_) => LandKind::Thru,
            None => LandKind::Smd,
        },
        shape: match shape {
            Some("circle") => LandShape::Circle,
            Some("oval") => LandShape::Oval,
            _ => LandShape::Rect,
        },
        at: point(match side {
            Side::Top => (x, y),
            Side::Bottom => (x, -y),
        }),
        size: Size {
            width: length(size.0).max(1),
            height: length(size.1).max(1),
        },
        drill,
    }))
}
