//! Taking over designs of EAGLE.
//!
//! [`import_design`](super::import_design) reads them. Since version 6 their
//! files are XML, in millimeters and with `y` growing upward.

mod board;
mod library;
mod rules;
mod schematic;

use std::fmt;
use std::path::Path;

use nova_core::{Align, Project, Text};
use roxmltree::{Document, ParsingOptions};

use super::build::board::{Footprints, link_by_reference};
use super::build::page::Place;
use super::build::schematic::upward_point;
use super::build::{Notes, length, millidegrees};
use super::curves::{self, Curve, Spot};
use super::{ImportError, ImportedDesign, kicad};

type Xml<'a> = roxmltree::Node<'a, 'a>;

/// Reads the schematic and the board that belong to `file`, which is one of
/// them.
pub(super) fn import(file: &Path) -> Result<ImportedDesign, ImportError> {
    if !file.is_file() {
        return Err(ImportError::new(file, "there is no such file"));
    }
    let is_sheet =
        (file.extension()).is_some_and(|extension| extension.eq_ignore_ascii_case("sch"));
    let other = file.with_extension(if is_sheet { "brd" } else { "sch" });
    let (sheet, board) = match is_sheet {
        true => (file, other.as_path()),
        false => (other.as_path(), file),
    };
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    let mut project = Project {
        name: name.into_owned(),
        ..Project::default()
    };
    let mut notes = Notes::default();
    let mut footprints = Footprints::default();
    if board.is_file() {
        with_drawing(board, "board", |node| {
            let is_alone = !sheet.is_file();
            board::read(
                node,
                &mut project.board,
                &mut footprints,
                &mut notes,
                is_alone,
            )
        })?;
    }
    if sheet.is_file() {
        with_drawing(sheet, "schematic", |node| {
            schematic::read(node, &mut project, &mut footprints, &mut notes)
        })?;
        link_by_reference(&mut project);
    }
    project.libraries.footprints = footprints.finish();
    Ok(ImportedDesign {
        project,
        notes: notes.finish(),
    })
}

/// Reads a file and hands on what is in it under `kind`.
fn with_drawing(
    file: &Path,
    kind: &'static str,
    take: impl FnOnce(Xml) -> Result<(), Wrong>,
) -> Result<(), ImportError> {
    let bytes = std::fs::read(file).map_err(|error| ImportError::new(file, error))?;
    // Files of other programs have the same endings.
    if bytes.starts_with(b"EESchema") || bytes.starts_with(b"PCBNEW") {
        return Err(ImportError::new(file, kicad::TOO_OLD));
    }
    let foreign = "this is not a file of EAGLE 6 or newer; if it is of an older one, open the \
                   design in a newer EAGLE and save it there";
    let text = std::str::from_utf8(&bytes).map_err(|_| ImportError::new(file, foreign))?;
    let start = text.trim_start_matches(['\u{feff}', ' ', '\t', '\r', '\n']);
    if !start.starts_with('<') {
        return Err(ImportError::new(file, foreign));
    }
    // The files name a DTD, which is not read.
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    let document = Document::parse_with_options(text, options)
        .map_err(|error| ImportError::new(file, error))?;
    let root = document.root_element();
    let found = (Some(root).filter(|root| root.has_tag_name("eagle")))
        .and_then(|root| child(root, "drawing"))
        .and_then(|drawing| child(drawing, kind));
    let Some(node) = found else {
        let message = format!("there is no {kind} of EAGLE in it");
        return Err(ImportError::new(file, message));
    };
    take(node).map_err(|error| ImportError::new(file, error))
}

/// What is wrong in a file, and where.
#[derive(Debug)]
struct Wrong {
    line: u32,
    message: String,
}

impl Wrong {
    fn new(node: Xml, message: impl Into<String>) -> Self {
        Wrong {
            line: node.document().text_pos_at(node.range().start).row,
            message: message.into(),
        }
    }
}

