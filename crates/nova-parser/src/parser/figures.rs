//! Reading and writing the figures that the files have in common: lines, arcs,
//! circles, polygons and texts.
//!
//! ```text
//! :points 0mm 0mm 4mm 0mm over 5mm 1mm 4mm 2mm 0mm 2mm
//! ```
//!
//! The corners of a polygon follow one another. `over` before a corner makes
//! the way to it an arc over the point that is given first.

use nova_core::{Align, Contour, Corner, Ink, InkShape, Size, Text};

use super::sexpr::{Form, Keyword, Node, ParseError, keywords};
use crate::utils::units::Point;

keywords! {
    Align {
        Left => "left",
        Middle => "middle",
        Right => "right",
    }
}

/// What kind of ink an entry is. A line has no word.
#[derive(Debug, Clone, Copy)]
enum InkKind {
    Arc,
    Circle,
    Polygon,
    Text,
}

/// The word before the point that an arc leads over.
const OVER: &str = "over";

/// Takes `:points` with the corners of a closed line, or `:from` and `:to` with
/// those of a rectangle.
pub(super) fn contour(form: &mut Form) -> Result<Contour, ParseError> {
    match polygon(form)? {
        Some(contour) => Ok(contour),
        None => Ok(Contour::rectangle(form.point(":from")?, form.point(":to")?)),
    }
}

/// Takes `:points`, if it is there.
pub(super) fn polygon(form: &mut Form) -> Result<Option<Contour>, ParseError> {
    let Some((label, mut values)) = form.values(":points") else {
        return Ok(None);
    };
    let point = |values: &mut &[Node]| match values {
        [x, y, rest @ ..] => {
            let point = Point {
                x: x.as_length()?,
                y: y.as_length()?,
            };
            *values = rest;
            Ok(point)
        }
        [x] => Err(x.error("a point needs `y` after `x`")),
        [] => Err(label.error("a point is missing")),
    };
    let mut corners: Vec<Corner> = Vec::new();
    while let Some(first) = values.first() {
        if first.as_atom().is_ok_and(|word| word == OVER) {
            let Some(last) = corners.last_mut() else {
                return Err(first.error("an arc needs a corner to start from"));
            };
            values = &values[1..];
            last.over = Some(point(&mut values)?);
            // The arc from the last corner leads back to the first one.
            if values.is_empty() {
                break;
            }
        }
        let at = point(&mut values)?;
        corners.push(Corner { at, over: None });
    }
    let is_round = corners.iter().any(|corner| corner.over.is_some());
    if corners.len() < if is_round { 2 } else { 3 } {
        return Err(label.error("the line encloses nothing"));
    }
    Ok(Some(Contour { corners }))
}

/// `:from x y :to x y` for a rectangle, or else `:points …`.
pub(super) fn contour_parts(contour: &Contour) -> Vec<Node<'static>> {
    match contour.as_rectangle() {
        Some(area) => ends(area.from, area.to),
        None => polygon_parts(contour),
    }
}

/// `:points x y x y …`
pub(super) fn polygon_parts(contour: &Contour) -> Vec<Node<'static>> {
    let pair = |point: Point| [Node::length(point.x), Node::length(point.y)];
    let mut parts = vec![Node::atom(":points")];
    for corner in &contour.corners {
        parts.extend(pair(corner.at));
        if let Some(over) = corner.over {
            parts.push(Node::atom(OVER));
            parts.extend(pair(over));
        }
    }
    parts
}

/// `:from x y :to x y`
pub(super) fn ends(from: Point, to: Point) -> Vec<Node<'static>> {
    [Node::point(":from", from), Node::point(":to", to)].concat()
}

/// `:from x y :over x y :to x y`
pub(super) fn arc_parts(from: Point, over: Point, to: Point) -> Vec<Node<'static>> {
    let points = [(":from", from), (":over", over), (":to", to)];
    (points.into_iter())
        .flat_map(|(label, point)| Node::point(label, point))
        .collect()
}

/// `:at x y :radius r`, and `:filled` if it is.
pub(super) fn circle_parts(at: Point, radius: i64, filled: bool) -> Vec<Node<'static>> {
    let mut parts = Node::point(":at", at).to_vec();
    parts.extend([Node::atom(":radius"), Node::length(radius)]);
    parts.extend(filled.then(|| Node::atom(FILLED)));
    parts
}

const FILLED: &str = ":filled";

/// Takes `:filled`, if it is there.
pub(super) fn filled(form: &mut Form) -> Result<bool, ParseError> {
    Ok(form.optional::<0>(FILLED)?.is_some())
}

/// Takes a label with a length of more than zero.
pub(super) fn positive(form: &mut Form, label: &str) -> Result<i64, ParseError> {
    let [node] = form.required(label)?;
    node.as_positive_length()
}

/// Takes `:turn`, which is zero if it is not there.
pub(super) fn turn(form: &mut Form) -> Result<u32, ParseError> {
    let turn = form.optional::<1>(":turn")?;
    turn.map_or(Ok(0), |[node]| node.as_angle())
}

/// `:turn 90deg`, unless it is zero.
pub(super) fn turn_parts(turn: u32) -> Vec<Node<'static>> {
    match turn {
        0 => Vec::new(),
        _ => vec![Node::atom(":turn"), Node::angle(turn)],
    }
}

