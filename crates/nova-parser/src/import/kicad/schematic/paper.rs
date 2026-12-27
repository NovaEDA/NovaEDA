//! The paper of a KiCad sheet, and what is in its title block.

use nova_core::{Frame, Heading, Point, Size};

use super::super::{children, find, number, word};
use crate::import::build::point;
use crate::parser::sexpr::Node;

/// The paper of a sheet, whose top left corner is where KiCad counts from.
/// `None` if nothing is said about it or it is of no use.
pub(super) fn frame_of(items: &[Node]) -> Option<Frame> {
    let paper = find(items, "paper")?;
    let (name, rest) = paper.split_first()?;
    let name = match word(name)? {
        "User" => {
            let [width, height, ..] = rest else {
                return None;
            };
            let end = point((number(width).ok()?, number(height).ok()?));
            return framed(end.x, end.y);
        }
        // The American sizes have only a letter there.
        "A" | "USLetter" => "Letter",
        "B" | "USLedger" => "Tabloid",
        "C" => "ANSI C",
        "D" => "ANSI D",
        "E" => "ANSI E",
        "USLegal" => "Legal",
        name => name,
    };
    let mut papers = Frame::PAPERS.iter();
    let Size { width, height } = papers.find(|(known, _)| *known == name)?.1;
    match rest.iter().any(|node| word(node) == Some("portrait")) {
        true => framed(height, width),
        false => framed(width, height),
    }
}

fn framed(width: i64, height: i64) -> Option<Frame> {
    let size = Size { width, height };
    let at = Point::default();
    Frame::is_possible(size).then_some(Frame { at, size })
}

/// What the title block of a sheet says.
pub(super) fn heading_of(items: &[Node]) -> Heading {
    let block = find(items, "title_block").unwrap_or_default();
    let text = |name| {
        let text = find(block, name).and_then(|rest| word(rest.first()?));
        text.unwrap_or_default().to_string()
    };
    let mut notes: Vec<(&str, &str)> = children(block, "comment")
        .filter_map(|(_, rest)| Some((word(rest.first()?)?, word(rest.get(1)?)?)))
        .filter(|(_, note)| !note.is_empty())
        .collect();
    // They are counted from 1 to 9.
    notes.sort_by_key(|(place, _)| *place);
    Heading {
        title: text("title"),
        company: text("company"),
        revision: text("rev"),
        date: text("date"),
        notes: notes.iter().map(|(_, note)| (*note).to_string()).collect(),
    }
}
