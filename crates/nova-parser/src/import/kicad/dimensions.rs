//! Reading the dimensions of KiCad boards.

use nova_core::{Dimension, Ink, InkShape, Measure, Plane, Point, Text};

use super::footprints::angle;
use super::texts::{effects, text};
use super::{children, find, number, points, word};
use crate::import::build::{length, point};
use crate::import::curves::lines;
use crate::parser::sexpr::{Node, ParseError};

/// What becomes of a dimension.
pub(super) enum Measured {
    /// One that Nova has as well.
    Dimension(Dimension),
    /// Only what it looks like.
    Drawn(Vec<Ink>),
}

/// Reads `(dimension (type aligned) (pts (xy x y) (xy x y)) (height h)
/// (gr_text …) (format …) (style …))` on a plane, or one from before KiCad 6.
pub(super) fn read(node: &Node, items: &[Node], plane: Plane) -> Result<Measured, ParseError> {
    let (mut size, mut pen, mut says): (_, _, Option<Text>) = (1.0, 0.15, None);
    if let Some((node, items)) = children(items, "gr_text").next() {
        let effects = effects(items)?;
        (size, pen) = (effects.size, effects.pen);
        says = text(node, items, angle(items)?)?.map(|text| match effects.is_mirrored {
            true => text.turned(180_000, false),
            false => text,
        });
    }
    let says = says.map(|text| Ink {
        shape: InkShape::Text(text),
        width: length(pen).max(1),
    });
    let one = |items: &[Node], name| {
        let first = find(items, name).and_then(<[Node]>::first);
        first.map(number).transpose()
    };
    let style = find(items, "style").unwrap_or_default();
    let width = match one(style, "thickness")? {
        Some(width) => width,
        None => one(items, "width")?.unwrap_or(0.15),
    };
    let width = length(width).max(1);
    let drawn = |ends: Vec<Point>| {
        let lines: Vec<Ink> = lines(&ends)
            .map(|(from, to)| Ink {
                shape: InkShape::Line { from, to },
                width,
            })
            .collect();
        lines
    };

    let Some(kind) = find(items, "type").and_then(|rest| word(rest.first()?)) else {
        // An old one has each of its lines by itself.
        let mut inks = Vec::new();
        for (name, items) in items.iter().filter_map(super::list) {
            if name != "gr_text" && find(items, "pts").is_some() {
                let ends = points(node, items)?.into_iter().map(point);
                inks.extend(drawn(ends.collect()));
            }
        }
        inks.extend(says);
        return Ok(Measured::Drawn(inks));
    };
    let ends: Vec<_> = points(node, items)?.into_iter().map(point).collect();
    let [from, to, ..] = ends[..] else {
        return Err(node.error("a dimension needs two points"));
    };
    let height = one(items, "height")?.unwrap_or_default();
    let (measure, away) = match kind {
        "aligned" => (Measure::Direct, height),
        "orthogonal" => {
            let is_upright = one(items, "orientation")? == Some(1.0);
            let level = if is_upright {
                Measure::Upright
            } else {
                Measure::Level
            };
            (level, height)
        }
        "radial" => {
            let beyond = one(items, "leader_length")?;
            (Measure::Radius, beyond.unwrap_or_default().max(0.0))
        }
        "center" => {
            let (x, y) = (to.x - from.x, to.y - from.y);
            let spot = |x: i64, y: i64| Point {
                x: from.x + x,
                y: from.y + y,
            };
            let mut inks = drawn(vec![spot(-x, -y), to]);
            inks.extend(drawn(vec![spot(y, -x), spot(-y, x)]));
            return Ok(Measured::Drawn(inks));
        }
        _ => {
            let mut inks = drawn(ends);
            inks.extend(says);
            return Ok(Measured::Drawn(inks));
        }
    };
    let dimension = Dimension {
        plane,
        measure,
        from,
        to,
        away: length(away),
        size: length(size).max(1),
        width,
    };
    let format = find(items, "format").unwrap_or_default();
    let is_own = find(format, "override_value").is_some();
    if !is_own && !matches!(plane, Plane::Copper(_)) {
        return Ok(Measured::Dimension(dimension));
    }
    let mut inks = dimension.inks();
    if is_own {
        inks.retain(|ink| !matches!(ink.shape, InkShape::Text(_)));
        inks.extend(says);
    }
    Ok(Measured::Drawn(inks))
}
