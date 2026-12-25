//! A drawing as an SVG picture, in millimeters.

use std::fmt::Write;

use nova_core::Point;
use nova_core::units::format_mm;

use crate::{Anchor, Drawing, Figure};

/// The empty border around the drawing.
const MARGIN: i64 = 5_000_000;

fn mm(length: i64) -> String {
    let mut text = format_mm(length);
    text.truncate(text.len() - "mm".len());
    text
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            // XML has no way to hold most control characters.
            _ if character.is_control() => escaped.push('?'),
            _ => escaped.push(character),
        }
    }
    escaped
}

/// Writes the drawing as an SVG document.
///
/// # Examples
///
/// ```
/// use nova_schematic::{Drawing, to_svg};
///
/// assert!(to_svg(&Drawing::default()).starts_with("<svg "));
/// ```
pub fn to_svg(drawing: &Drawing) -> String {
    let (low, high) = drawing.bounds().unwrap_or_default();
    let left = low.x.saturating_sub(MARGIN);
    let top = low.y.saturating_sub(MARGIN);
    let width = mm(high.x.saturating_add(MARGIN).saturating_sub(left));
    let height = mm(high.y.saturating_add(MARGIN).saturating_sub(top));
    let (left, top) = (mm(left), mm(top));

    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}mm\" height=\"{height}mm\" \
         viewBox=\"{left} {top} {width} {height}\">\n\
         <rect x=\"{left}\" y=\"{top}\" width=\"{width}\" height=\"{height}\" fill=\"#ffffff\"/>\n\
         <g stroke-width=\"0.15\" stroke-linecap=\"round\" \
         font-family=\"Helvetica, Arial, sans-serif\">\n"
    );
    let at = |point: Point| (mm(point.x), mm(point.y));
    // Figures of one layer mostly follow one another.
    let mut last_layer = None;
    let mut color = String::new();
    for item in &drawing.items {
        if last_layer != Some(item.layer) {
            last_layer = Some(item.layer);
            let [red, green, blue] = item.layer.color();
            color = format!("#{red:02x}{green:02x}{blue:02x}");
        }
        let wide = match item.width {
            0 => String::new(),
            width => format!(" stroke-width=\"{}\"", mm(width)),
        };
        // Writing to a string cannot fail.
        let _ = match &item.figure {
            Figure::Line { from, to } => {
                let ((x1, y1), (x2, y2)) = (at(*from), at(*to));
                writeln!(
                    svg,
                    "<line x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\" stroke=\"{color}\"{wide}/>"
                )
            }
            Figure::Circle {
                center,
                radius,
                filled,
            } => {
                let (x, y) = at(*center);
                let r = mm(*radius);
                let fill = if *filled { color.as_str() } else { "none" };
                writeln!(
                    svg,
                    "<circle cx=\"{x}\" cy=\"{y}\" r=\"{r}\" stroke=\"{color}\" fill=\"{fill}\"{wide}/>"
                )
            }
            Figure::Path {
                points,
                closed,
                filled,
            } => {
                let points: Vec<String> = (points.iter())
                    .map(|point| {
                        let (x, y) = at(*point);
                        format!("{x},{y}")
                    })
                    .collect();
                let name = if *closed { "polygon" } else { "polyline" };
                let fill = if *filled { color.as_str() } else { "none" };
                let points = points.join(" ");
                writeln!(
                    svg,
                    "<{name} points=\"{points}\" stroke=\"{color}\" fill=\"{fill}\"{wide}/>"
                )
            }
            Figure::Text {
                at: position,
                text,
                size,
                anchor,
                turn,
            } => {
                let (x, y) = at(*position);
                let turned = match turn {
                    0 => String::new(),
                    _ => {
                        let degrees = f64::from(*turn) / 1000.0;
                        format!(" transform=\"rotate(-{degrees} {x} {y})\"")
                    }
                };
                let size = mm(*size);
                let anchor = match anchor {
                    Anchor::Start => "start",
                    Anchor::Middle => "middle",
                    Anchor::End => "end",
                };
                let text = escape(text);
                writeln!(
                    svg,
                    "<text x=\"{x}\" y=\"{y}\" font-size=\"{size}\" fill=\"{color}\" \
                     text-anchor=\"{anchor}\"{turned}>{text}</text>"
                )
            }
        };
    }
    svg.push_str("</g>\n</svg>\n");
    svg
}
