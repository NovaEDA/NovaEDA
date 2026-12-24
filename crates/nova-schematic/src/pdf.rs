//! Drawings as a PDF document, for printing.
//!
//! Each is on a page of its own, which is A4 landscape. A drawing keeps its
//! true size if it fits, and is shrunk to fit otherwise. If there are several,
//! each page has its title, which a reader also lists. Text is in Helvetica, which every reader has
//! built in; letters it lacks, such as Korean ones, become `?`.

use std::fmt::Write;

use nova_core::{Point, text_width};

use crate::{Anchor, Drawing, Figure};

/// The size of the page and its margin, in millimeters.
const PAGE: (f64, f64) = (297.0, 210.0);
const MARGIN: f64 = 10.0;

/// The width of lines that say none.
const LINE: i64 = 150_000;

/// PDF lengths are 72ths of an inch.
const POINTS_PER_MM: f64 = 72.0 / 25.4;

/// How many bytes the pages of a document have at most, about.
const MOST_BYTES: usize = 200_000_000;

/// The drawings are more than a document holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the sheets are too large for one document")]
pub struct TooLarge;

/// Writes drawings, each with a title, as a PDF document. It holds ASCII only.
/// Each drawing is asked for when the one before it is written.
///
/// # Errors
///
/// Returns [`TooLarge`] if there would be more than about 200 MB. A few small
/// sheets that are used very often can be as much.
///
/// # Examples
///
/// ```
/// use nova_schematic::{Drawing, to_pdf};
///
/// let pdf = to_pdf([("Main", Drawing::default())]).unwrap();
/// assert!(pdf.starts_with("%PDF-1.4"));
/// ```
pub fn to_pdf<T: AsRef<str>>(
    drawings: impl IntoIterator<Item = (T, Drawing)>,
) -> Result<String, TooLarge> {
    let mut titles = Vec::new();
    let mut contents: Vec<String> = Vec::new();
    let mut bytes = 0;
    for (title, drawing) in drawings {
        let content = content(&drawing);
        bytes += content.len();
        if bytes > MOST_BYTES {
            return Err(TooLarge);
        }
        contents.push(content);
        titles.push(title);
    }
    Ok(document(&titles, contents))
}

/// The document with these pages.
fn document<T: AsRef<str>>(titles: &[T], contents: Vec<String>) -> String {
    let (width, height) = (PAGE.0 * POINTS_PER_MM, PAGE.1 * POINTS_PER_MM);
    let has_titles = titles.len() > 1;
    // The first objects are for all pages. Then there are two for each page,
    // and at last the list of the titles.
    let page_number = |index: usize| 4 + 2 * index;
    let titles_number = page_number(titles.len());
    let outlines = match has_titles {
        true => format!(" /Outlines {titles_number} 0 R /PageMode /UseOutlines"),
        false => String::new(),
    };
    let pages: Vec<String> = (0..titles.len())
        .map(|index| format!("{} 0 R", page_number(index)))
        .collect();

    let mut pdf = "%PDF-1.4\n".to_string();
    let mut offsets = Vec::new();
    let mut write = |object: &str| {
        offsets.push(pdf.len());
        let _ = writeln!(pdf, "{} 0 obj\n{object}\nendobj", offsets.len());
    };
    write(&format!("<< /Type /Catalog /Pages 2 0 R{outlines} >>"));
    write(&format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        pages.join(" "),
        pages.len()
    ));
    write("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
    for (index, (title, mut content)) in titles.iter().zip(contents).enumerate() {
        if has_titles {
            write_title(&mut content, title.as_ref());
        }
        write(&format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.2} {height:.2}] \
             /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
            page_number(index) + 1
        ));
        write(&format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ));
    }
    if has_titles {
        let title_number = |index: usize| titles_number + 1 + index;
        let last = titles.len() - 1;
        write(&format!(
            "<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {} >>",
            title_number(0),
            title_number(last),
            titles.len()
        ));
        for (index, title) in titles.iter().enumerate() {
            let mut links = String::new();
            if index > 0 {
                let _ = write!(links, " /Prev {} 0 R", title_number(index - 1));
            }
            if index < last {
                let _ = write!(links, " /Next {} 0 R", title_number(index + 1));
            }
            // Titles can have every letter.
            let units = title.as_ref().encode_utf16();
            let title: String = units.map(|unit| format!("{unit:04X}")).collect();
            write(&format!(
                "<< /Title <FEFF{title}> /Parent {titles_number} 0 R{links} \
                 /Dest [{} 0 R /Fit] >>",
                page_number(index)
            ));
        }
    }

    let start = pdf.len();
    let count = offsets.len() + 1;
    let _ = writeln!(pdf, "xref\n0 {count}\n0000000000 65535 f ");
    for offset in offsets {
        let _ = writeln!(pdf, "{offset:010} 00000 n ");
    }
    let _ = write!(
        pdf,
        "trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n"
    );
    pdf
}

