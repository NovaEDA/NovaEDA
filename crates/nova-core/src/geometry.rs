//! Figures that symbols, footprints and boards are drawn with.

use crate::text::text_width;
use crate::units::Point;

/// How far the straight pieces of a curve may be from it, in nanometers.
const ERROR: f64 = 5_000.0;

/// Width and height in nanometers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Size {
    /// Extent along `x`.
    pub width: i64,
    /// Extent along `y`.
    pub height: i64,
}

/// A rectangle between two corners.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Area {
    /// One corner.
    pub from: Point,
    /// The opposite corner.
    pub to: Point,
}

impl Area {
    /// The smallest rectangle around the points, from the top left to the
    /// bottom right, or `None` if there are none.
    pub fn around(points: impl IntoIterator<Item = Point>) -> Option<Area> {
        let points = points.into_iter().map(|point| (point, point));
        let (from, to) = points.reduce(|(low, high), (a, b)| {
            let low = Point {
                x: low.x.min(a.x),
                y: low.y.min(a.y),
            };
            let high = Point {
                x: high.x.max(b.x),
                y: high.y.max(b.y),
            };
            (low, high)
        })?;
        Some(Area { from, to })
    }
}

/// A corner of a [`Contour`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Corner {
    /// Where it is.
    pub at: Point,
    /// A point that the way to the next corner leads over in an arc. Without
    /// one the way is straight.
    pub over: Option<Point>,
}

/// A closed line of straight and round pieces. The last corner leads back to
/// the first one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contour {
    /// The corners in their order, in either direction.
    pub corners: Vec<Corner>,
}

impl Contour {
    /// A contour with straight sides.
    pub fn polygon(points: impl IntoIterator<Item = Point>) -> Self {
        let corners = points.into_iter().map(|at| Corner { at, over: None });
        Contour {
            corners: corners.collect(),
        }
    }

    /// The rectangle between two corners.
    pub fn rectangle(from: Point, to: Point) -> Self {
        let second = Point { x: to.x, y: from.y };
        let last = Point { x: from.x, y: to.y };
        Contour::polygon([from, second, to, last])
    }

    /// A circle, as two halves.
    pub fn circle(at: Point, radius: i64) -> Self {
        let beside = |x: i64, y: i64| Point {
            x: at.x.saturating_add(x),
            y: at.y.saturating_add(y),
        };
        let half = |x: i64, over: i64| Corner {
            at: beside(x, 0),
            over: Some(beside(0, over)),
        };
        Contour {
            corners: vec![half(radius, radius), half(-radius, -radius)],
        }
    }

    /// The edge of a line that is drawn with a round pen of a width.
    pub fn stroke(from: Point, to: Point, width: i64) -> Self {
        let part = |a: i64, b: i64| (i128::from(a) - i128::from(b)) as f64;
        let (dx, dy) = (part(to.x, from.x), part(to.y, from.y));
        let length = dx.hypot(dy);
        if length == 0.0 {
            return Contour::circle(from, width / 2);
        }
        let (along, beside) = (dx / length, dy / length);
        let half = width as f64 / 2.0;
        let by = |point: Point, x: f64, y: f64| Point {
            x: point.x.saturating_add((x * half).round() as i64),
            y: point.y.saturating_add((y * half).round() as i64),
        };
        let straight = |at| Corner { at, over: None };
        let round = |at, over| Corner {
            at,
            over: Some(over),
        };
        let corners = vec![
            straight(by(from, beside, -along)),
            round(by(to, beside, -along), by(to, along, beside)),
            straight(by(to, -beside, along)),
            round(by(from, -beside, along), by(from, -along, -beside)),
        ];
        Contour { corners }
    }

    /// The two corners that [`Contour::rectangle`] makes this contour of, if
    /// it is one of those.
    pub fn as_rectangle(&self) -> Option<Area> {
        let [first, _, third, _] = &self.corners[..] else {
            return None;
        };
        let (from, to) = (first.at, third.at);
        (*self == Contour::rectangle(from, to)).then_some(Area { from, to })
    }

