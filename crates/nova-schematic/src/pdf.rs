//! A drawing as a one-page PDF document, for printing.
//!
//! The page is A4 landscape. The drawing keeps its true size if it fits, and
//! is shrunk to fit otherwise. Text is in Helvetica, which every reader has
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

/// Writes the drawing as a PDF document. It holds ASCII only.
///
/// # Examples
///
/// ```
/// use nova_schematic::{Drawing, to_pdf};
///
/// assert!(to_pdf(&Drawing::default()).starts_with("%PDF-1.4"));
/// ```
pub fn to_pdf(drawing: &Drawing) -> String {
    let content = content(drawing);
    let (width, height) = (PAGE.0 * POINTS_PER_MM, PAGE.1 * POINTS_PER_MM);
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.2} {height:.2}] \
             /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>"
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_string(),
        format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ),
    ];

    let mut pdf = "%PDF-1.4\n".to_string();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        let _ = writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1);
    }
    let start = pdf.len();
    let count = objects.len() + 1;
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