impl fmt::Display for Wrong {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

fn children<'a>(node: Xml<'a>, name: &'static str) -> impl Iterator<Item = Xml<'a>> {
    node.children().filter(move |node| node.has_tag_name(name))
}

fn child<'a>(node: Xml<'a>, name: &'static str) -> Option<Xml<'a>> {
    children(node, name).next()
}

/// The members of a list, such as each `part` in `parts`.
fn members<'a>(
    node: Xml<'a>,
    list: &'static str,
    name: &'static str,
) -> impl Iterator<Item = Xml<'a>> {
    children(node, list).flat_map(move |list| children(list, name))
}

fn text<'a>(node: Xml<'a>, name: &'static str) -> Result<&'a str, Wrong> {
    node.attribute(name)
        .ok_or_else(|| Wrong::new(node, format!("`{}` needs `{name}`", node.tag_name().name())))
}

/// A number, in millimeters if it is a length. `None` if it is not there.
fn optional(node: Xml, name: &'static str) -> Result<Option<f64>, Wrong> {
    let Some(text) = node.attribute(name) else {
        return Ok(None);
    };
    let number = (text.trim().parse::<f64>().ok())
        // Far beyond any drawing, and safely within an `i64` in nanometers.
        .filter(|value| value.is_finite() && value.abs() < 1e6);
    match number {
        Some(number) => Ok(Some(number)),
        None => Err(Wrong::new(
            node,
            format!("`{name}` is not a number: {text:?}"),
        )),
    }
}

fn number(node: Xml, name: &'static str) -> Result<f64, Wrong> {
    text(node, name)?;
    Ok(optional(node, name)?.unwrap_or_default())
}

fn spot(node: Xml, x: &'static str, y: &'static str) -> Result<Spot, Wrong> {
    Ok((number(node, x)?, number(node, y)?))
}

/// How something is turned, such as `MR90`.
#[derive(Debug, Clone, Copy)]
struct Rotation {
    /// It is turned first and mirrored left to right then.
    mirror: bool,
    /// Counter-clockwise, in millidegrees.
    turn: u32,
}

fn rotation(node: Xml) -> Result<Rotation, Wrong> {
    let text = node.attribute("rot").unwrap_or("R0");
    // `S` only says that text may be upside down.
    let (flags, degrees) = text.split_once('R').unwrap_or(("", ""));
    let degrees = degrees.parse::<f64>().ok();
    match degrees.filter(|degrees| degrees.is_finite()) {
        Some(degrees) => Ok(Rotation {
            mirror: flags.contains('M'),
            turn: millidegrees(degrees),
        }),
        None => Err(Wrong::new(
            node,
            format!("`rot` is not a rotation: {text:?}"),
        )),
    }
}

impl Rotation {
    /// The turn for Nova, which mirrors first.
    fn after_mirror(self) -> u32 {
        match self.mirror {
            true => (360_000 - self.turn) % 360_000,
            false => self.turn,
        }
    }
}

/// How something in a schematic is placed.
fn place(node: Xml) -> Result<Place, Wrong> {
    let rotation = rotation(node)?;
    if !rotation.turn.is_multiple_of(90_000) {
        let message = "in a schematic there are only quarter turns";
        return Err(Wrong::new(node, message));
    }
    Ok(Place {
        at: upward_point(spot(node, "x", "y")?),
        turn: rotation.after_mirror(),
        flip: rotation.mirror,
    })
}