    /// The corners of the contour, with straight pieces for its arcs.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Contour, Point};
    ///
    /// let square = Contour::rectangle(Point::default(), Point { x: 5, y: 5 });
    /// assert_eq!(square.points().len(), 4);
    /// // Pieces of a circle of 1 mm, none further than 5 um from it.
    /// let circle = Contour::circle(Point::default(), 1_000_000);
    /// assert_eq!(circle.points().len(), 32);
    /// ```
    pub fn points(&self) -> Vec<Point> {
        let mut points = Vec::with_capacity(self.corners.len());
        for (index, corner) in self.corners.iter().enumerate() {
            match corner.over {
                None => points.push(corner.at),
                Some(over) => {
                    let next = self.corners[(index + 1) % self.corners.len()].at;
                    let mut arc = arc_points(corner.at, over, next);
                    // The next corner gives its own point.
                    arc.pop();
                    points.append(&mut arc);
                }
            }
        }
        points
    }

    /// Leaves out what is inside of another contour. The way around then goes
    /// to the hole, around it, and back the same way.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Contour, Point, is_inside};
    ///
    /// let at = |x, y| Point { x, y };
    /// let mut plate = Contour::rectangle(at(0, 0), at(90, 90));
    /// plate.cut_out(&Contour::rectangle(at(30, 30), at(60, 60)));
    /// assert!(is_inside(at(10, 40), &plate.points()));
    /// assert!(!is_inside(at(40, 40), &plate.points()));
    /// ```
    pub fn cut_out(&mut self, hole: &Contour) {
        let far = |a: Point, b: Point| {
            let part = |a: i64, b: i64| i128::from(a) - i128::from(b);
            (part(a.x, b.x) as f64).hypot(part(a.y, b.y) as f64)
        };
        let nearest = |corners: &[Corner], to: Point| {
            let corners = corners.iter().enumerate();
            let away = corners.map(|(index, corner)| (index, far(corner.at, to)));
            away.min_by(|a, b| a.1.total_cmp(&b.1))
        };
        let Some(first) = hole.corners.first() else {
            return;
        };
        let Some((from, _)) = nearest(&self.corners, first.at) else {
            return;
        };
        let start = self.corners[from];
        let (first, _) = nearest(&hole.corners, start.at).unwrap_or_default();
        let count = hole.corners.len();
        let straight = |at| Corner { at, over: None };
        let mut way = vec![straight(start.at)];
        if self.goes_right() == hole.goes_right() {
            // Backward, where the way from a corner is that to it.
            way.extend((0..count).map(|step| {
                let at = (first + count - step) % count;
                Corner {
                    at: hole.corners[at].at,
                    over: hole.corners[(at + count - 1) % count].over,
                }
            }));
        } else {
            way.extend((0..count).map(|step| hole.corners[(first + step) % count]));
        }
        way.push(straight(hole.corners[first].at));
        // The way back ends at the corner, which goes on as before.
        self.corners.splice(from..from, way);
    }

    /// Whether the way around it is clockwise on the screen.
    fn goes_right(&self) -> bool {
        let points = self.points();
        let origin = points.first().copied().unwrap_or_default();
        let place = |point: &Point| {
            let part = |a: i64, b: i64| (i128::from(a) - i128::from(b)) as f64;
            (part(point.x, origin.x), part(point.y, origin.y))
        };
        let ends = points
            .windows(2)
            .map(|ends| (place(&ends[0]), place(&ends[1])));
        ends.map(|(a, b)| a.0 * b.1 - a.1 * b.0).sum::<f64>() > 0.0
    }

    /// The contour with every point moved.
    pub fn map(&self, point: impl Fn(Point) -> Point) -> Self {
        let corners = self.corners.iter().map(|corner| Corner {
            at: point(corner.at),
            over: corner.over.map(&point),
        });
        Contour {
            corners: corners.collect(),
        }
    }
}

/// A part of a circle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arc {
    /// The middle of the circle.
    pub center: (f64, f64),
    /// Its radius.
    pub radius: f64,
    /// The angle the arc starts at, in radians. It grows clockwise on the
    /// screen, where `y` grows downward.
    pub start: f64,
    /// The angle from the start to the end, negative if it goes the other way.
    pub sweep: f64,
}