/// The drawing operators of the page.
fn content(drawing: &Drawing) -> String {
    let (low, high) = drawing.bounds().unwrap_or_default();
    let width = (high.x.saturating_sub(low.x)) as f64 / 1e6;
    let height = (high.y.saturating_sub(low.y)) as f64 / 1e6;
    let room = (PAGE.0 - 2.0 * MARGIN, PAGE.1 - 2.0 * MARGIN);
    let scale = (room.0 / width).min(room.1 / height).min(1.0);
    let left = (PAGE.0 - width * scale) / 2.0;
    let top = (PAGE.1 - height * scale) / 2.0;
    // Where a point of the drawing is on the page, whose `y` grows upward.
    let place = |point: Point| {
        let x = left + (point.x.saturating_sub(low.x)) as f64 / 1e6 * scale;
        let y = PAGE.1 - (top + (point.y.saturating_sub(low.y)) as f64 / 1e6 * scale);
        (x * POINTS_PER_MM, y * POINTS_PER_MM)
    };
    let length = |length: i64| length as f64 / 1e6 * scale * POINTS_PER_MM;

    let mut content = format!("{:.3} w 1 J\n", length(LINE));
    let (mut last_color, mut last_width) = (None, LINE);
    for item in &drawing.items {
        let color = item.layer.color();
        if last_color != Some(color) {
            last_color = Some(color);
            let [red, green, blue] = color.map(|part| f64::from(part) / 255.0);
            let _ = writeln!(
                content,
                "{red:.3} {green:.3} {blue:.3} RG {red:.3} {green:.3} {blue:.3} rg"
            );
        }
        let width = if item.width == 0 { LINE } else { item.width };
        if width != last_width {
            last_width = width;
            let _ = writeln!(content, "{:.3} w", length(width));
        }
        match &item.figure {
            Figure::Line { from, to } => {
                let ((x1, y1), (x2, y2)) = (place(*from), place(*to));
                let _ = writeln!(content, "{x1:.2} {y1:.2} m {x2:.2} {y2:.2} l S");
            }
            Figure::Circle {
                center,
                radius,
                filled,
            } => {
                circle(&mut content, place(*center), length(*radius));
                content.push_str(if *filled { "b\n" } else { "s\n" });
            }
            Figure::Path {
                points,
                closed,
                filled,
            } => {
                for (index, point) in points.iter().enumerate() {
                    let (x, y) = place(*point);
                    let (space, operator) = if index == 0 { ("", "m") } else { (" ", "l") };
                    let _ = write!(content, "{space}{x:.2} {y:.2} {operator}");
                }
                content.push_str(match (points.is_empty(), closed, filled) {
                    (true, _, _) => "",
                    (_, _, true) => " b\n",
                    (_, true, false) => " s\n",
                    (_, false, false) => " S\n",
                });
            }
            Figure::Text {
                at,
                text,
                size,
                anchor,
                turn,
            } => {
                let text = readable(text);
                let wide = text_width(&text, *size);
                let shift = match anchor {
                    Anchor::Start => 0,
                    Anchor::Middle => wide / 2,
                    Anchor::End => wide,
                };
                let (x, y) = place(*at);
                let (shift, size) = (length(shift), length(*size));
                let text = encode(&text);
                let _ = match turn {
                    0 => {
                        let x = x - shift;
                        writeln!(
                            content,
                            "BT /F1 {size:.2} Tf {x:.2} {y:.2} Td ({text}) Tj ET"
                        )
                    }
                    _ => {
                        let (sin, cos) = (f64::from(*turn) / 1000.0).to_radians().sin_cos();
                        let (x, y) = (x - shift * cos, y - shift * sin);
                        writeln!(
                            content,
                            "BT /F1 {size:.2} Tf {cos:.4} {sin:.4} {:.4} {cos:.4} {x:.2} {y:.2} \
                             Tm ({text}) Tj ET",
                            -sin
                        )
                    }
                };
            }
        }
    }
    content
}

/// The title of a page, at its bottom right.
fn write_title(content: &mut String, title: &str) {
    const SIZE: f64 = 9.0;
    let title = readable(title);
    let wide = text_width(&title, 1000) as f64 / 1000.0 * SIZE;
    let x = (PAGE.0 - MARGIN) * POINTS_PER_MM - wide;
    let y = MARGIN / 2.0 * POINTS_PER_MM;
    let text = encode(&title);
    let _ = writeln!(
        content,
        "0 0 0 rg BT /F1 {SIZE} Tf {x:.2} {y:.2} Td ({text}) Tj ET"
    );
}

/// Four curves that look like a circle.
fn circle(content: &mut String, (x, y): (f64, f64), r: f64) {
    let k = r * 0.5523;
    let _ = writeln!(content, "{:.2} {y:.2} m", x + r);
    for [a, b, c] in [
        [(x + r, y + k), (x + k, y + r), (x, y + r)],
        [(x - k, y + r), (x - r, y + k), (x - r, y)],
        [(x - r, y - k), (x - k, y - r), (x, y - r)],
        [(x + k, y - r), (x + r, y - k), (x + r, y)],
    ] {
        let _ = writeln!(
            content,
            "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c",
            a.0, a.1, b.0, b.1, c.0, c.1
        );
    }
}

/// The text with what the font lacks written another way.
fn readable(text: &str) -> String {
    text.chars()
        .map(|character| match character {
            '\u{3a9}' | '\u{2126}' => "Ohm".to_string(),
            '\u{3bc}' => "\u{b5}".to_string(),
            ' '..='~' | '\u{a0}'..='\u{ff}' => character.to_string(),
            _ => "?".to_string(),
        })
        .collect()
}

/// Text as the inside of a PDF string.
fn encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '(' | ')' | '\\' => {
                encoded.push('\\');
                encoded.push(character);
            }
            ' '..='~' => encoded.push(character),
            _ => {
                let _ = write!(encoded, "\\{:03o}", u32::from(character));
            }
        }
    }
    encoded
}
