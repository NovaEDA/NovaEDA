//! Taking over designs and symbol libraries of KiCad.
//!
//! [`import_design`](super::import_design) reads whole designs, and
//! [`import_kicad_sym`] a symbol library.

mod board;
mod buses;
mod footprints;
mod names;
mod rules;
mod schematic;
mod symbols;

use std::collections::HashMap;
use std::path::Path;

use nova_core::{Align, Project};

use super::build::Notes;
use super::build::board::{Footprints, link_by_reference};
use super::curves::{self, Curve, Spot};
use super::{ImportError, ImportedDesign, read};
use crate::parser::sexpr::{Node, ParseError, Value};

pub use symbols::{Imported, import_kicad_sym, import_kicad_sym_str};

/// What to do with files of KiCad 5 and older.
pub(super) const TOO_OLD: &str =
    "this is a file of an old KiCad; open the design in KiCad 6 or newer and save it there";

/// Reads the schematic and the board that belong to `file`, which is one of
/// them or their project file.
pub(super) fn import(file: &Path) -> Result<ImportedDesign, ImportError> {
    let sheet = file.with_extension("kicad_sch");
    let board = file.with_extension("kicad_pcb");
    if !sheet.is_file() && !board.is_file() {
        let message = match file.is_file() {
            true => "there is no schematic and no board of this name beside it",
            false => "there is no such file",
        };
        return Err(ImportError::new(file, message));
    }
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    let mut project = Project {
        name: name.into_owned(),
        ..Project::default()
    };
    let mut notes = Notes::default();

    // The board comes first, as the schematic is told which footprints it has.
    let mut footprints = Footprints::default();
    let mut parts = HashMap::new();
    if board.is_file() {
        let settings = file.with_extension("kicad_pro");
        if settings.is_file() {
            let found = rules::read(&read(&settings)?, &mut footprints.room);
            match found.map_err(|why| ImportError::new(&settings, why))? {
                Some(rules) => project.board.rules = rules,
                None => notes.say("the project file says nothing about the rules of the board"),
            }
        }
        let text = read(&board)?;
        parts = board::read(&text, &mut project.board, &mut footprints, &mut notes)
            .map_err(|error| ImportError::new(&board, error))?;
    }
    if sheet.is_file() {
        let symbols = schematic::read(&sheet, &mut project, &mut footprints, &mut notes)?;
        for (id, part) in &mut project.board.parts {
            let path = parts.get(id);
            part.symbol = path.and_then(|path| symbols.get(path)).copied();
        }
        link_by_reference(&mut project);
        footprints.follow_board(&mut project);
    }
    project.libraries.footprints = footprints.finish();
    Ok(ImportedDesign {
        project,
        notes: notes.finish(),
    })
}

/// Whether the items have `(name yes)`, or `(name)` alone.
fn is_yes(items: &[Node], name: &'static str) -> bool {
    find(items, name).is_some_and(|rest| rest.first().is_none_or(|node| word(node) == Some("yes")))
}

/// The line that a drawing on a board or footprint consists of. `kind` is the
/// name of the drawing without what is in front of the `_`. `None` if it
/// draws no line, such as text.
fn curve(node: &Node, kind: &str, items: &[Node]) -> Result<Option<Curve>, ParseError> {
    let at = |name| pair(node, items, name);
    Ok(Some(match kind {
        "line" => Curve::Open(vec![at("start")?, at("end")?]),
        "rect" => {
            let (a, b) = (at("start")?, at("end")?);
            Curve::Closed(vec![a, (b.0, a.1), b, (a.0, b.1)])
        }
        "circle" => {
            let (center, edge) = (at("center")?, at("end")?);
            let radius = (edge.0 - center.0).hypot(edge.1 - center.1);
            Curve::Circle { center, radius }
        }
        // Before KiCad 6 an arc was written with its center and an angle.
        "arc" if find(items, "mid").is_none() => return Ok(None),
        "arc" => Curve::Arc([at("start")?, at("mid")?, at("end")?]),
        "poly" => Curve::Closed(points(node, items)?),
        "curve" => match <[Spot; 4]>::try_from(points(node, items)?) {
            Ok(controls) => curves::bezier(controls),
            Err(_) => return Err(node.error("a curve needs four points")),
        },
        _ => return Ok(None),
    }))
}

