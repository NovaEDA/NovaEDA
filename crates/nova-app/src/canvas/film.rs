//! How the copper, the holes and the ink of footprints and boards look.

use eframe::egui::{self, Color32, Pos2, Shape, Stroke};
use nova_core::{Align, Layer, Point, Side, Text, beside};
use nova_layout::{Blob, Figure, Film, Mark, letters};

use super::{View, fill, write};

/// What is around the copper.
pub(crate) const BOARD: Color32 = Color32::from_rgb(0x10, 0x18, 0x22);

/// The color of the edge of a hole.
const RIM: Color32 = Color32::from_rgb(0x8a, 0x98, 0xa6);

/// How high letters have to be on the screen for each of them to be shown.
const SMALLEST: f32 = 3.0;

/// The colors of the layers inside of a board, which are used again after
/// the last one.
const INNER: [Color32; 8] = [
    Color32::from_rgb(0x7f, 0xc8, 0x7f),
    Color32::from_rgb(0xce, 0x7d, 0x2c),
    Color32::from_rgb(0x4f, 0xcb, 0xcb),
    Color32::from_rgb(0xdb, 0x62, 0x8b),
    Color32::from_rgb(0xa7, 0xa5, 0xc6),
    Color32::from_rgb(0x28, 0xb0, 0x8a),
    Color32::from_rgb(0x9a, 0x6f, 0xd6),
    Color32::from_rgb(0xb8, 0xc0, 0x4a),
];

/// The color of what is on a film, and that of what is selected there.
pub(crate) fn mark_color(film: Film, selected: bool) -> Color32 {
    let color = match film {
        Film::Fill(layer) | Film::Zone(layer) | Film::Barred(layer) => {
            return mark_color(Film::Copper(layer), selected);
        }
        Film::Copper(Layer::Top) => Color32::from_rgb(0xc8, 0x34, 0x34),
        Film::Copper(Layer::Bottom) => Color32::from_rgb(0x4d, 0x7f, 0xc4),
        Film::Copper(Layer::Inner(number)) => {
            INNER[usize::from(number).saturating_sub(1) % INNER.len()]
        }
        Film::Thru => Color32::from_rgb(0xb8, 0x98, 0x38),
        Film::Drill => return BOARD,
        Film::Ink(Side::Top) => Color32::from_rgb(0xe6, 0xe2, 0xc4),
        Film::Ink(Side::Bottom) => Color32::from_rgb(0xd8, 0xa2, 0x98),
        Film::Courtyard(Side::Top) => Color32::from_rgb(0xe0, 0x40, 0xc8),
        Film::Courtyard(Side::Bottom) => Color32::from_rgb(0x40, 0xc8, 0xe0),
        Film::Note => Color32::from_rgb(0x9a, 0xa6, 0xb4),
        Film::Edge => Color32::from_rgb(0xf0, 0xe0, 0x50),
        Film::Air => Color32::from_rgb(0xd8, 0xe4, 0xf0),
        Film::Number(_) if selected => return BOARD,
        Film::Number(_) => return Color32::WHITE,
    };
    match selected {
        true => color.lerp_to_gamma(Color32::WHITE, 0.65),
        false => color,
    }
}

/// Shows marks, as they are in a library, by themselves.
pub(crate) fn paint_marks(painter: &egui::Painter, view: &View, marks: &[Mark]) {
    for mark in marks {
        let color = mark_color(mark.film, false);
        paint_mark(painter, view, mark, Point::default(), color);
    }
}

/// Shows a mark, moved by so much, if it is in sight.
pub(crate) fn paint_mark(
    painter: &egui::Painter,
    view: &View,
    mark: &Mark,
    by: Point,
    color: Color32,
) {
    let mut area = mark.area();
    for corner in [&mut area.from, &mut area.to] {
        corner.x = corner.x.saturating_add(by.x);
        corner.y = corner.y.saturating_add(by.y);
    }
    let area = egui::Rect::from_two_pos(view.to_screen(area.from), view.to_screen(area.to));
    if area.expand(2.0).intersects(view.rect) {
        paint_figure(painter, view, mark, by, color);
    }
}

/// Shows a mark that is in sight, moved by so much.
pub(crate) fn paint_figure(
    painter: &egui::Painter,
    view: &View,
    mark: &Mark,
    by: Point,
    color: Color32,
) {
    let at = |point: Point| {
        view.to_screen(Point {
            x: point.x.saturating_add(by.x),
            y: point.y.saturating_add(by.y),
        })
    };
    match &mark.figure {
        Figure::Blob(blob) => {
            let rim = match mark.film {
                Film::Drill => Stroke::new(1.0, RIM),
                _ => Stroke::NONE,
            };
            paint_blob(painter, view, blob, color, rim, at);
        }
        Figure::Path {
            points,
            closed,
            filled,
            width,
        } => {
            if *filled {
                fill(painter, color, &[points], at);
            }
            let stroke = Stroke::new(view.length(*width).max(1.0), color);
            let points = points.iter().map(|point| at(*point)).collect();
            painter.add(match closed {
                true => Shape::closed_line(points, stroke),
                false => Shape::line(points, stroke),
            });
        }
        Figure::Text(text) => paint_text(painter, view, text, color, at),
        Figure::Letters { text, width, .. } => {
            let stroke = Stroke::new(view.length(*width).max(1.0), color);
            if view.length(text.size) < SMALLEST {
                // Too small to be read.
                let [from, to, ..] = text.corners();
                let middle = |corner| beside(corner, text.turn, 0, text.size / 2);
                painter.line_segment([at(middle(from)), at(middle(to))], stroke);
                return;
            }
            for line in letters(text) {
                painter.add(Shape::line(line.into_iter().map(at).collect(), stroke));
            }
        }
    }
}

fn paint_blob(
    painter: &egui::Painter,
    view: &View,
    blob: &Blob,
    color: Color32,
    rim: Stroke,
    at: impl Fn(Point) -> Pos2 + Copy,
) {
    let radius = view.length(blob.radius);
    match blob.core[..] {
        [middle] => {
            painter.circle(at(middle), radius.max(0.5), color, rim);
            return;
        }
        // Too thin for its ends to be seen as round.
        [from, to] if radius < 1.0 => {
            let stroke = Stroke::new((2.0 * radius).max(1.0), color);
            painter.line_segment([at(from), at(to)], stroke);
            return;
        }
        _ => {}
    }
    let error = 0.2 / f64::from(view.length(1_000_000)) * 1e6;
    let is_convex = blob.is_convex();
    for edge in blob.outlines(error, false) {
        if is_convex {
            let edge = edge.into_iter().map(at).collect();
            painter.add(Shape::convex_polygon(edge, color, rim));
        } else {
            fill(painter, color, &[edge], at);
        }
    }
}

fn paint_text(
    painter: &egui::Painter,
    view: &View,
    text: &Text,
    color: Color32,
    at: impl Fn(Point) -> Pos2,
) {
    let left = match text.align {
        Align::Left => 0.0,
        Align::Middle => 0.5,
        Align::Right => 1.0,
    };
    // The middle of the capital letters is at its position.
    let foot = beside(text.at, text.turn, 0, text.size / 2);
    let size = view.length(text.line_size());
    write(painter, at(foot), &text.text, size, left, text.turn, color);
}
