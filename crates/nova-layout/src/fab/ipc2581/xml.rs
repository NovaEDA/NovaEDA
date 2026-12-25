//! Writing the elements that the format IPC-2581 is made of.

use std::fmt::{self, Display, Write};

use nova_core::{Arc, Contour, Point};

use crate::Island;
use crate::fab::decimal;
use crate::fab::stamp::Shape;

/// Whether a letter cannot be in the file.
pub(super) fn is_unknown(letter: char) -> bool {
    letter.is_control() || matches!(letter, '\u{FFFE}' | '\u{FFFF}')
}

/// A length in millimeters.
pub(super) struct Mm(pub i64);

impl Display for Mm {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&decimal(self.0, 0))
    }
}

/// An angle in degrees, given in millidegrees.
pub(super) struct Degrees(pub u32);

impl Display for Degrees {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&decimal(i64::from(self.0) * 1_000, 0))
    }
}

/// The attributes of an element.
pub(super) type Values<'a> = &'a [(&'a str, &'a dyn Display)];

/// XML that is written element by element.
#[derive(Default)]
pub(super) struct Xml {
    /// What is written up to now.
    pub text: String,
    /// The elements that did not end yet.
    pub open: Vec<&'static str>,
}

impl Xml {
    /// Begins an element that has others in it.
    pub fn open(&mut self, name: &'static str, values: Values) {
        self.start(name, values);
        self.text += ">\n";
        self.open.push(name);
    }

    /// Ends the last one that was begun.
    pub fn close(&mut self) {
        if let Some(name) = self.open.pop() {
            self.indent();
            _ = writeln!(self.text, "</{name}>");
        }
    }

    /// Writes an element without others in it.
    pub fn put(&mut self, name: &'static str, values: Values) {
        self.start(name, values);
        self.text += "/>\n";
    }

    fn start(&mut self, name: &str, values: Values) {
        self.indent();
        _ = write!(self.text, "<{name}");
        for (key, value) in values {
            _ = write!(self.text, " {key}=\"");
            _ = write!(Escaping(&mut self.text), "{value}");
            self.text.push('"');
        }
    }

    fn indent(&mut self) {
        self.text.extend(self.open.iter().map(|_| ' '));
    }

    /// A point of the board, where `y` grows downward and not upward as here.
    pub fn point(&mut self, name: &'static str, at: Point) {
        self.put(name, &[("x", &Mm(at.x)), ("y", &up(at.y))]);
    }

    pub fn shape(&mut self, shape: &Shape) {
        match shape {
            Shape::Round(width) => self.put("Circle", &[("diameter", &Mm(*width))]),
            Shape::Long { width, height } => {
                self.put("Oval", &[("width", &Mm(*width)), ("height", &Mm(*height))]);
            }
            Shape::Rect {
                width,
                height,
                corner: 0,
            } => {
                let size: Values = &[("width", &Mm(*width)), ("height", &Mm(*height))];
                self.put("RectCenter", size);
            }
            Shape::Rect {
                width,
                height,
                corner,
            } => {
                let size: Values = &[
                    ("width", &Mm(*width)),
                    ("height", &Mm(*height)),
                    ("radius", &Mm(*corner)),
                    ("upperRight", &true),
                    ("upperLeft", &true),
                    ("lowerRight", &true),
                    ("lowerLeft", &true),
                ];
                self.put("RectRound", size);
            }
            Shape::Odd(islands) => {
                // What a blob covers is always in one piece.
                if let Some(island) = islands.first() {
                    self.island(island);
                }
            }
        }
    }

    /// A filled area with its holes.
    pub fn island(&mut self, island: &Island) {
        self.open("Contour", &[]);
        for (number, line) in island.lines().enumerate() {
            let Some((first, rest)) = line.split_first() else {
                continue;
            };
            self.open(if number == 0 { "Polygon" } else { "Cutout" }, &[]);
            self.point("PolyBegin", *first);
            for point in rest.iter().chain([first]) {
                self.point("PolyStepSegment", *point);
            }
            self.close();
        }
        self.close();
    }

    /// The points of a closed line with its arcs.
    pub fn around(&mut self, contour: &Contour) {
        let corners = &contour.corners;
        let Some(first) = corners.first() else {
            return;
        };
        self.point("PolyBegin", first.at);
        for (index, corner) in corners.iter().enumerate() {
            let next = corners[(index + 1) % corners.len()].at;
            let over = corner.over;
            let Some(arc) = over.and_then(|over| Arc::through(corner.at, over, next)) else {
                self.point("PolyStepSegment", next);
                continue;
            };
            let curve: Values = &[
                ("x", &Mm(next.x)),
                ("y", &up(next.y)),
                ("centerX", &Mm(arc.center.0.round() as i64)),
                ("centerY", &up(arc.center.1.round() as i64)),
                // The angles of an arc grow clockwise.
                ("clockwise", &(arc.sweep > 0.0)),
            ];
            self.put("PolyStepCurve", curve);
        }
    }

    /// Where something is that was turned as it is seen from its own side.
    pub fn place(&mut self, at: Point, turn: u32, is_mirrored: bool) {
        let turn = Degrees(turn);
        match (turn.0, is_mirrored) {
            (0, false) => {}
            (_, false) => self.put("Xform", &[("rotation", &turn)]),
            (_, true) => self.put("Xform", &[("rotation", &turn), ("mirror", &true)]),
        }
        self.point("Location", at);
    }
}

/// How far up something is that is so far down.
pub(super) fn up(y: i64) -> Mm {
    Mm(y.saturating_neg())
}

/// Writes text so that it can be the value of an attribute.
struct Escaping<'t>(&'t mut String);

impl Write for Escaping<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for letter in text.chars() {
            match letter {
                '&' => *self.0 += "&amp;",
                '<' => *self.0 += "&lt;",
                '>' => *self.0 += "&gt;",
                '"' => *self.0 += "&quot;",
                _ if is_unknown(letter) => self.0.push(' '),
                _ => self.0.push(letter),
            }
        }
        Ok(())
    }
}
