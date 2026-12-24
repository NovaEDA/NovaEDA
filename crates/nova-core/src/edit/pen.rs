//! Drawing a figure click by click.

use crate::geometry::{Align, Contour, InkShape, Text};
use crate::units::Point;

/// What a [`Pen`] draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PenKind {
    /// Straight lines, each from the end of the one before, until a click
    /// where the last one ended.
    Line,
    /// Parts of circles: a click at one end, one at the other and one between
    /// them.
    Arc,
    /// Circles: a click in the middle and one at the edge.
    Circle,
    /// Rectangles: a click at one corner and one at the opposite one.
    Box,
    /// Closed lines: a click at each corner, and one more at the first or the
    /// last of them.
    Polygon,
    /// Texts: one click.
    Text,
}

impl PenKind {
    /// Every kind.
    pub const ALL: [PenKind; 6] = [
        PenKind::Line,
        PenKind::Arc,
        PenKind::Circle,
        PenKind::Box,
        PenKind::Polygon,
        PenKind::Text,
    ];
}

/// A tool that draws figures, with the points of the one it has begun.
///
/// # Examples
///
/// ```
/// use nova_core::{InkShape, Pen, PenKind, Point};
///
/// let mut pen = Pen::new(PenKind::Line, 1_000_000);
/// let (from, to) = (Point::default(), Point { x: 5, y: 0 });
/// assert_eq!(pen.click(from), None);
/// assert_eq!(pen.click(to), Some(InkShape::Line { from, to }));
/// // The next line goes on from there.
/// assert_eq!(pen.begun(), [to]);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pen {
    kind: PenKind,
    points: Vec<Point>,
    /// The height of the letters of texts.
    size: i64,
}

impl Pen {
    /// A pen that has begun nothing. `size` is the height of the letters it
    /// writes.
    pub fn new(kind: PenKind, size: i64) -> Self {
        Pen {
            kind,
            points: Vec::new(),
            size,
        }
    }

    /// What it draws.
    pub fn kind(&self) -> PenKind {
        self.kind
    }

    /// The points of the figure that is begun.
    pub fn begun(&self) -> &[Point] {
        &self.points
    }

    /// Sets a point. Returns the figure if that was its last one.
    pub fn click(&mut self, at: Point) -> Option<InkShape> {
        let last = self.points.last().copied();
        match self.kind {
            // A second click in one place ends the lines.
            PenKind::Line if last == Some(at) => {
                self.points.clear();
                return None;
            }
            PenKind::Polygon if last == Some(at) || self.points.first() == Some(&at) => {
                let points = std::mem::take(&mut self.points);
                return (points.len() > 2).then(|| InkShape::Polygon {
                    contour: Contour::polygon(points),
                    filled: false,
                });
            }
            _ => {}
        }
        let shape = self.shape(at);
        match (&shape, self.kind) {
            (None, PenKind::Circle | PenKind::Box) if !self.points.is_empty() => {
                // One without an inside is not drawn; back where it began it
                // is given up.
                if last == Some(at) {
                    self.points.clear();
                }
            }
            (None, PenKind::Arc) if last == Some(at) => self.points.clear(),
            (None, _) => self.points.push(at),
            (Some(_), PenKind::Line) => self.points = vec![at],
            (Some(_), _) => self.points.clear(),
        }
        shape
    }

    /// The figure that a click at this point would end.
    fn shape(&self, at: Point) -> Option<InkShape> {
        Some(match (self.kind, &self.points[..]) {
            (PenKind::Line, &[from]) => InkShape::Line { from, to: at },
            (PenKind::Arc, &[from, to]) => InkShape::Arc { from, over: at, to },
            (PenKind::Circle, &[center]) => {
                let (x, y) = (at.x.abs_diff(center.x), at.y.abs_diff(center.y));
                let radius = (x as f64).hypot(y as f64).round() as i64;
                (radius > 0).then_some(InkShape::Circle {
                    at: center,
                    radius,
                    filled: false,
                })?
            }
            (PenKind::Box, &[from]) => {
                (from.x != at.x && from.y != at.y).then(|| InkShape::Polygon {
                    contour: Contour::rectangle(from, at),
                    filled: false,
                })?
            }
            (PenKind::Text, _) => InkShape::Text(Text {
                text: "Text".into(),
                at,
                align: Align::Middle,
                size: self.size,
                turn: 0,
            }),
            _ => return None,
        })
    }

    /// What to show while the pointer is at a point: the figure as it would
    /// be, or the lines to the points that are there.
    pub fn preview(&self, cursor: Point) -> Vec<InkShape> {
        if let Some(shape) = self.shape(cursor) {
            return vec![shape];
        }
        let ends = self.points.iter().copied().chain([cursor]);
        let ends: Vec<Point> = ends.collect();
        let lines = ends.windows(2).map(|ends| InkShape::Line {
            from: ends[0],
            to: ends[1],
        });
        lines.collect()
    }

    /// Gives up the figure that is begun. Returns whether there was one.
    pub fn cancel(&mut self) -> bool {
        !std::mem::take(&mut self.points).is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i64, y: i64) -> Point {
        Point { x, y }
    }

    fn draw(kind: PenKind, points: &[Point]) -> (Vec<InkShape>, Pen) {
        let mut pen = Pen::new(kind, 7);
        let shapes = points.iter().filter_map(|point| pen.click(*point));
        (shapes.collect(), pen)
    }

    #[test]
    fn each_kind_takes_its_clicks() {
        let (from, over, to) = (at(0, 0), at(5, 5), at(10, 0));
        let (shapes, pen) = draw(PenKind::Arc, &[from, to, over]);
        assert_eq!(shapes, [InkShape::Arc { from, over, to }]);
        assert!(pen.begun().is_empty());
        let (shapes, _) = draw(PenKind::Circle, &[from, at(3, 4)]);
        let circle = InkShape::Circle {
            at: from,
            radius: 5,
            filled: false,
        };
        assert_eq!(shapes, [circle]);
        let (shapes, _) = draw(PenKind::Polygon, &[from, over, to, from]);
        let contour = Contour::polygon([from, over, to]);
        let filled = false;
        assert_eq!(shapes, [InkShape::Polygon { contour, filled }]);
        let (shapes, _) = draw(PenKind::Text, &[over]);
        assert!(matches!(&shapes[..], [InkShape::Text(text)] if text.at == over && text.size == 7));
    }

    #[test]
    fn a_figure_without_an_inside_is_not_drawn() {
        // Level with the first corner, then at a proper place.
        let (shapes, _) = draw(PenKind::Box, &[at(0, 0), at(5, 0), at(5, 5)]);
        assert_eq!(shapes.len(), 1);
        for kind in [PenKind::Box, PenKind::Circle, PenKind::Line] {
            let (shapes, pen) = draw(kind, &[at(1, 1), at(1, 1)]);
            assert!(shapes.is_empty() && pen.begun().is_empty(), "{kind:?}");
        }
        let (shapes, pen) = draw(PenKind::Polygon, &[at(0, 0), at(5, 0), at(5, 0)]);
        assert!(shapes.is_empty() && pen.begun().is_empty());
    }

    #[test]
    fn what_is_begun_is_shown_and_can_be_given_up() {
        let (_, mut pen) = draw(PenKind::Polygon, &[at(0, 0), at(5, 0)]);
        assert_eq!(pen.preview(at(5, 5)).len(), 2);
        assert!(pen.cancel() && !pen.cancel());
        assert!(pen.preview(at(5, 5)).is_empty());
    }
}