impl Arc {
    /// The arc from `from` over a point to `to`, or `None` if the three are on
    /// one line.
    ///
    /// If `from` and `to` are one point, the arc is the whole circle that has
    /// `over` on its other side.
    pub fn through(from: Point, over: Point, to: Point) -> Option<Arc> {
        // Counted from the start, so that the products stay exact.
        let part = |a: i64, b: i64| (i128::from(a) - i128::from(b)) as f64;
        let (bx, by) = (part(over.x, from.x), part(over.y, from.y));
        let (cx, cy) = (part(to.x, from.x), part(to.y, from.y));
        let (x, y) = if from == to {
            (bx / 2.0, by / 2.0)
        } else {
            let d = 2.0 * (bx * cy - by * cx);
            let (b2, c2) = (bx * bx + by * by, cx * cx + cy * cy);
            ((cy * b2 - by * c2) / d, (bx * c2 - cx * b2) / d)
        };
        let radius = x.hypot(y);
        if !radius.is_finite() || radius < 0.5 {
            return None;
        }
        let angle = |px: f64, py: f64| (py - y).atan2(px - x);
        let start = angle(0.0, 0.0);
        let turn = |to: f64| (to - start).rem_euclid(std::f64::consts::TAU);
        // Toward greater angles, unless the middle is then not passed.
        let mut sweep = turn(angle(cx, cy));
        if from == to {
            sweep = std::f64::consts::TAU;
        } else if turn(angle(bx, by)) > sweep {
            sweep -= std::f64::consts::TAU;
        }
        Some(Arc {
            center: (from.x as f64 + x, from.y as f64 + y),
            radius,
            start,
            sweep,
        })
    }

    /// The point a part of the way along the arc, from `0.0` to `1.0`.
    pub fn at(&self, part: f64) -> Point {
        let (sin, cos) = (self.start + self.sweep * part).sin_cos();
        Point {
            x: (self.center.0 + self.radius * cos).round() as i64,
            y: (self.center.1 + self.radius * sin).round() as i64,
        }
    }
}

/// The straight pieces an arc from `from` over a point to `to` is shown with,
/// as the points between them. It starts with `from` and ends with `to`.
///
/// # Examples
///
/// ```
/// use nova_core::{Point, arc_points};
///
/// let (right, top) = (Point { x: 1_000_000, y: 0 }, Point { x: 0, y: -1_000_000 });
/// let between = Point { x: 707_107, y: -707_107 };
/// let points = arc_points(right, between, top);
/// assert_eq!((points[0], points[points.len() - 1]), (right, top));
/// assert_eq!(points.len(), 9);
/// ```
pub fn arc_points(from: Point, over: Point, to: Point) -> Vec<Point> {
    let Some(arc) = Arc::through(from, over, to) else {
        return vec![from, over, to];
    };
    let pieces = pieces(arc.radius, arc.sweep);
    let inner = (1..pieces).map(|piece| arc.at(piece as f64 / pieces as f64));
    std::iter::once(from).chain(inner).chain([to]).collect()
}

/// How many straight pieces show a part of a circle.
fn pieces(radius: f64, sweep: f64) -> usize {
    let step = 2.0 * (1.0 - ERROR / radius.max(2.0 * ERROR)).acos();
    // Whole pieces for each quarter, so that a circle is as wide as high.
    let quarters = (sweep.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0);
    let quarter = sweep.abs() / quarters;
    (quarters * (quarter / step).ceil().clamp(1.0, 64.0)) as usize
}

/// The point that is so far right of and below another one, if both are turned
/// counter-clockwise about that one by an angle in millidegrees.
///
/// # Examples
///
/// ```
/// use nova_core::{Point, beside};
///
/// let at = Point { x: 10, y: 10 };
/// // What was right of it is above it after a quarter turn.
/// assert_eq!(beside(at, 90_000, 5, 0), Point { x: 10, y: 5 });
/// ```
pub fn beside(point: Point, turn: u32, x: i64, y: i64) -> Point {
    let (right, down) = match turn {
        0 => (x, y),
        90_000 => (y, x.saturating_neg()),
        180_000 => (x.saturating_neg(), y.saturating_neg()),
        270_000 => (y.saturating_neg(), x),
        _ => {
            let (sin, cos) = (f64::from(turn) / 1000.0).to_radians().sin_cos();
            let (x, y) = (x as f64, y as f64);
            let (right, down) = (x * cos + y * sin, y * cos - x * sin);
            (right.round() as i64, down.round() as i64)
        }
    };
    Point {
        x: point.x.saturating_add(right),
        y: point.y.saturating_add(down),
    }
}

/// Which point of a text its position is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Align {
    /// The middle of the left side.
    Left,
    /// The middle.
    #[default]
    Middle,
    /// The middle of the right side.
    Right,
}

