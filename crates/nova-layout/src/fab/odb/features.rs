//! What is on a layer, in the format ODB++.

use std::fmt::Write;

use nova_core::{Arc, Contour, Corner, Point};

use crate::Island;
use crate::draw::FULL_TURN;
use crate::fab::Form;
use crate::fab::levels::Known;
use crate::fab::numbers::{Degrees, Micron, Mm, up};
use crate::fab::stamp::{Shape, Stamp, is_nothing};
use crate::shape::doubled_size;

/// What is said about something: by its name alone, or with one of the values
/// that there are for it.
pub(super) type Attributes = &'static [(&'static str, Option<usize>)];

/// How something is drawn.
#[derive(Clone, Copy, Default)]
pub(super) struct Look {
    /// Whether it takes away what was drawn before.
    pub is_clear: bool,
    /// The tool that drills it, or zero.
    pub tool: usize,
    /// What is said about it.
    pub attributes: Attributes,
}

/// The forms of pads that the format has no name for. Each gets a file.
pub(super) struct Symbols(pub Known<Vec<Island>>);

impl Symbols {
    /// The name of a form, or nothing if there is nothing to be seen of it.
    fn name(&mut self, shape: &Shape) -> Option<String> {
        Some(match shape {
            Shape::Round(width) => round(*width),
            Shape::Long { width, height } => format!("oval{}x{}", Micron(*width), Micron(*height)),
            Shape::Rect {
                width,
                height,
                corner,
            } => {
                let mut name = format!("rect{}x{}", Micron(*width), Micron(*height));
                if *corner > 0 {
                    _ = write!(name, "xr{}", Micron(*corner));
                }
                name
            }
            Shape::Odd(islands) if islands.is_empty() => return None,
            Shape::Odd(islands) => symbol_name(self.0.number(islands.clone())),
        })
    }
}

/// What the form at a place in the list is called.
pub(super) fn symbol_name(number: usize) -> String {
    format!("pad_{}", number + 1)
}

fn round(width: i64) -> String {
    format!("r{}", Micron(width))
}

/// Everything on one layer.
pub(super) struct Features {
    /// How many there are.
    pub count: usize,
    symbols: Known<String>,
    attributes: Known<&'static str>,
    records: String,
}

impl Features {
    pub fn new() -> Self {
        Features {
            count: 0,
            symbols: Known::new(),
            attributes: Known::new(),
            records: String::new(),
        }
    }

    /// The file.
    pub fn text(&self) -> String {
        let mut text = format!("UNITS=MM\nF {}\n", self.count);
        list(&mut text, "Symbols", '$', &self.symbols.all);
        list(&mut text, "Attributes", '@', &self.attributes.all);
        text += "# Features\n";
        text += &self.records;
        text
    }

    /// Adds a form, as so many features as it takes.
    pub fn add(&mut self, form: &Form, look: Look, own: &mut Symbols) {
        match form {
            Form::Flash(blob) => {
                if !is_nothing(blob) {
                    self.stamp(&Stamp::new(blob), look, own);
                }
            }
            Form::Line { points, width } => self.line(points, *width, look),
            Form::Area(island) => self.area(look, |text| rings(text, island)),
            Form::Around { contour, width } => self.around(contour, *width, look),
        }
    }

    /// Adds a form that has a name.
    pub fn stamp(&mut self, stamp: &Stamp, look: Look, own: &mut Symbols) {
        let Some(name) = own.name(&stamp.shape) else {
            return;
        };
        let (x, y) = (Mm(stamp.at.x), up(stamp.at.y));
        let symbol = self.symbols.number(name);
        // Turns are clockwise here.
        let turn = Degrees((FULL_TURN - stamp.turn % FULL_TURN) % FULL_TURN);
        _ = write!(self.records, "P {x} {y} {symbol} ");
        self.end(look, format_args!(" 8 {turn}"));
    }

    fn line(&mut self, points: &[Point], width: i64, look: Look) {
        let Some(first) = points.first() else {
            return;
        };
        let symbol = self.symbols.number(round(width));
        if points.iter().all(|point| point == first) {
            let (x, y) = (Mm(first.x), up(first.y));
            _ = write!(self.records, "P {x} {y} {symbol} ");
            self.end(look, format_args!(" 8 0"));
            return;
        }
        for ends in points.windows(2).filter(|ends| ends[0] != ends[1]) {
            self.straight(ends[0], ends[1], symbol, look);
        }
    }

    fn straight(&mut self, from: Point, to: Point, symbol: usize, look: Look) {
        let (x, y) = (Mm(from.x), up(from.y));
        _ = write!(self.records, "L {x} {y} {} {} ", Mm(to.x), up(to.y));
        _ = write!(self.records, "{symbol} ");
        self.end(look, format_args!(""));
    }

    /// Adds a closed line that is drawn with a round pen.
    fn around(&mut self, contour: &Contour, width: i64, look: Look) {
        let symbol = self.symbols.number(round(width));
        for step in steps(contour) {
            let Some((middle, is_clockwise)) = step.arc else {
                self.straight(step.from, step.to, symbol, look);
                continue;
            };
            let (x, y) = (Mm(step.from.x), up(step.from.y));
            let (to_x, to_y) = (Mm(step.to.x), up(step.to.y));
            _ = write!(self.records, "A {x} {y} {to_x} {to_y} ");
            let (x, y) = (Mm(middle.x), up(middle.y));
            _ = write!(self.records, "{x} {y} {symbol} ");
            self.end(look, format_args!(" {}", yes(is_clockwise)));
        }
    }

