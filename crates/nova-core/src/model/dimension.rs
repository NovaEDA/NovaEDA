//! Sizes that are written on a board, with the lines that show what they are
//! the size of.

use crate::units::{Point, format_mm};
use crate::{Align, Ink, InkShape, Plane, Text, beside, distance};

/// What a dimension measures between its two points.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Measure {
    /// How far they are apart from left to right.
    #[default]
    Level,
    /// How far they are apart from top to bottom.
    Upright,
    /// How far they are apart in a straight line.
    Direct,
    /// The radius of a circle, from its middle to its edge.
    Radius,
    /// The width of a circle, given by its middle and a point on its edge.
    Diameter,
}

impl Measure {
    /// All of them.
    pub const ALL: [Measure; 5] = [
        Measure::Level,
        Measure::Upright,
        Measure::Direct,
        Measure::Radius,
        Measure::Diameter,
    ];

    /// Its name, as in a file.
    pub fn as_str(self) -> &'static str {
        match self {
            Measure::Level => "level",
            Measure::Upright => "upright",
            Measure::Direct => "direct",
            Measure::Radius => "radius",
            Measure::Diameter => "diameter",
        }
    }

    /// Whether it is about a circle.
    pub fn is_round(self) -> bool {
        matches!(self, Measure::Radius | Measure::Diameter)
    }
}

/// A size that is written on a board. What it says follows from its points.
#[derive(Debug, Clone, PartialEq)]
pub struct Dimension {
    /// Where it is drawn, which is not in copper.
    pub plane: Plane,
    /// What it measures.
    pub measure: Measure,
    /// One end of what is measured, or the middle of a circle.
    pub from: Point,
    /// The other end, or a point on the edge of the circle.
    pub to: Point,
    /// How far its line is from `from`: below it, to the right of it, or for
    /// a direct one to the right as seen from `to`. That of a circle goes on
    /// so far past the edge.
    pub away: i64,
    /// The height of its capital letters, more than zero.
    pub size: i64,
    /// The width of its lines, more than zero.
    pub width: i64,
}

impl Dimension {
    /// What it measures, in nanometers.
    pub fn length(&self) -> i64 {
        let whole = |length: u64| i64::try_from(length).unwrap_or(i64::MAX);
        let straight = distance(self.from, self.to).round() as i64;
        match self.measure {
            Measure::Level => whole(self.from.x.abs_diff(self.to.x)),
            Measure::Upright => whole(self.from.y.abs_diff(self.to.y)),
            Measure::Direct | Measure::Radius => straight,
            Measure::Diameter => straight.saturating_mul(2),
        }
    }

    /// What it says, in millimeters with at most three places.
    pub fn text(&self) -> String {
        let rounded = self.length().saturating_add(500) / 1000 * 1000;
        let number = format_mm(rounded);
        let number = number.trim_end_matches("mm");
        match self.measure {
            Measure::Radius => format!("R{number}"),
            Measure::Diameter => format!("\u{2300}{number}"),
            _ => number.to_string(),
        }
    }

    /// The ends of its line.
    pub fn line(&self) -> (Point, Point) {
        let (from, to, away) = (self.from, self.to, self.away);
        match self.measure {
            Measure::Level => {
                let y = from.y.saturating_add(away);
                (Point { x: from.x, y }, Point { x: to.x, y })
            }
            Measure::Upright => {
                let x = from.x.saturating_add(away);
                (Point { x, y: from.y }, Point { x, y: to.y })
            }
            Measure::Direct => {
                let (x, y) = way(from, to);
                let aside = |point| past(point, (-y, x), away);
                (aside(from), aside(to))
            }
            Measure::Radius => (from, past(to, way(from, to), away.max(0))),
            Measure::Diameter => {
                let opposite = Point {
                    x: from.x.saturating_mul(2).saturating_sub(to.x),
                    y: from.y.saturating_mul(2).saturating_sub(to.y),
                };
                (opposite, past(to, way(from, to), away.max(0)))
            }
        }
    }

    /// How far its line has to be from its first point to go through another
    /// one.
    pub fn away_at(&self, point: Point) -> i64 {
        let right = point.x.saturating_sub(self.from.x);
        let below = point.y.saturating_sub(self.from.y);
        match self.measure {
            Measure::Level => below,
            Measure::Upright => right,
            Measure::Direct => {
                let (x, y) = way(self.from, self.to);
                (below as f64 * x - right as f64 * y).round() as i64
            }
            Measure::Radius | Measure::Diameter => {
                let past = distance(self.from, point) - distance(self.from, self.to);
                past.round().max(0.0) as i64
            }
        }
    }