/// Whether the inside of a drawing is filled with the color of its line.
/// `kind` is as in [`curve`].
fn is_filled(kind: &str, items: &[Node]) -> bool {
    let Some(fill) = find(items, "fill") else {
        // Before KiCad 6 every polygon was.
        return kind == "poly";
    };
    // `(fill solid)` and since KiCad 9 `(fill yes)` on boards, `(fill (type
    // outline))` in symbols.
    let kind = match fill.first().and_then(list) {
        Some(("type", rest)) => rest.first(),
        _ => fill.first(),
    };
    matches!(kind.and_then(word), Some("solid" | "yes" | "outline"))
}

/// What `(effects …)` says about a text: the height of its letters, the width
/// of their lines, and on which side of its position it is.
struct Effects {
    size: f64,
    pen: f64,
    align: Align,
    /// Whether it is mirrored left to right, before it is turned.
    is_mirrored: bool,
    is_hidden: bool,
}

fn effects(items: &[Node]) -> Result<Effects, ParseError> {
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
            (true, false) => Align::Left,
            (false, true) => Align::Right,
            _ => Align::Middle,
        },
        is_mirrored: has("mirror"),
        is_hidden: is_yes(items, "hide")
            || is_yes(effects, "hide")
            || (items.iter().chain(effects)).any(|node| word(node) == Some("hide")),
    })
}

/// The first word of a list and what follows it.
fn list<'a, 'b>(node: &'b Node<'a>) -> Option<(&'b str, &'b [Node<'a>])> {
    let Value::List(items) = &node.value else {
        return None;
    };
    let (first, rest) = items.split_first()?;
    Some((first.as_atom().ok()?, rest))
}

/// The text of a word or a string.
fn word<'b>(node: &'b Node) -> Option<&'b str> {
    match &node.value {
        Value::Atom(text) | Value::Str(text) => Some(text),
        Value::List(_) => None,
    }
}

/// The lists among `items` that start with `name`.
fn children<'a, 'b>(
    items: &'b [Node<'a>],
    name: &'static str,
) -> impl Iterator<Item = (&'b Node<'a>, &'b [Node<'a>])> {
    items.iter().filter_map(move |node| match list(node) {
        Some((found, rest)) if found == name => Some((node, rest)),
        _ => None,
    })
}

fn find<'a, 'b>(items: &'b [Node<'a>], name: &'static str) -> Option<&'b [Node<'a>]> {
    children(items, name).next().map(|(_, rest)| rest)
}

/// A number of millimeters.
fn number(node: &Node) -> Result<f64, ParseError> {
    word(node)
        .and_then(|text| text.parse::<f64>().ok())
        // Far beyond any drawing, and safely within an `i64` in nanometers.
        .filter(|value| value.is_finite() && value.abs() < 1e6)
        .ok_or_else(|| node.error("expected a number"))
}

/// The two numbers of a list such as `(start 1 2)`.
fn pair(node: &Node, items: &[Node], name: &'static str) -> Result<Spot, ParseError> {
    match find(items, name) {
        Some([x, y, ..]) => Ok((number(x)?, number(y)?)),
        _ => Err(node.error(format!("needs `{name}` with two numbers"))),
    }
}

/// The points of a `(pts (xy 1 2) …)` list, in which there can also be arcs.
fn points(node: &Node, items: &[Node]) -> Result<Vec<Spot>, ParseError> {
    let items = find(items, "pts").ok_or_else(|| node.error("needs `pts`"))?;
    let mut spots = Vec::new();
    for node in items {
        match list(node) {
            Some(("xy", [x, y])) => spots.push((number(x)?, number(y)?)),
            Some(("xy", _)) => return Err(node.error("a point needs two numbers")),
            Some(("arc", rest)) => {
                let [start, middle, end] =
                    ["start", "mid", "end"].map(|name| pair(node, rest, name));
                let arc = Curve::Arc([start?, middle?, end?]).points();
                spots.extend(arc.into_iter().map(curves::spot));
            }
            _ => {}
        }
    }
    Ok(spots)
}