    /// Adds a filled area. The function writes the lines around it.
    pub fn area(&mut self, look: Look, lines: impl FnOnce(&mut String)) {
        self.records += "S ";
        self.end(look, format_args!(""));
        lines(&mut self.records);
        self.records += "SE\n";
    }

    /// Ends a record, with what comes after the number of its tool.
    fn end(&mut self, look: Look, rest: std::fmt::Arguments) {
        let polarity = if look.is_clear { 'N' } else { 'P' };
        _ = write!(self.records, "{polarity} {}{rest}", look.tool);
        for (at, (name, value)) in look.attributes.iter().enumerate() {
            let sign = if at == 0 { ';' } else { ',' };
            let number = self.attributes.number(name);
            _ = write!(self.records, "{sign}{number}");
            if let Some(value) = value {
                _ = write!(self.records, "={value}");
            }
        }
        self.records.push('\n');
        self.count += 1;
    }
}

/// Writes a list of names, of which each is then only told by its number.
pub(super) fn list<T: std::fmt::Display>(text: &mut String, title: &str, sign: char, all: &[T]) {
    if !all.is_empty() {
        _ = writeln!(text, "# {title}");
    }
    for (number, name) in all.iter().enumerate() {
        _ = writeln!(text, "{sign}{number} {name}");
    }
}

/// The letter for yes or for no.
fn yes(is: bool) -> char {
    if is { 'Y' } else { 'N' }
}

/// Writes the lines around an area, which have to go clockwise, and around its
/// holes, which have to go the other way.
pub(super) fn rings(text: &mut String, island: &Island) {
    for (number, line) in island.lines().enumerate() {
        let mut line = line.clone();
        if (doubled_size(&line) > 0) != (number == 0) {
            line.reverse();
        }
        line.dedup();
        while line.len() > 1 && line.first() == line.last() {
            line.pop();
        }
        // Without three sides there is nothing inside.
        let [first, _, _, ..] = line[..] else {
            continue;
        };
        start(text, first, number == 0);
        for point in line[1..].iter().chain([&first]) {
            _ = writeln!(text, "OS {} {}", Mm(point.x), up(point.y));
        }
        *text += "OE\n";
    }
}

fn start(text: &mut String, at: Point, is_island: bool) {
    let kind = if is_island { 'I' } else { 'H' };
    _ = writeln!(text, "OB {} {} {kind}", Mm(at.x), up(at.y));
}

/// Writes the line around an area or around a hole in it, whichever way the
/// contour goes.
pub(super) fn ring(text: &mut String, contour: &Contour, is_island: bool) {
    let is_clockwise = doubled_size(&contour.points()) > 0;
    let steps = match is_clockwise == is_island {
        true => steps(contour),
        false => steps(&backward(contour)),
    };
    let Some(first) = steps.first() else {
        return;
    };
    start(text, first.from, is_island);
    for step in &steps {
        let (x, y) = (Mm(step.to.x), up(step.to.y));
        match step.arc {
            None => _ = writeln!(text, "OS {x} {y}"),
            Some((middle, is_clockwise)) => {
                let (middle_x, middle_y) = (Mm(middle.x), up(middle.y));
                let way = yes(is_clockwise);
                _ = writeln!(text, "OC {x} {y} {middle_x} {middle_y} {way}");
            }
        }
    }
    *text += "OE\n";
}

/// The contour gone around the other way.
fn backward(contour: &Contour) -> Contour {
    let corners = &contour.corners;
    let count = corners.len();
    let back = (0..count).rev().map(|at| Corner {
        at: corners[at].at,
        // The way to the corner before is that from there.
        over: corners[(at + count - 1) % count].over,
    });
    Contour {
        corners: back.collect(),
    }
}

/// A piece of a contour.
struct Step {
    from: Point,
    to: Point,
    /// For a round one its middle, and whether it goes clockwise.
    arc: Option<(Point, bool)>,
}

/// The pieces of a contour, of which there are three at least: that is what the
/// format wants of a closed line.
fn steps(contour: &Contour) -> Vec<Step> {
    let corners = &contour.corners;
    let parts = if corners.len() < 3 { 3 } else { 1 };
    let mut steps = Vec::new();
    for (index, corner) in corners.iter().enumerate() {
        let next = corners[(index + 1) % corners.len()].at;
        let arc = (corner.over).and_then(|over| Arc::through(corner.at, over, next));
        let Some(arc) = arc else {
            steps.push(Step {
                from: corner.at,
                to: next,
                arc: None,
            });
            continue;
        };
        let middle = Point {
            x: arc.center.0.round() as i64,
            y: arc.center.1.round() as i64,
        };
        let mut from = corner.at;
        for part in 1..=parts {
            let to = match part == parts {
                true => next,
                false => arc.at(f64::from(part) / f64::from(parts)),
            };
            // The angles of an arc grow clockwise.
            let arc = Some((middle, arc.sweep > 0.0));
            steps.push(Step { from, to, arc });
            from = to;
        }
    }
    steps.retain(|step| step.from != step.to);
    steps
}
