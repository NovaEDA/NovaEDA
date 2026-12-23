//! Reading and saving `.nva_pcb` boards.
//!
//! ```text
//! (board
//!   (format 1)
//!   (outline :from 5mm 5mm :to 20mm 15mm)
//!   (part "4444…" :symbol "1111…" :footprint "R_0603" :ref "R1" :at 10mm 10mm :turn 0deg :side top)
//!   (track "6666…" :from 10.825mm 10mm :to 14.175mm 10mm :width 0.25mm :side top))
//! ```
//!
//! Every part and track has a UUID. A file is saved with the outline, then the
//! parts and then the tracks, each kind in ID order.
//!
//! [`parse_pcb`] reads a file and [`save_pcb`] writes one. See [`sexpr`] for
//! the text rules.

use std::path::Path;

use uuid::Uuid;

use crate::parser::fp_parser::Area;
use crate::parser::sexpr::{
    self, FileError, Form, Keyword, Node, check_written, keywords, set_once, vacant_id,
};
use crate::utils::fs::write_replacing;

pub use nova_core::{Board, Part, Side, Track};

keywords! {
    Side {
        Top => "top",
        Bottom => "bottom",
    }
}

/// Reads a board file.
///
/// # Errors
///
/// Returns [`FileError::Io`] if the file cannot be read, and otherwise the
/// errors of [`parse_pcb_str`].
pub fn parse_pcb(path: impl AsRef<Path>) -> Result<Board, FileError> {
    parse_pcb_str(&std::fs::read_to_string(path)?)
}

/// Reads a board from text.
///
/// # Errors
///
/// - [`FileError::UnsupportedVersion`] if `(format …)` is not 1.
/// - [`FileError::Parse`], with line and column, for broken text, unknown or
///   missing entries, wrong values, a second outline, and an ID used twice.
///
/// # Examples
///
/// ```
/// use nova_parser::parser::pcb_parser::parse_pcb_str;
///
/// let board = parse_pcb_str("(board (format 1))")?;
/// assert!(board.parts.is_empty());
/// # Ok::<(), nova_parser::parser::sexpr::FileError>(())
/// ```
pub fn parse_pcb_str(text: &str) -> Result<Board, FileError> {
    let root = sexpr::parse(text)?;
    let (form, lists) = sexpr::open_file(&root, "board")?;
    form.end()?;

    let mut board = Board::default();
    for node in lists {
        let mut item = Form::new(node)?;
        match item.name() {
            "outline" => {
                let area = Area {
                    from: item.point(":from")?,
                    to: item.point(":to")?,
                };
                set_once(&mut board.outline, area, node)?;
            }
            "part" => {
                let id = item.value("an ID")?;
                let tracks = &board.tracks;
                let slot = vacant_id(&mut board.parts, id, |id| tracks.contains_key(id))?;
                let symbol = item
                    .optional::<1>(":symbol")?
                    .map(|[node]| node.as_id())
                    .transpose()?;
                let footprint = item.optional_string(":footprint")?;
                let reference = item.required_string(":ref")?;
                let at = item.point(":at")?;
                let [turn] = item.required(":turn")?;
                let part = Part {
                    symbol,
                    footprint,
                    reference,
                    at,
                    turn: turn.as_angle()?,
                    side: item.word(":side")?,
                };
                slot.insert(part);
            }
            "track" => {
                let id = item.value("an ID")?;
                let parts = &board.parts;
                let slot = vacant_id(&mut board.tracks, id, |id| parts.contains_key(id))?;
                let from = item.point(":from")?;
                let to = item.point(":to")?;
                let [width] = item.required(":width")?;
                let track = Track {
                    from,
                    to,
                    width: width.as_positive_length()?,
                    side: item.word(":side")?,
                };
                slot.insert(track);
            }
            other => return Err(node.error(format!("unknown entry `{other}`")).into()),
        }
        item.end()?;
    }
    Ok(board)
}

/// Writes a board as `.nva_pcb` text.
///
/// # Errors
///
/// Returns [`FileError::Invalid`] if the text could not be read back as the
/// same board, for example if a track has no width.
pub fn serialize_pcb(board: &Board) -> Result<String, FileError> {
    let parts: Vec<_> = board.parts.iter().collect();
    let tracks: Vec<_> = board.tracks.iter().collect();
    let mut text = sexpr::document_start("board");
    if let Some(area) = board.outline {
        let corners = [Node::point(":from", area.from), Node::point(":to", area.to)];
        let outline = Node::list("outline", corners.into_iter().flatten());
        sexpr::write_line(&outline, &mut text);
    }
    sexpr::write_lines(&parts, |&(id, part)| part_node(id, part), &mut text);
    sexpr::write_lines(&tracks, |&(id, track)| track_node(id, track), &mut text);
    text.push_str(")\n");
    check_written(text, board, parse_pcb_str)
}

fn part_node<'a>(id: &Uuid, part: &'a Part) -> Node<'a> {
    let mut parts = vec![Node::string(id.to_string())];
    if let Some(symbol) = part.symbol {
        parts.extend([Node::atom(":symbol"), Node::string(symbol.to_string())]);
    }
    if let Some(footprint) = &part.footprint {
        parts.extend([Node::atom(":footprint"), Node::string(footprint)]);
    }
    parts.extend([Node::atom(":ref"), Node::string(&part.reference)]);
    parts.extend(Node::point(":at", part.at));
    parts.extend([
        Node::atom(":turn"),
        Node::angle(part.turn),
        Node::atom(":side"),
        Node::atom(part.side.as_str()),
    ]);
    Node::list("part", parts)
}

fn track_node(id: &Uuid, track: &Track) -> Node<'static> {
    let mut parts = vec![Node::string(id.to_string())];
    parts.extend(Node::point(":from", track.from));
    parts.extend(Node::point(":to", track.to));
    parts.extend([
        Node::atom(":width"),
        Node::length(track.width),
        Node::atom(":side"),
        Node::atom(track.side.as_str()),
    ]);
    Node::list("track", parts)
}

/// Saves a board, replacing the file in one step.
///
/// # Errors
///
/// Returns the errors of [`serialize_pcb`], and [`FileError::Io`] if writing
/// fails. The old file is then kept.
pub fn save_pcb(path: impl AsRef<Path>, board: &Board) -> Result<(), FileError> {
    let text = serialize_pcb(board)?;
    write_replacing(path.as_ref(), &text)?;
    Ok(())
}