/// A line of text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Text {
    /// What it says.
    pub text: String,
    /// Where it is.
    pub at: Point,
    /// Which point of it is there.
    pub align: Align,
    /// The height of its capital letters, more than zero.
    pub size: i64,
    /// Rotation in millidegrees, below `360_000`, counter-clockwise on the
    /// screen.
    pub turn: u32,
}

impl Text {
    /// The size that a font must have for the capital letters to be as high
    /// as they are to be.
    pub fn line_size(&self) -> i64 {
        // Those of most fonts are seven tenths of their size.
        (self.size as f64 / 0.7) as i64
    }

    /// Its lines, each a text of its own. The first one is where this text is,
    /// and the others are below it.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Align, Point, Text};
    ///
    /// let text = Text {
    ///     text: "IN\nOUT".into(),
    ///     at: Point::default(),
    ///     align: Align::Left,
    ///     size: 700,
    ///     turn: 0,
    /// };
    /// let lines: Vec<Text> = text.lines().collect();
    /// assert_eq!((&*lines[1].text, lines[1].at), ("OUT", Point { x: 0, y: 1200 }));
    /// ```
    pub fn lines(&self) -> impl Iterator<Item = Text> {
        (self.text.split('\n').zip(0_i64..)).map(|(line, number)| Text {
            text: line.trim_end_matches('\r').to_string(),
            at: beside(self.at, self.turn, 0, self.pitch().saturating_mul(number)),
            ..*self
        })
    }

    /// How far its lines are apart.
    pub fn pitch(&self) -> i64 {
        self.line_size().saturating_mul(6) / 5
    }

    /// The corners around the text: around what is drawn if it says something.
    /// They are about right for any font.
    pub fn corners(&self) -> [Point; 4] {
        let line = self.line_size();
        let widths = self.text.split('\n').map(|says| text_width(says, line));
        let width = widths.max().unwrap_or(0);
        let further = self.text.matches('\n').count() as i64;
        let left = match self.align {
            Align::Left => 0,
            Align::Middle => -width / 2,
            Align::Right => -width,
        };
        // Some letters go below the line that the others stand on.
        let bottom = self.size / 2 + line / 5 + self.pitch().saturating_mul(further);
        let top = -self.size / 2;
        [
            (left, top),
            (left + width, top),
            (left + width, bottom),
            (left, bottom),
        ]
        .map(|(x, y)| beside(self.at, self.turn, x, y))
    }

    /// The text after what it is a part of was mirrored left to right, if
    /// `flip`, and then turned. It is never upside down and its letters are
    /// not mirrored, so that it can be read.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Align, Point, Text};
    ///
    /// let text = Text {
    ///     text: "IN".into(),
    ///     at: Point { x: 5, y: 0 },
    ///     align: Align::Left,
    ///     size: 1_000_000,
    ///     turn: 0,
    /// };
    /// // It still leads away from the middle, now to the left of it.
    /// let turned = text.turned(180_000, false);
    /// assert_eq!((turned.align, turned.turn), (Align::Right, 0));
    /// ```
    pub fn turned(&self, turn: u32, flip: bool) -> Text {
        let own = i64::from(self.turn);
        let own = if flip { 180_000 - own } else { own };
        let mut angle = (own + i64::from(turn)).rem_euclid(360_000);
        let mut align = self.align;
        if angle > 90_000 && angle <= 270_000 {
            angle -= 180_000;
            align = match align {
                Align::Left => Align::Right,
                Align::Middle => Align::Middle,
                Align::Right => Align::Left,
            };
        }
        Text {
            align,
            turn: angle.rem_euclid(360_000) as u32,
            ..self.clone()
        }
    }
}

/// What a pen draws on a footprint or a board.
#[derive(Debug, Clone, PartialEq)]
pub enum InkShape {
    /// A straight line.
    Line {
        /// One end.
        from: Point,
        /// The other end.
        to: Point,
    },
    /// A part of a circle.
    Arc {
        /// One end.
        from: Point,
        /// A point between the ends.
        over: Point,
        /// The other end.
        to: Point,
    },
    /// A circle.
    Circle {
        /// The middle.
        at: Point,
        /// The distance to the edge, more than zero.
        radius: i64,
        /// Whether the inside is filled.
        filled: bool,
    },
    /// A closed line.
    Polygon {
        /// The line.
        contour: Contour,
        /// Whether the inside is filled.
        filled: bool,
    },
    /// A text.
    Text(Text),
}

