//! Reading `.kicad_pcb` boards and `.kicad_mod` footprints.

use std::collections::HashMap;

use nova_core::{
    Board, Contour, Corner, Footprint, Hole, Id, Ink, InkShape, Land, LandKind, LandShape, Part,
    Side, Size,
};

use super::{children, curve, effects, find, is_filled, list, number, pair, word};
use crate::import::build::board::{Footprints, add_tracks, area_of, outline, turned};
use crate::import::build::{
    BOARD_DRAWING, BOARD_TEXT, INNER_TRACK, Ids, Notes, Room, VIA, ZONE, clean, clean_number,
    length, millidegrees, point,
};
use crate::import::curves::{self, Curve, Spot, lines};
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
    let mut edges: Vec<Curve> = Vec::new();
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
                let line =
                    Curve::Open(vec![pair(node, items, "start")?, pair(node, items, "end")?]);
                add_track(node, items, &line, board, &mut ids, notes)?;
            }
            "arc" => {
                if let Some(arc) = curve(node, name, items)? {
                    add_track(node, items, &arc, board, &mut ids, notes)?;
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
                } else {
                    edges.extend(curve(node, kind, items)?);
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
    let seen = Seen {
        side: Side::Top,
        angle: 0,
    };
    Ok(footprint(name, items, seen, &mut Room::default(), notes)?)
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
    curve: &Curve,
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
    add_tracks(board, ids, curve, width, side, id_of(items));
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
    let seen = Seen { side, angle };
    let name = short_name(full_name);
    let footprint = footprint(name, items, seen, &mut footprints.room, notes)?;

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

/// Reads the drawing of a footprint as it is seen from its own side.
fn footprint(
    name: String,
    items: &[Node],
    seen: Seen,
    room: &mut Room,
    notes: &mut Notes,
) -> Result<Footprint, ParseError> {
    let (silk, courtyard) = match seen.side {
        Side::Top => ("F.SilkS", "F.CrtYd"),
        Side::Bottom => ("B.SilkS", "B.CrtYd"),
    };
    let about = find(items, "descr").and_then(|rest| word(rest.first()?));
    let mut footprint = Footprint {
        name,
        about: about.map(clean).filter(|about| !about.is_empty()),
        ..Footprint::default()
    };
    let mut around: Vec<Curve> = Vec::new();
    for node in items {
        let Some((name, items)) = list(node) else {
            continue;
        };
        if name == "pad" {
            pad(node, items, seen, &mut footprint, room, notes)?;
            continue;
        }
        let Some(kind) = name.strip_prefix("fp_") else {
            continue;
        };
        let layer = layer(items);
        if layer != Some(silk) && layer != Some(courtyard) {
            continue;
        }
        if kind == "text" {
            footprint.ink.extend(text(node, items, seen)?);
            continue;
        }
        let Some(curve) = curve(node, kind, items)? else {
            continue;
        };
        let curve = seen.curve(curve);
        if layer == Some(courtyard) {
            around.push(curve);
        } else {
            curve.add_ink(pen(items)?, is_filled(items), &mut footprint.ink);
        }
    }
    footprint.keepout = area_of(&around);
    Ok(footprint)
}

/// How a footprint is seen in the file.
#[derive(Debug, Clone, Copy)]
struct Seen {
    /// On the back everything is mirrored top to bottom.
    side: Side,
    /// How the footprint is turned. On a board the angles of pads and texts
    /// include that, their positions do not.
    angle: u32,
}

impl Seen {
    fn spot(self, (x, y): Spot) -> Spot {
        match self.side {
            Side::Top => (x, y),
            Side::Bottom => (x, -y),
        }
    }

    fn curve(self, curve: Curve) -> Curve {
        match self.side {
            Side::Top => curve,
            Side::Bottom => curve.downward(),
        }
    }

    /// The angle that a pad or a text has within the footprint.
    fn turn(self, items: &[Node]) -> Result<u32, ParseError> {
        let angle = match find(items, "at") {
            Some([_, _, angle, ..]) => millidegrees(number(angle)?),
            _ => 0,
        };
        let own = (angle + 360_000 - self.angle) % 360_000;
        Ok(match self.side {
            Side::Top => own,
            Side::Bottom => (360_000 - own) % 360_000,
        })
    }
}

/// The width of the line of a drawing, or zero if the file gives none.
fn pen(items: &[Node]) -> Result<i64, ParseError> {
    let stroke = find(items, "stroke").and_then(|stroke| find(stroke, "width"));
    match stroke.or_else(|| find(items, "width")) {
        Some([width, ..]) => Ok(length(number(width)?)),
        _ => Ok(0),
    }
}

/// Reads `(fp_text user "+" (at x y angle) (layer …) (effects …))`. The texts
/// that stand for the reference and the value belong to the part, not to its
/// footprint.
fn text(node: &Node, items: &[Node], seen: Seen) -> Result<Option<Ink>, ParseError> {
    let [kind, says, ..] = items else {
        return Ok(None);
    };
    let effects = effects(items)?;
    if word(kind) != Some("user") || effects.is_hidden {
        return Ok(None);
    }
    let at = seen.spot(pair(node, items, "at")?);
    let says = word(says).unwrap_or_default();
    let text = curves::text(says, at, effects.align, effects.size, seen.turn(items)?);
    Ok(text.map(|text| Ink {
        shape: InkShape::Text(text),
        width: length(effects.pen).max(1),
    }))
}

/// Reads `(pad "1" smd rect (at x y angle) (size w h) (drill d) (layers …))`.
/// An opening without copper adds nothing.
fn pad(
    node: &Node,
    items: &[Node],
    seen: Seen,
    footprint: &mut Footprint,
    room: &mut Room,
    notes: &mut Notes,
) -> Result<(), ParseError> {
    let mut words = items.iter().map_while(word);
    let (number_text, kind, shape) = (words.next(), words.next(), words.next());
    let number_text = clean_number(number_text.unwrap_or_default());
    let at = seen.spot(pair(node, items, "at")?);
    let turn = seen.turn(items)?;
    let drill = drill(items)?;
    if kind == Some("np_thru_hole") {
        if let Some(drill) = drill {
            let (drill, turn) = turned(drill, turn);
            footprint.holes.push(Hole {
                at: point(at),
                drill: size(drill),
                turn,
            });
        }
        return Ok(());
    }

    let layers = find(items, "layers").unwrap_or_default();
    let is_on = |layer: &str| layers.iter().any(|node| word(node) == Some(layer));
    let has_copper = (layers.iter().filter_map(word)).any(|layer| layer.ends_with(".Cu"));
    if !has_copper {
        return Ok(());
    }
    if number_text.is_empty() {
        notes.left_out(("pad", "without a number they belong to no pin"));
        return Ok(());
    }
    let (width, height) = pair(node, items, "size")?;
    if width <= 0.0 || height <= 0.0 {
        return Err(node.error("a pad must have a size"));
    }
    let drill = drill.filter(|_| kind == Some("thru_hole"));
    let (own, other) = match seen.side {
        Side::Top => ("F.Cu", "B.Cu"),
        Side::Bottom => ("B.Cu", "F.Cu"),
    };
    let is_back = is_on(other) && !is_on(own);
    let ratio = match find(items, "roundrect_rratio") {
        Some([ratio, ..]) => number(ratio)?.clamp(0.0, 0.5),
        _ => 0.25,
    };
    // An odd turn stays, and the hole turns with the land.
    let ((width, height), land_turn) = turned((width, height), turn);
    let drill = drill.map(|drill| turned(drill, turn).0);
    let mut land = Land {
        number: number_text,
        kind: match (drill, is_back) {
            (Some(_), _) => LandKind::Thru,
            (None, true) => LandKind::Back,
            (None, false) => LandKind::Smd,
        },
        shape: match shape {
            Some("circle") => LandShape::Circle,
            Some("oval") => LandShape::Oval,
            _ => LandShape::Rect,
        },
        at: point(at),
        size: size((width, height)),
        corner: match shape {
            Some("roundrect") => length(width.min(height) * ratio),
            _ => 0,
        },
        turn: land_turn,
        drill: drill.map(size),
        ..Land::default()
    };
    land.corner = land.corner.min(land.size.width.min(land.size.height) / 2);
    match shape {
        Some("trapezoid") => notes.say("pads with slanted sides became rectangles"),
        Some("custom") => {
            let options = find(items, "options").unwrap_or_default();
            let anchor = find(options, "anchor").and_then(|rest| word(rest.first()?));
            if anchor == Some("circle") {
                land.shape = LandShape::Circle;
                land.size.height = land.size.width;
            }
            let pieces = find(items, "primitives").unwrap_or_default();
            footprint.lands.push(land.clone());
            for piece in pieces {
                add_piece(piece, &land, seen, turn, &mut footprint.lands, room)?;
            }
            return Ok(());
        }
        _ => {}
    }
    footprint.lands.push(land);
    Ok(())
}

/// Adds a piece of a pad with a shape of its own, such as `(gr_poly (pts …)
/// (width w) (fill yes))`. It is a land of the same number. `turn` is that of
/// the pad, with which its pieces turn.
fn add_piece(
    node: &Node,
    land: &Land,
    seen: Seen,
    turn: u32,
    lands: &mut Vec<Land>,
    room: &mut Room,
) -> Result<(), ParseError> {
    let Some((name, items)) = list(node) else {
        return Ok(());
    };
    let kind = name.strip_prefix("gr_").unwrap_or_default();
    let Some(curve) = curve(node, kind, items)? else {
        return Ok(());
    };
    let curve = seen.curve(curve);
    // Before KiCad 6 every polygon was filled.
    let is_filled = is_filled(items) || (kind == "poly" && find(items, "fill").is_none());
    let inside = curve.contour().filter(|_| is_filled);
    let pen = pen(items)?;
    let line = lines(&curve.points())
        .filter(|_| pen > 0)
        .map(|(from, to)| Contour::stroke(from, to, pen))
        .collect::<Vec<_>>();
    // A piece has no hole, so around one it is there on each side.
    let kinds: &[LandKind] = match land.kind {
        LandKind::Thru => &[LandKind::Smd, LandKind::Back],
        LandKind::Smd => &[LandKind::Smd],
        LandKind::Back => &[LandKind::Back],
    };
    for outline in inside.into_iter().chain(line) {
        let corners = outline.corners.len() * size_of::<Corner>();
        let size = size_of::<Land>() + land.number.len() + corners;
        (room.take(kinds.len(), size)).map_err(|why| node.error(why))?;
        lands.extend(kinds.iter().map(|&kind| Land {
            number: land.number.clone(),
            kind,
            shape: LandShape::Polygon,
            at: land.at,
            size: Size::default(),
            outline: outline.clone(),
            turn,
            ..Land::default()
        }));
    }
    Ok(())
}

fn size((width, height): (f64, f64)) -> Size {
    Size {
        width: length(width).max(1),
        height: length(height).max(1),
    }
}

/// Reads `(drill 0.8)` or `(drill oval 0.8 1.6)`.
fn drill(items: &[Node]) -> Result<Option<(f64, f64)>, ParseError> {
    let sizes = find(items, "drill").unwrap_or_default().iter();
    let mut sizes = sizes.filter(|node| list(node).is_none() && word(node) != Some("oval"));
    let Some(width) = sizes.next().map(number).transpose()? else {
        return Ok(None);
    };
    let height = sizes.next().map(number).transpose()?.unwrap_or(width);
    Ok((width > 0.0 && height > 0.0).then_some((width, height)))
}
