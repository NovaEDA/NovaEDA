//! Drawings as a PDF document, for printing.
//!
//! Each is on a page of its own, which is the paper it is on, or else A4
//! landscape. A drawing keeps its true size if it fits, and is shrunk to fit
//! otherwise, also if it goes over the edge of its paper. If there are several,
//! each page without a title block has its title, which a reader also lists.

use std::fmt::Write;

use nova_core::paper::{Document, POINTS_PER_MM, Page, TooLarge, pdf_text, readable};
use nova_core::{Area, Point, text_width};

use crate::{Anchor, Drawing, Figure};

/// The size of a page for what is on no paper, and its margin, in millimeters.
const PAGE: (f64, f64) = (297.0, 210.0);
const MARGIN: f64 = 10.0;

/// The width of lines that say none.
const LINE: i64 = 150_000;

/// Writes drawings, each with a title, as a PDF document. It holds ASCII only.
/// The drawings are asked for one after the other.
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
    let mut document = Document::default();
    let mut drawings = drawings.into_iter().peekable();
    let mut has_titles = false;
    while let Some((title, drawing)) = drawings.next() {
        has_titles |= drawings.peek().is_some();
        let mm = |length: i64| length as f64 / 1e6;
        let size = drawing.paper.map_or(PAGE, |Area { from, to }| {
            (mm(to.x - from.x), mm(to.y - from.y))
        });
        let mut page = Page {
            title: title.as_ref().to_string(),
            size,
            content: content(&drawing, size),
            overlays: Vec::new(),
        };
        if has_titles && drawing.paper.is_none() {
            page.write_title(MARGIN);
        }
        document.add(page)?;
    }
    Ok(document.write())
}

/// The drawing operators of a page of this size.
fn content(drawing: &Drawing, page: (f64, f64)) -> String {
    let (low, high) = drawing.bounds().unwrap_or_default();
    let width = (high.x.saturating_sub(low.x)) as f64 / 1e6;
    let height = (high.y.saturating_sub(low.y)) as f64 / 1e6;
    let margin = drawing.paper.map_or(MARGIN, |_| 0.0);
    let room = (page.0 - 2.0 * margin, page.1 - 2.0 * margin);
    let scale = (room.0 / width).min(room.1 / height).min(1.0);
    let left = (page.0 - width * scale) / 2.0;
    let top = (page.1 - height * scale) / 2.0;
    // Where a point of the drawing is on the page, whose `y` grows upward.
    let place = |point: Point| {
        let x = left + (point.x.saturating_sub(low.x)) as f64 / 1e6 * scale;
        let y = page.1 - (top + (point.y.saturating_sub(low.y)) as f64 / 1e6 * scale);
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
                let text = pdf_text(&text);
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
