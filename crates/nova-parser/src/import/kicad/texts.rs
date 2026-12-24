//! Reading the texts of KiCad files, and the boxes that some are in.

use nova_core::{Align, Contour, Ink, InkShape, Text, text_width};

use super::footprints::{angle, pen};
use super::{find, is_yes, number, pair, points, word};
use crate::import::build::{length, millidegrees, point};
use crate::import::curves::{self, Rise, Spot};
use crate::parser::sexpr::{Node, ParseError};

/// How a text is written.
pub(super) struct Effects {
    /// The height of its letters in millimeters.
    pub(super) size: f64,
    /// The width of their lines in millimeters.
    pub(super) pen: f64,
    /// On which side of its position it is.
    pub(super) align: Align,
    /// Which part of it is at its position, seen from top to bottom.
    pub(super) rise: Rise,
    /// Whether it is mirrored left to right, before it is turned.
    pub(super) is_mirrored: bool,
    pub(super) is_hidden: bool,
}

pub(super) fn effects(items: &[Node]) -> Result<Effects, ParseError> {
    let effects = find(items, "effects").unwrap_or_default();
    let font = find(effects, "font").unwrap_or_default();
    let size = match find(font, "size") {
        Some([height, ..]) => number(height)?,
        _ => 1.0,
    };
    let pen = match find(font, "thickness") {
        Some([pen, ..]) => number(pen)?,
        _ => size * 0.15,
    };
    let justify = find(effects, "justify").unwrap_or_default();
    let has = |side| justify.iter().any(|node| word(node) == Some(side));
    Ok(Effects {
        size,
        pen,
        align: match (has("left"), has("right")) {
            (true, _) => Align::Left,
            (_, true) => Align::Right,
            _ => Align::Middle,
        },
        rise: match (has("top"), has("bottom")) {
            (true, _) => Rise::Top,
            (_, true) => Rise::Bottom,
            _ => Rise::Middle,
        },
        is_mirrored: has("mirror"),
        is_hidden: is_yes(items, "hide")
            || is_yes(effects, "hide")
            || (items.iter().chain(effects)).any(|node| word(node) == Some("hide")),
    })
}

/// Reads `"…" (at x y angle) (effects …)`, the text of a drawing. `turn` is
/// how it is turned. There is none if it has nothing to say.
pub(super) fn text(node: &Node, items: &[Node], turn: u32) -> Result<Option<Text>, ParseError> {
    let effects = effects(items)?;
    let says = items.first().and_then(word).unwrap_or_default();
    let at = pair(node, items, "at")?;
    let text = curves::text(says, at, effects.align, effects.size, turn);
    let text = text.filter(|_| !effects.is_hidden);
    Ok(text.map(|text| effects.rise.of(text)))
}

/// Where a box with a text in it is.
struct Frame {
    /// Its corner where the text begins.
    origin: Spot,
    width: f64,
    height: f64,
    /// How the text is turned, in millidegrees.
    turn: u32,
}

impl Frame {
    /// Reads `(at x y angle) (size w h)`, `(start x y) (end x y) (angle a)` or
    /// `(pts (xy x y) …) (angle a)`.
    fn read(node: &Node, items: &[Node]) -> Result<Frame, ParseError> {
        let turn = match find(items, "angle") {
            Some([turn, ..]) => millidegrees(number(turn)?),
            _ => angle(items)?,
        };
        let (a, b) = if find(items, "size").is_some() {
            let (at, size) = (pair(node, items, "at")?, pair(node, items, "size")?);
            (at, (at.0 + size.0, at.1 + size.1))
        } else if find(items, "start").is_some() {
            (pair(node, items, "start")?, pair(node, items, "end")?)
        } else {
            let [a, b, c, ..] = points(node, items)?[..] else {
                return Err(node.error("a box needs its corners"));
            };
            let far = |a: Spot, b: Spot| (b.0 - a.0).hypot(b.1 - a.1);
            return Ok(Frame {
                origin: a,
                width: far(a, b),
                height: far(b, c),
                turn,
            });
        };
        let (left, right) = (a.0.min(b.0), a.0.max(b.0));
        let (top, bottom) = (a.1.min(b.1), a.1.max(b.1));
        let (across, down) = (right - left, bottom - top);
        let (origin, width, height) = match turn / 90_000 {
            0 => ((left, top), across, down),
            1 => ((left, bottom), down, across),
            2 => ((right, bottom), across, down),
            _ => ((right, top), down, across),
        };
        Ok(Frame {
            origin,
            width,
            height,
            turn: turn / 90_000 * 90_000,
        })
    }

