//! The lines and curves of the files of other programs.

use nova_core::{Align, Contour, Ink, InkShape, Point, Shape, Text, beside};

use super::build::{length, point};

/// A point in millimeters, in the directions of the file it is from.
pub(super) type Spot = (f64, f64);

/// The line of a drawing.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Curve {
    /// Straight pieces from each spot to the next.
    Open(Vec<Spot>),
    /// The same, and back to the first spot.
    Closed(Vec<Spot>),
    /// From the first spot over the second to the third.
    Arc([Spot; 3]),
    Circle {
        center: Spot,
        radius: f64,
    },
}

impl Curve {
    /// The arc from `start` to `end` that turns by `degrees` on its way,
    /// counter-clockwise where `y` grows upward.
    pub(super) fn by_angle(start: Spot, end: Spot, degrees: f64) -> Curve {
        match middle_by_angle(start, end, degrees) {
            Some(middle) => Curve::Arc([start, middle, end]),
            None => Curve::Open(vec![start, end]),
        }
    }

    /// The curve in the directions of Nova, where `y` grows downward, if it
    /// grows upward in the file.
    pub(super) fn downward(self) -> Curve {
        self.map(|(x, y)| (x, -y))
    }

    /// The curve with every spot moved, turned or mirrored.
    pub(super) fn map(self, place: impl Fn(Spot) -> Spot) -> Curve {
        match self {
            Curve::Open(spots) => Curve::Open(spots.into_iter().map(place).collect()),
            Curve::Closed(spots) => Curve::Closed(spots.into_iter().map(place).collect()),
            Curve::Arc(spots) => Curve::Arc(spots.map(place)),
            Curve::Circle { center, radius } => Curve::Circle {
                center: place(center),
                radius,
            },
        }
    }

    /// The points between the straight pieces that the curve is shown with.
    pub(super) fn points(&self) -> Vec<Point> {
        match self {
            Curve::Open(spots) => spots.iter().map(|spot| point(*spot)).collect(),
            Curve::Arc(spots) => {
                let [from, over, to] = spots.map(point);
                nova_core::arc_points(from, over, to)
            }
            Curve::Closed(_) | Curve::Circle { .. } => {
                let mut points = self.contour().map_or(Vec::new(), |line| line.points());
                points.extend(points.first().copied());
                points
            }
        }
    }

    /// The closed line that the curve is, if it is one. Corners that are the
    /// same as the one before are left out.
    pub(super) fn contour(&self) -> Option<Contour> {
        match self {
            Curve::Circle { center, radius } => {
                let radius = length(*radius);
                (radius > 0).then(|| Contour::circle(point(*center), radius))
            }
            Curve::Closed(spots) => {
                let mut points: Vec<Point> = spots.iter().map(|spot| point(*spot)).collect();
                points.dedup();
                while points.len() > 1 && points.first() == points.last() {
                    points.pop();
                }
                (points.len() > 2).then(|| Contour::polygon(points))
            }
            Curve::Open(_) | Curve::Arc(_) => None,
        }
    }

    /// Adds the curve to the drawing of a symbol.
    pub(super) fn add_to_symbol(&self, filled: bool, shapes: &mut Vec<Shape>) {
        match (self, self.contour()) {
            (Curve::Circle { center, radius }, Some(_)) => shapes.push(Shape::Circle {
                at: point(*center),
                radius: length(*radius),
                filled,
            }),
            (_, Some(contour)) => shapes.push(match contour.as_rectangle() {
                Some(area) if !filled => Shape::Box {
                    from: area.from,
                    to: area.to,
                },
                _ => Shape::Polygon { contour, filled },
            }),
            (Curve::Arc(spots), None) => {
                let [from, over, to] = spots.map(point);
                shapes.push(Shape::Arc { from, over, to });
            }
            (_, None) => {
                let points = self.points();
                shapes.extend(lines(&points).map(|(from, to)| Shape::Stroke { from, to }));
            }
        }
    }

    /// Adds the curve to what is drawn with a pen of a width.
    pub(super) fn add_ink(&self, width: i64, filled: bool, ink: &mut Vec<Ink>) {
        /// The width of a line that the file gives none.
        const LINE: i64 = 120_000;
        let pen = if width > 0 { width } else { LINE };
        let mut add = |shape: InkShape| {
            let width = if shape.is_filled() { width.max(0) } else { pen };
            ink.push(Ink { shape, width });
        };
        match (self, self.contour()) {
            (Curve::Circle { center, radius }, Some(_)) => add(InkShape::Circle {
                at: point(*center),
                radius: length(*radius),
                filled,
            }),
            (_, Some(contour)) => add(InkShape::Polygon { contour, filled }),
            (Curve::Arc(spots), None) => {
                let [from, over, to] = spots.map(point);
                add(InkShape::Arc { from, over, to });
            }
            (_, None) => {
                for (from, to) in lines(&self.points()) {
                    add(InkShape::Line { from, to });
                }
            }
        }
    }
}