impl InkShape {
    /// What it is called in the name of a step.
    pub fn name(&self) -> &'static str {
        match self {
            InkShape::Line { .. } => "line",
            InkShape::Arc { .. } => "arc",
            InkShape::Circle { .. } => "circle",
            InkShape::Polygon { .. } => "polygon",
            InkShape::Text(_) => "text",
        }
    }

    /// Whether the inside is filled.
    pub fn is_filled(&self) -> bool {
        matches!(
            self,
            InkShape::Circle { filled: true, .. } | InkShape::Polygon { filled: true, .. }
        )
    }

    /// The points that it is given by, without the radius of a circle.
    pub fn points(&self) -> Vec<Point> {
        match self {
            InkShape::Line { from, to } => vec![*from, *to],
            InkShape::Arc { from, over, to } => vec![*from, *over, *to],
            InkShape::Circle { at, .. } => vec![*at],
            InkShape::Polygon { contour, .. } => {
                contour.corners.iter().map(|corner| corner.at).collect()
            }
            InkShape::Text(text) => vec![text.at],
        }
    }

    /// The shape with every point moved. A text keeps its turn.
    pub fn map(&self, point: impl Fn(Point) -> Point) -> Self {
        let mut shape = self.clone();
        match &mut shape {
            InkShape::Line { from, to } => {
                *from = point(*from);
                *to = point(*to);
            }
            InkShape::Arc { from, over, to } => {
                *from = point(*from);
                *over = point(*over);
                *to = point(*to);
            }
            InkShape::Circle { at, .. } => *at = point(*at),
            InkShape::Polygon { contour, .. } => *contour = contour.map(point),
            InkShape::Text(text) => text.at = point(text.at),
        }
        shape
    }
}

/// Something drawn with a pen.
#[derive(Debug, Clone, PartialEq)]
pub struct Ink {
    /// What is drawn.
    pub shape: InkShape,
    /// The width of the pen in nanometers. It is more than zero, but may be
    /// zero for a shape that is filled.
    pub width: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::is_inside;

    const MM: i64 = 1_000_000;

    fn at(x: i64, y: i64) -> Point {
        Point { x, y }
    }

    fn distance(a: Point, b: Point) -> f64 {
        ((a.x - b.x) as f64).hypot((a.y - b.y) as f64)
    }

    #[test]
    fn an_arc_goes_over_its_middle_point() {
        let (from, to) = (at(10 * MM, 0), at(0, 10 * MM));
        let (near, far) = (at(7_071_068, 7_071_068), at(-7_071_068, -7_071_068));
        for (over, most) in [(near, 10), (far, 40)] {
            let points = arc_points(from, over, to);
            assert_eq!((points[0], *points.last().unwrap()), (from, to));
            for ends in points.windows(2) {
                assert!((distance(ends[0], at(0, 0)) - 10e6).abs() < 1.0);
                let middle = at((ends[0].x + ends[1].x) / 2, (ends[0].y + ends[1].y) / 2);
                assert!(10e6 - distance(middle, at(0, 0)) < ERROR + 1.0);
            }
            // The long way passes the other side, the short way does not.
            let is_far = points.iter().any(|point| point.x < 0 && point.y < 0);
            assert_eq!(is_far, over == far);
            assert!(points.len() > most, "{} pieces", points.len());
        }
    }

    #[test]
    fn points_on_a_line_are_no_arc() {
        let (a, b, c) = (at(0, 0), at(MM, MM), at(2 * MM, 2 * MM));
        assert_eq!(arc_points(a, b, c), [a, b, c]);
        assert_eq!(arc_points(a, a, a), [a, a, a]);
        // As far apart as a file can say, nothing overflows.
        let (low, high) = (at(i64::MIN, i64::MIN), at(i64::MAX, i64::MAX));
        assert!(arc_points(low, at(0, i64::MAX), high).len() > 2);
    }

    #[test]
    fn an_arc_back_to_its_start_is_a_circle() {
        let points = arc_points(at(MM, 0), at(-MM, 0), at(MM, 0));
        assert!(points.contains(&at(0, MM)) && points.contains(&at(0, -MM)));
    }