    /// The place that is so far along the text and below its beginning.
    fn spot(&self, (x, y): Spot) -> Spot {
        let (sin, cos) = (f64::from(self.turn) / 1000.0).to_radians().sin_cos();
        let (left, top) = self.origin;
        (left + x * cos + y * sin, top - x * sin + y * cos)
    }
}

/// Reads a box with a text in it, such as `(text_box "…" (at x y angle)
/// (size w h) (margins l t r b) (stroke …) (effects …))`. `is_kept` says that
/// the text is never upside down.
pub(super) fn text_box(node: &Node, items: &[Node], is_kept: bool) -> Result<Vec<Ink>, ParseError> {
    let mut frame = Frame::read(node, items)?;
    if is_kept && frame.turn >= 180_000 {
        frame.origin = frame.spot((frame.width, frame.height));
        frame.turn -= 180_000;
    }
    let mut inks = Vec::new();
    let line = pen(items)?;
    let has_border = find(items, "border").is_none_or(|_| is_yes(items, "border"));
    if has_border && line >= 0 {
        let (width, height) = (frame.width, frame.height);
        let corners = [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)];
        let contour = Contour::polygon(corners.map(|corner| point(frame.spot(corner))));
        let contour = match contour.corners[..] {
            [a, _, b, _] if frame.turn % 90_000 == 0 => Contour::rectangle(a.at, b.at),
            _ => contour,
        };
        inks.push(Ink {
            shape: InkShape::Polygon {
                contour,
                filled: false,
            },
            width: line,
        });
    }

    let effects = effects(items)?;
    let usual = effects.size * 0.75;
    let [left, top, right, bottom] = match find(items, "margins") {
        Some([left, top, right, bottom]) => {
            [number(left)?, number(top)?, number(right)?, number(bottom)?]
        }
        _ => [usual; 4],
    };
    let across = (left, frame.width - right);
    let down = (top, frame.height - bottom);
    let at = (
        match effects.align {
            Align::Left => across.0,
            Align::Middle => (across.0 + across.1) / 2.0,
            Align::Right => across.1,
        },
        match effects.rise {
            Rise::Top => down.0,
            Rise::Middle => (down.0 + down.1) / 2.0,
            Rise::Bottom => down.1,
        },
    );
    // One on the back begins at the other side.
    let at = match effects.is_mirrored {
        true => (frame.width - at.0, at.1),
        false => at,
    };
    let says = items.first().and_then(word).unwrap_or_default();
    let says = wrapped(says, length(across.1 - across.0), effects.size);
    let text = curves::text(
        &says,
        frame.spot(at),
        effects.align,
        effects.size,
        frame.turn,
    );
    inks.extend(text.map(|text| {
        let text = effects.rise.of(text);
        Ink {
            shape: InkShape::Text(match effects.is_mirrored {
                true => text.turned(180_000, false),
                false => text,
            }),
            width: length(effects.pen).max(1),
        }
    }));
    Ok(inks)
}

/// The words of a text on lines that are about so wide, of letters of a size
/// in millimeters.
fn wrapped(says: &str, width: i64, size: f64) -> String {
    let line = Text {
        size: length(size),
        ..Text::default()
    };
    let width_of = |word: &str| text_width(word, line.line_size());
    let space = width_of(" ");
    let mut text = String::with_capacity(says.len());
    for (number, line) in says.split('\n').enumerate() {
        if number > 0 {
            text.push('\n');
        }
        let mut used = 0;
        for (number, word) in line.split(' ').enumerate() {
            let own = width_of(word);
            if number > 0 && used + space + own > width {
                text.push('\n');
                used = 0;
            } else if number > 0 {
                text.push(' ');
                used += space;
            }
            text.push_str(word);
            used += own;
        }
    }
    text
}