/// Takes `:drill` with the width of a hole, or the width and height of a slot.
pub(super) fn drill(form: &mut Form) -> Result<Option<Size>, ParseError> {
    let Some((label, values)) = form.values(":drill") else {
        return Ok(None);
    };
    let (width, height) = match values {
        [size] => (size, size),
        [width, height] => (width, height),
        _ => return Err(label.error("`:drill` takes one or two lengths")),
    };
    Ok(Some(Size {
        width: width.as_positive_length()?,
        height: height.as_positive_length()?,
    }))
}

/// `:drill width`, and the height of a slot.
pub(super) fn drill_parts(drill: Size) -> Vec<Node<'static>> {
    let mut parts = vec![Node::atom(":drill"), Node::length(drill.width)];
    parts.extend((drill.height != drill.width).then(|| Node::length(drill.height)));
    parts
}

/// Takes everything about a text but what it says.
pub(super) fn text(form: &mut Form, text: String) -> Result<Text, ParseError> {
    Ok(Text {
        text,
        at: form.point(":at")?,
        size: positive(form, ":size")?,
        turn: turn(form)?,
        align: match form.has(":align") {
            true => form.word(":align")?,
            false => Align::default(),
        },
    })
}

/// `:at x y :size h`, and how it is turned and aligned.
pub(super) fn text_parts(text: &Text) -> Vec<Node<'static>> {
    let mut parts = Node::point(":at", text.at).to_vec();
    parts.extend([Node::atom(":size"), Node::length(text.size)]);
    parts.extend(turn_parts(text.turn));
    if text.align != Align::default() {
        parts.extend([Node::atom(":align"), Node::atom(text.align.as_str())]);
    }
    parts
}

/// Reads what a pen draws, such as `:from x y :to x y :width w`.
pub(super) fn ink(form: &mut Form) -> Result<Ink, ParseError> {
    let shape = ink_shape(form)?;
    let [node] = form.required(":width")?;
    let width = match node.as_length()? {
        0 if shape.is_filled() => 0,
        _ => node.as_positive_length()?,
    };
    Ok(Ink { shape, width })
}

/// Reads what [`ink`] does where the width may be left out, which is then 0.
pub(super) fn plain_ink(form: &mut Form) -> Result<Ink, ParseError> {
    let shape = ink_shape(form)?;
    let width = match form.optional::<1>(":width")? {
        Some([node]) => node.as_positive_length()?,
        None => 0,
    };
    Ok(Ink { shape, width })
}

fn ink_shape(form: &mut Form) -> Result<InkShape, ParseError> {
    Ok(match ink_kind(form)? {
        None => InkShape::Line {
            from: form.point(":from")?,
            to: form.point(":to")?,
        },
        Some((InkKind::Arc, _)) => InkShape::Arc {
            from: form.point(":from")?,
            over: form.point(":over")?,
            to: form.point(":to")?,
        },
        Some((InkKind::Circle, _)) => InkShape::Circle {
            at: form.point(":at")?,
            radius: positive(form, ":radius")?,
            filled: filled(form)?,
        },
        Some((InkKind::Polygon, _)) => InkShape::Polygon {
            contour: contour(form)?,
            filled: filled(form)?,
        },
        Some((InkKind::Text, says)) => InkShape::Text(text(form, says)?),
    })
}

/// Takes the word that says which kind of ink it is, and what a text says.
fn ink_kind(form: &mut Form) -> Result<Option<(InkKind, String)>, ParseError> {
    if let Some(says) = form.optional_string(":text")? {
        return Ok(Some((InkKind::Text, says)));
    }
    for (word, kind) in [
        (":arc", InkKind::Arc),
        (":circle", InkKind::Circle),
        (":polygon", InkKind::Polygon),
    ] {
        if form.optional::<0>(word)?.is_some() {
            return Ok(Some((kind, String::new())));
        }
    }
    Ok(None)
}

/// The parts of an entry that [`ink`] reads.
pub(super) fn ink_parts(ink: &Ink) -> Vec<Node<'_>> {
    let mut parts = shape_parts(&ink.shape);
    parts.extend([Node::atom(":width"), Node::length(ink.width)]);
    parts
}

/// The parts of an entry that [`plain_ink`] reads.
pub(super) fn plain_ink_parts(ink: &Ink) -> Vec<Node<'_>> {
    match ink.width {
        0 => shape_parts(&ink.shape),
        _ => ink_parts(ink),
    }
}

fn shape_parts(shape: &InkShape) -> Vec<Node<'_>> {
    let mut parts = Vec::new();
    match shape {
        InkShape::Line { from, to } => parts.extend(ends(*from, *to)),
        InkShape::Arc { from, over, to } => {
            parts.push(Node::atom(":arc"));
            parts.extend(arc_parts(*from, *over, *to));
        }
        InkShape::Circle { at, radius, filled } => {
            parts.push(Node::atom(":circle"));
            parts.extend(circle_parts(*at, *radius, *filled));
        }
        InkShape::Polygon { contour, filled } => {
            parts.push(Node::atom(":polygon"));
            parts.extend(filled_polygon_parts(contour, *filled));
        }
        InkShape::Text(text) => {
            parts.extend([Node::atom(":text"), Node::string(&text.text)]);
            parts.extend(text_parts(text));
        }
    }
    parts
}

/// `:points …`, and `:filled` if it is.
pub(super) fn filled_polygon_parts(contour: &Contour, filled: bool) -> Vec<Node<'static>> {
    let mut parts = contour_parts(contour);
    parts.extend(filled.then(|| Node::atom(FILLED)));
    parts
}