    #[test]
    fn a_contour_is_a_rectangle_only_as_one_is_made() {
        let (from, to) = (at(1, 2), at(5, 9));
        let rectangle = Contour::rectangle(from, to);
        assert_eq!(rectangle.as_rectangle(), Some(Area { from, to }));
        let mut turned = rectangle.clone();
        turned.corners.rotate_left(1);
        assert_eq!(turned.as_rectangle(), None);
        let mut round = rectangle;
        round.corners[0].over = Some(at(3, 0));
        assert_eq!(round.as_rectangle(), None);
    }

    #[test]
    fn a_hole_is_no_longer_inside_of_the_contour() {
        let winds = |points: &[Point]| -> i64 {
            let ends = points.iter().zip(points.iter().cycle().skip(1));
            ends.map(|(a, b)| a.x * b.y - a.y * b.x).sum()
        };
        let plate = Contour::rectangle(at(0, 0), at(900, 900));
        let holes = [
            Contour::circle(at(200, 200), 100),
            Contour::rectangle(at(500, 500), at(700, 600)),
            Contour::polygon([at(500, 100), at(500, 300), at(700, 100)]),
        ];
        // Whichever way either of them goes around.
        for turned in 0..4 {
            let turn = |contour: &Contour, turned: bool| match turned {
                true => contour.map(|point| at(point.y, point.x)),
                false => contour.clone(),
            };
            let mut cut = turn(&plate, turned & 1 != 0);
            let size = winds(&cut.points()).abs();
            let mut taken = 0;
            for hole in &holes {
                let hole = turn(hole, turned & 2 != 0);
                taken += winds(&hole.points()).abs();
                cut.cut_out(&hole);
                let points = hole.points();
                let area = Area::around(points).unwrap();
                let inner = at(area.from.x + 50, area.from.y + 50);
                assert!(!is_inside(inner, &cut.points()), "{turned} {hole:?}");
            }
            assert!(is_inside(at(800, 800), &cut.points()));
            assert_eq!(winds(&cut.points()).abs(), size - taken, "{turned}");
        }
        // Nothing is left of nothing.
        let mut empty = Contour::default();
        empty.cut_out(&plate);
        assert_eq!(empty, Contour::default());
        let mut whole = plate.clone();
        whole.cut_out(&Contour::default());
        assert_eq!(whole, plate);
    }

    #[test]
    fn a_line_has_an_edge_all_around() {
        let (from, to) = (at(0, 0), at(3 * MM, 4 * MM));
        let points = Contour::stroke(from, to, 2 * MM).points();
        for point in &points {
            // How far along the line, and how far from it.
            let along = ((point.x * 3 + point.y * 4) as f64 / 5.0).clamp(0.0, 5e6);
            let near = at((along * 0.6) as i64, (along * 0.8) as i64);
            assert!((distance(*point, near) - 1e6).abs() < 3.0, "{point:?}");
        }
        assert!(points.len() > 16);
        let dot = Contour::stroke(from, from, 2 * MM);
        assert_eq!(dot, Contour::circle(from, MM));
    }

    #[test]
    fn a_text_can_always_be_read() {
        let text = |turn, align| Text {
            text: "a".into(),
            at: at(0, 0),
            align,
            size: MM,
            turn,
        };
        for (own, turn, flip, expected) in [
            ((0, Align::Left), 90_000, false, (90_000, Align::Left)),
            ((0, Align::Left), 270_000, false, (90_000, Align::Right)),
            ((0, Align::Left), 0, true, (0, Align::Right)),
            ((0, Align::Middle), 180_000, true, (0, Align::Middle)),
            ((90_000, Align::Left), 0, true, (90_000, Align::Left)),
            ((90_000, Align::Left), 90_000, false, (0, Align::Right)),
            ((45_000, Align::Left), 0, true, (315_000, Align::Right)),
        ] {
            let turned = text(own.0, own.1).turned(turn, flip);
            assert_eq!(
                (turned.turn, turned.align),
                expected,
                "{own:?} {turn} {flip}"
            );
        }
    }

    #[test]
    fn a_circle_is_round_all_the_way() {
        let points = Contour::circle(at(MM, MM), 3 * MM).points();
        let area = Area::around(points.iter().copied()).unwrap();
        assert_eq!(
            (area.from, area.to),
            (at(-2 * MM, -2 * MM), at(4 * MM, 4 * MM))
        );
        assert!((points.iter()).all(|&point| (distance(point, at(MM, MM)) - 3e6).abs() < 1.0));
    }
}