/// The line that a drawing consists of. `None` if it draws none, such as text.
fn curve(node: Xml) -> Result<Option<Curve>, Wrong> {
    Ok(Some(match node.tag_name().name() {
        "wire" => {
            let curve = optional(node, "curve")?.unwrap_or_default();
            let (from, to) = (spot(node, "x1", "y1")?, spot(node, "x2", "y2")?);
            Curve::by_angle(from, to, curve)
        }
        "circle" => Curve::Circle {
            center: spot(node, "x", "y")?,
            radius: number(node, "radius")?,
        },
        "rectangle" => {
            let (a, b) = (spot(node, "x1", "y1")?, spot(node, "x2", "y2")?);
            // It is turned around its middle.
            let middle = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let turn = rotation(node)?.turn;
            let corners = [a, (b.0, a.1), b, (a.0, b.1)];
            if turn == 0 {
                return Ok(Some(Curve::Closed(corners.to_vec())));
            }
            let (sin, cos) = (f64::from(turn) / 1000.0).to_radians().sin_cos();
            let corner = |(x, y): Spot| {
                let (x, y) = (x - middle.0, y - middle.1);
                (middle.0 + x * cos - y * sin, middle.1 + x * sin + y * cos)
            };
            Curve::Closed(corners.map(corner).to_vec())
        }
        "polygon" => {
            let corners: Vec<Xml> = children(node, "vertex").collect();
            let mut spots = Vec::new();
            for (index, corner) in corners.iter().enumerate() {
                let next = corners[(index + 1) % corners.len()];
                let curve = optional(*corner, "curve")?.unwrap_or_default();
                let (from, to) = (spot(*corner, "x", "y")?, spot(next, "x", "y")?);
                let points = Curve::by_angle(from, to, curve).points();
                spots.extend(points.into_iter().map(curves::spot));
            }
            Curve::Closed(spots)
        }
        _ => return Ok(None),
    }))
}

/// Whether the inside of a drawing is filled. A circle without a line is.
fn is_filled(node: Xml) -> Result<bool, Wrong> {
    Ok(match node.tag_name().name() {
        "rectangle" | "polygon" => true,
        "circle" => optional(node, "width")? == Some(0.0),
        _ => false,
    })
}

/// Reads `<text x="0" y="0" size="1" ratio="8" align="center">+</text>`. Texts
/// such as `>NAME` stand for something else.
fn drawn_text(node: Xml) -> Result<Option<Text>, Wrong> {
    match node.text().unwrap_or_default() {
        says if says.starts_with('>') => Ok(None),
        says => placed_text(node, says),
    }
}

/// The text `says` where `node` puts it, whose `y` grows upward.
fn placed_text(node: Xml, says: &str) -> Result<Option<Text>, Wrong> {
    let size = number(node, "size")?;
    let rotation = rotation(node)?;
    // Which part of the text is at its position, and how far its middle is
    // above that.
    let align = node.attribute("align").unwrap_or("bottom-left");
    let line = Text {
        size: length(size),
        ..Text::default()
    };
    // How far its last line is below the first one.
    let others = says.trim_end().matches('\n').count() as f64 * line.pitch() as f64 / 1e6;
    let above = match align {
        _ if align.starts_with("bottom") => size / 2.0 + others,
        _ if align.starts_with("top") => -size / 2.0,
        _ => others / 2.0,
    };
    let side = match align {
        _ if align.ends_with("left") => Align::Left,
        _ if align.ends_with("right") => Align::Right,
        _ => Align::Middle,
    };
    let (sin, cos) = (f64::from(rotation.turn) / 1000.0).to_radians().sin_cos();
    let (x, y) = spot(node, "x", "y")?;
    let side_way = if rotation.mirror { -1.0 } else { 1.0 };
    let at = (x - above * sin * side_way, -(y + above * cos));
    Ok(curves::text(says, at, side, size, rotation.after_mirror()))
}

/// A name as Nova writes it. EAGLE begins and ends a bar over a name with
/// `!`; here it is written `/RESET`.
fn without_bars(name: &str) -> String {
    let mut text = String::with_capacity(name.len());
    let mut has_bar = false;
    let mut rest = super::build::clean(name)
        .chars()
        .collect::<Vec<_>>()
        .into_iter()
        .peekable();
    while let Some(character) = rest.next() {
        match character {
            '\\' if rest.peek() == Some(&'!') => text.extend(rest.next()),
            '!' => {
                has_bar = !has_bar;
                if has_bar && rest.peek().is_some() {
                    text.push('/');
                }
            }
            _ => text.push(character),
        }
    }
    text
}