    /// The lines and the text that it is drawn with.
    pub fn inks(&self) -> Vec<Ink> {
        let (from, to) = self.line();
        let along = way(from, to);
        let back = (-along.0, -along.1);
        let mut lines = vec![(from, to)];
        let text = if self.measure.is_round() {
            self.arrow(self.to, along, &mut lines);
            if self.measure == Measure::Diameter {
                self.arrow(from, back, &mut lines);
            }
            let is_left = along.0 < 0.0;
            let sideways = if is_left { -1.0 } else { 1.0 };
            let align = if is_left { Align::Right } else { Align::Left };
            self.written(past(to, (sideways, 0.0), self.size / 2), align)
        } else {
            for (point, end) in [(self.from, from), (self.to, to)] {
                let gap = self.size / 2;
                if distance(point, end) > gap as f64 {
                    let aside = way(point, end);
                    lines.push((past(point, aside, gap), past(end, aside, gap)));
                }
            }
            let has_room = distance(from, to) > 4.0 * self.size as f64;
            for (end, out) in [(from, back), (to, along)] {
                if has_room {
                    self.arrow(end, out, &mut lines);
                } else {
                    // They point at what is measured from outside.
                    self.arrow(end, (-out.0, -out.1), &mut lines);
                    lines.push((end, past(end, out, 2 * self.size)));
                }
            }
            let middle = Point {
                x: from.x / 2 + to.x / 2,
                y: from.y / 2 + to.y / 2,
            };
            let angle = (-along.1).atan2(along.0).to_degrees() * 1000.0;
            let turn = (angle.round() as i64).rem_euclid(360_000) as u32;
            let mut text = self.written(middle, Align::Middle).turned(turn, false);
            let above = self.size / 2 + self.size / 5 * 2 + self.width;
            text.at = beside(middle, text.turn, 0, above.saturating_neg());
            text
        };
        let width = self.width;
        let lines = lines
            .into_iter()
            .map(|(from, to)| InkShape::Line { from, to });
        lines
            .chain([InkShape::Text(text)])
            .map(|shape| Ink { shape, width })
            .collect()
    }

    fn written(&self, at: Point, align: Align) -> Text {
        Text {
            text: self.text(),
            at,
            align,
            size: self.size,
            turn: 0,
        }
    }

    /// Adds the two lines of an arrow whose tip is at `tip`.
    fn arrow(&self, tip: Point, (x, y): (f64, f64), lines: &mut Vec<(Point, Point)>) {
        for side in [0.3, -0.3] {
            let end = past(tip, (-x - side * y, -y + side * x), self.size);
            lines.push((tip, end));
        }
    }

    /// The dimension that far from where it was.
    pub fn moved(&self, by: Point) -> Self {
        self.map(|point| Point {
            x: point.x.saturating_add(by.x),
            y: point.y.saturating_add(by.y),
        })
    }

    fn map(&self, point: impl Fn(Point) -> Point) -> Self {
        Dimension {
            from: point(self.from),
            to: point(self.to),
            ..self.clone()
        }
    }

    /// The dimension turned about a point. By a quarter turn a level one gets
    /// upright.
    pub fn turned(&self, about: Point, turn: u32) -> Self {
        let turned = self.map(|point| {
            let (x, y) = (
                point.x.saturating_sub(about.x),
                point.y.saturating_sub(about.y),
            );
            beside(about, turn, x, y)
        });
        let (measure, away) = match (self.measure, turn) {
            (Measure::Level, 90_000) => (Measure::Upright, self.away),
            (Measure::Level, 270_000) => (Measure::Upright, self.away.saturating_neg()),
            (Measure::Upright, 90_000) => (Measure::Level, self.away.saturating_neg()),
            (Measure::Upright, 270_000) => (Measure::Level, self.away),
            (Measure::Level | Measure::Upright, 180_000) => {
                (self.measure, self.away.saturating_neg())
            }
            _ => (self.measure, self.away),
        };
        Dimension {
            measure,
            away,
            ..turned
        }
    }

    /// The dimension mirrored left to right about an upright line at `x`.
    pub fn mirrored(&self, x: i64) -> Self {
        let mirrored = self.map(|point| Point {
            x: x.saturating_mul(2).saturating_sub(point.x),
            y: point.y,
        });
        let away = match self.measure {
            Measure::Upright | Measure::Direct => self.away.saturating_neg(),
            _ => self.away,
        };
        Dimension { away, ..mirrored }
    }
}

/// The way from one point to another, one long. It is to the right if they are
/// the same.
fn way(from: Point, to: Point) -> (f64, f64) {
    let part = |a: i64, b: i64| (i128::from(a) - i128::from(b)) as f64;
    let (x, y) = (part(to.x, from.x), part(to.y, from.y));
    match x.hypot(y) {
        0.0 => (1.0, 0.0),
        length => (x / length, y / length),
    }
}

/// The point that is so far from another one.
fn past(point: Point, (x, y): (f64, f64), far: i64) -> Point {
    Point {
        x: (point.x).saturating_add((x * far as f64).round() as i64),
        y: (point.y).saturating_add((y * far as f64).round() as i64),
    }
}