/// The same place in millimeters.
pub(super) fn spot(point: Point) -> Spot {
    (point.x as f64 / 1e6, point.y as f64 / 1e6)
}

/// The lines between points that follow one another, without those that have no
/// length.
pub(super) fn lines(points: &[Point]) -> impl Iterator<Item = (Point, Point)> {
    let ends = points.windows(2).map(|ends| (ends[0], ends[1]));
    ends.filter(|(from, to)| from != to)
}

/// A point on the way of the arc from `start` to `end` that turns by
/// `degrees`, or `None` if it does not turn.
fn middle_by_angle(start: Spot, end: Spot, degrees: f64) -> Option<Spot> {
    let half = (degrees / 2.0).to_radians();
    if degrees == 0.0 || half.sin().abs() < 1e-6 {
        return None;
    }
    // The middle of the arc is this far to the right of the straight way.
    let (dx, dy) = (end.0 - start.0, end.1 - start.1);
    let bulge = (half / 2.0).tan() / 2.0;
    Some((
        (start.0 + end.0) / 2.0 + dy * bulge,
        (start.1 + end.1) / 2.0 - dx * bulge,
    ))
}

/// A curve with two control points, in eight pieces.
pub(super) fn bezier([a, b, c, d]: [Spot; 4]) -> Curve {
    let spots = (0..=8).map(|step| {
        let t = f64::from(step) / 8.0;
        let s = 1.0 - t;
        let mix = |a: f64, b: f64, c: f64, d: f64| {
            s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d
        };
        (mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1))
    });
    Curve::Open(spots.collect())
}

/// Which part of a text is at its position, seen from top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rise {
    Top,
    Middle,
    Bottom,
}

impl Rise {
    /// The text at the same place as Nova has it: in the middle of its first
    /// line.
    pub(super) fn of(self, text: Text) -> Text {
        let others = text.text.matches('\n').count() as i64;
        let others = text.pitch().saturating_mul(others);
        let up = match self {
            Rise::Top => -text.size / 2,
            Rise::Middle => others / 2,
            Rise::Bottom => others.saturating_add(text.size / 2),
        };
        Text {
            at: beside(text.at, text.turn, 0, up.saturating_neg()),
            ..text
        }
    }
}

/// A text, unless there is nothing to read or it stands for something else,
/// such as `${REFERENCE}`.
pub(super) fn text(says: &str, at: Spot, align: Align, size: f64, turn: u32) -> Option<Text> {
    let text = super::build::clean_lines(says);
    let size = length(size);
    let is_text = size > 0 && !text.trim().is_empty() && !text.contains("${");
    is_text.then(|| Text {
        text,
        at: point(at),
        align,
        size,
        turn,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_near(a: Spot, b: Spot) -> bool {
        (a.0 - b.0).hypot(a.1 - b.1) < 1e-9
    }

    #[test]
    fn an_arc_by_angle_turns_counter_clockwise() {
        let middle = |start, end, degrees| middle_by_angle(start, end, degrees).unwrap();
        let slant = 0.5_f64.sqrt();
        // A quarter from the right of the origin to above it.
        assert!(is_near(
            middle((1.0, 0.0), (0.0, 1.0), 90.0),
            (slant, slant)
        ));
        // The other way the center is on the other side.
        let other = (1.0 - slant, 1.0 - slant);
        assert!(is_near(middle((1.0, 0.0), (0.0, 1.0), -90.0), other));
        // Three quarters stay on the first circle's other part.
        assert!(is_near(
            middle((0.0, 1.0), (1.0, 0.0), 270.0),
            (-slant, -slant)
        ));
        assert_eq!(middle_by_angle((0.0, 0.0), (1.0, 0.0), 0.0), None);
        assert_eq!(middle_by_angle((0.0, 0.0), (1.0, 0.0), 360.0), None);
    }

    #[test]
    fn a_closed_line_has_no_corner_twice() {
        let (a, b, c) = ((0.0, 0.0), (1.0, 0.0), (0.0, 1.0));
        let contour = Curve::Closed(vec![a, a, b, c, c, a]).contour().unwrap();
        assert_eq!(contour.points(), [a, b, c].map(point));
        assert_eq!(Curve::Closed(vec![a, b, a]).contour(), None);
    }
}
