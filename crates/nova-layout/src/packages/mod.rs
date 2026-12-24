//! Footprints made from a few numbers of a data sheet.
//!
//! A [`Pattern`] says how many pins a package has and how far apart they are.
//! [`Pattern::make`] draws its footprint: the lands, the outline of the body
//! around them, a mark at the first pin and the area that the part takes.

mod built_in;

use nova_core::{Contour, Footprint, Ink, InkShape, Land, LandKind, LandShape, Point, Size};
use thiserror::Error;

pub use built_in::{built_in, find};

/// How wide the lines around the body are, `0.12mm`.
const LINE: i64 = 120_000;
/// How far lines stay off the lands, `0.15mm`.
const OFF_LANDS: i64 = 150_000;
/// Lines shorter than this are left out, `0.3mm`.
const SHORTEST: i64 = 300_000;
/// The radius of the mark at the first pin, `0.2mm`.
const DOT: i64 = 200_000;
/// How far other parts stay off this one, `0.25mm`.
const AROUND: i64 = 250_000;
/// How round the corners of lands are at most, `0.25mm`.
const ROUNDEST: i64 = 250_000;
/// How many places for pins there may be.
const MOST_PINS: usize = 4096;
/// How large anything may be, one meter.
const LARGEST: i64 = 1_000_000_000;

/// How the pins of a package are arranged.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Package {
    /// A pin at each end.
    Chip,
    /// Pins down the left side and up the right one.
    #[default]
    TwoSides,
    /// Pins on the left side and one large land on the right one, which is
    /// one with the pin in the middle.
    Tab,
    /// Pins around all four sides, against the clock from the upper left.
    FourSides,
    /// Pins in lines that are counted across.
    Header,
    /// Pins in lines that have letters, such as `A1`.
    Balls,
}

impl Package {
    /// All of them.
    pub const ALL: [Package; 6] = [
        Package::Chip,
        Package::TwoSides,
        Package::Tab,
        Package::FourSides,
        Package::Header,
        Package::Balls,
    ];
}

/// The numbers a footprint is made from. What a package has no use for is
/// left alone.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pattern {
    /// How the pins are arranged.
    pub package: Package,
    /// How many pins are above each other, on one side.
    pub rows: usize,
    /// How many pins are beside each other: on the lower and the upper side,
    /// or in each line.
    pub columns: usize,
    /// From the middle of one pin to that of the next.
    pub pitch: i64,
    /// From the middle of the lands on one side to that of those on the other,
    /// across and down. A tab ends as far out as if it were a pin.
    pub span: Size,
    /// The lands of the left side, or of all pins.
    pub pad: Size,
    /// The holes, or `0` for pins on the surface.
    pub drill: i64,
    /// The body, or `0` for none.
    pub body: Size,
    /// The land below the middle, or the tab.
    pub slug: Option<Size>,
    /// The places that have no pin, counted from `1`.
    pub without: Vec<usize>,
    /// Whether the first pin of a chip is marked.
    pub is_polar: bool,
}

/// Why no footprint can be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PatternError {
    /// There are no pins, or too many.
    #[error("there must be a pin, and not more than {MOST_PINS}")]
    Pins,
    /// A land has no size.
    #[error("a pad must be larger than nothing")]
    Pad,
    /// A hole is as large as its land.
    #[error("the hole must be smaller than the pad")]
    Drill,
    /// The lands of neighbors touch.
    #[error("the pitch must be larger than the pads")]
    Pitch,
    /// The lands of two sides touch.
    #[error("the sides are too close to each other for the pads")]
    Span,
    /// The land in the middle has no size or touches the others.
    #[error("the pad in the middle does not fit between the others")]
    Slug,
    /// The body has less than no size.
    #[error("the body cannot be smaller than nothing")]
    Body,
    /// Something is larger than any part.
    #[error("nothing may be larger than a meter")]
    TooLarge,
}

/// A place for a pin before it has a number.
struct Spot {
    at: Point,
    size: Size,
}

/// The rectangle a land takes, from its upper left to its lower right.
#[derive(Clone, Copy)]
struct Taken {
    from: Point,
    to: Point,
}

impl Taken {
    fn around(at: Point, size: Size) -> Self {
        Taken {
            from: point(at.x - size.width / 2, at.y - size.height / 2),
            to: point(at.x + size.width / 2, at.y + size.height / 2),
        }
    }

    fn grown(self, by: i64) -> Self {
        Taken {
            from: point(self.from.x - by, self.from.y - by),
            to: point(self.to.x + by, self.to.y + by),
        }
    }

    fn with(self, other: Taken) -> Self {
        Taken {
            from: point(self.from.x.min(other.from.x), self.from.y.min(other.from.y)),
            to: point(self.to.x.max(other.to.x), self.to.y.max(other.to.y)),
        }
    }

    fn meets(self, other: Taken) -> bool {
        self.from.x < other.to.x
            && other.from.x < self.to.x
            && self.from.y < other.to.y
            && other.from.y < self.to.y
    }
}

fn point(x: i64, y: i64) -> Point {
    Point { x, y }
}

/// Where the `index`th of `count` things is that are `pitch` apart around the
/// middle.
fn along(index: usize, count: usize, pitch: i64) -> i64 {
    (2 * index as i64 - (count as i64 - 1)) * pitch / 2
}

/// The letters of a line of balls, without those that look like a number or
/// like each other.
fn letters(mut line: usize) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHJKLMNPRTUVWY";
    let mut name = Vec::new();
    loop {
        name.push(char::from(LETTERS[line % LETTERS.len()]));
        line /= LETTERS.len();
        if line == 0 {
            return name.iter().rev().collect();
        }
        line -= 1;
    }
}

impl Pattern {
    /// Numbers of a common part in such a package, to start from.
    pub fn example(package: Package) -> Self {
        let size = |width: i64, height: i64| Size {
            width: width * 1_000,
            height: height * 1_000,
        };
        let pattern = |rows, pitch: i64, span, pad, body| Pattern {
            package,
            rows,
            columns: rows,
            pitch: pitch * 1_000,
            span,
            pad,
            body,
            ..Pattern::default()
        };
        let none = Size::default();
        match package {
            Package::Chip => pattern(1, 0, size(1650, 0), size(800, 950), size(1600, 800)),
            Package::TwoSides => {
                let (span, pad) = (size(4950, 0), size(1950, 600));
                pattern(4, 1270, span, pad, size(3900, 4900))
            }
            Package::Tab => Pattern {
                slug: Some(size(2000, 3800)),
                ..pattern(3, 2300, size(6300, 0), size(2000, 1500), size(3500, 6500))
            },
            Package::FourSides => {
                let (span, pad) = (size(8325, 8325), size(1475, 300));
                pattern(12, 500, span, pad, size(7000, 7000))
            }
            Package::Header => Pattern {
                columns: 1,
                drill: 1_000_000,
                ..pattern(4, 2540, none, size(1700, 1700), size(2540, 10_160))
            },
            Package::Balls => pattern(8, 800, none, size(400, 400), size(7000, 7000)),
        }
    }

    /// Draws the footprint around its middle, under a name.
    ///
    /// # Errors
    ///
    /// Returns [`PatternError`] if the numbers do not go together.
    pub fn make(&self, name: &str) -> Result<Footprint, PatternError> {
        self.check()?;
        let mut lands = Vec::new();
        for (index, spot) in self.spots().into_iter().enumerate() {
            if !self.without.contains(&(index + 1)) {
                lands.push(self.land(self.number(index, lands.len()), spot));
            }
        }
        if lands.is_empty() {
            return Err(PatternError::Pins);
        }
        self.add_slug(&mut lands)?;
        self.check_sides()?;

        let (width, height) = (self.body.width, self.body.height);
        let body = (width > 0 && height > 0).then(|| Taken::around(Point::default(), self.body));
        let taken: Vec<Taken> = (lands.iter())
            .map(|land| Taken::around(land.at, land.size))
            .collect();
        let all = taken.iter().copied().chain(body).reduce(Taken::with);
        let area = all.expect("there is a land").grown(AROUND);
        Ok(Footprint {
            name: name.to_string(),
            ink: self.ink(body, &taken),
            keepout: Some(Contour::rectangle(area.from, area.to)),
            lands,
            ..Footprint::default()
        })
    }

    /// Whether the numbers are sensible on their own.
    fn check(&self) -> Result<(), PatternError> {
        let slug = self.slug.unwrap_or_default();
        let sizes = [self.span, self.pad, self.body, slug];
        let lengths = sizes.iter().flat_map(|size| [size.width, size.height]);
        if (lengths.chain([self.pitch, self.drill])).any(|length| length > LARGEST) {
            return Err(PatternError::TooLarge);
        }
        let count = self.count().ok_or(PatternError::Pins)?;
        if count == 0 || count > MOST_PINS {
            return Err(PatternError::Pins);
        }
        let Size { width, height } = self.pad;
        if width <= 0 || height <= 0 {
            return Err(PatternError::Pad);
        }
        if self.drill < 0 || self.drill >= width.min(height) {
            return Err(PatternError::Drill);
        }
        if self.body.width < 0 || self.body.height < 0 {
            return Err(PatternError::Body);
        }
        let (down, across) = match self.package {
            Package::Chip => (false, false),
            Package::TwoSides | Package::Tab => (self.rows > 1, false),
            Package::FourSides => (self.rows > 1 || self.columns > 1, false),
            Package::Header | Package::Balls => (self.rows > 1, self.columns > 1),
        };
        if down && self.pitch <= height || across && self.pitch <= width {
            return Err(PatternError::Pitch);
        }
        Ok(())
    }

    /// How many places for pins there are.
    fn count(&self) -> Option<usize> {
        match self.package {
            Package::Chip => Some(2),
            Package::TwoSides => self.rows.checked_mul(2),
            Package::Tab => Some(self.rows),
            Package::FourSides => self.rows.checked_add(self.columns)?.checked_mul(2),
            Package::Header | Package::Balls => self.rows.checked_mul(self.columns),
        }
    }

    /// The places for pins in the order they are counted.
    fn spots(&self) -> Vec<Spot> {
        let (left, top) = (-self.span.width / 2, -self.span.height / 2);
        let down = |index| along(index, self.rows, self.pitch);
        let across = |index| along(index, self.columns, self.pitch);
        let spot = |x, y| Spot {
            at: point(x, y),
            size: self.pad,
        };
        let turned = |x, y| Spot {
            at: point(x, y),
            size: Size {
                width: self.pad.height,
                height: self.pad.width,
            },
        };
        let (rows, columns) = (0..self.rows, 0..self.columns);
        match self.package {
            Package::Chip => vec![spot(left, 0), spot(-left, 0)],
            Package::Tab => rows.map(|row| spot(left, down(row))).collect(),
            Package::TwoSides => (rows.clone().map(|row| spot(left, down(row))))
                .chain(rows.rev().map(|row| spot(-left, down(row))))
                .collect(),
            Package::FourSides => (rows.clone().map(|row| spot(left, down(row))))
                .chain(columns.clone().map(|column| turned(across(column), -top)))
                .chain(rows.rev().map(|row| spot(-left, down(row))))
                .chain(columns.rev().map(|column| turned(across(column), top)))
                .collect(),
            Package::Header | Package::Balls => rows
                .flat_map(|row| columns.clone().map(move |column| (row, column)))
                .map(|(row, column)| spot(across(column), down(row)))
                .collect(),
        }
    }

    /// The number of the pin at a place, with `before` pins before it.
    fn number(&self, index: usize, before: usize) -> String {
        match self.package {
            Package::Balls => {
                let (line, column) = (index / self.columns, index % self.columns);
                format!("{}{}", letters(line), column + 1)
            }
            // A pin that was cut off is still counted.
            Package::Tab => (index + 1).to_string(),
            _ => (before + 1).to_string(),
        }
    }

    fn land(&self, number: String, spot: Spot) -> Land {
        let Spot { at, size } = spot;
        let smaller = size.width.min(size.height);
        // The first pin has corners among round ones.
        let is_round = match self.package {
            Package::Balls => true,
            Package::Chip => self.drill > 0 && !(self.is_polar && number == "1"),
            _ => self.drill > 0 && number != "1",
        };
        let shape = match (is_round, size.width == size.height) {
            (false, _) => LandShape::Rect,
            (true, true) => LandShape::Circle,
            (true, false) => LandShape::Oval,
        };
        let has_corners = !is_round && self.drill == 0;
        Land {
            number,
            kind: match self.drill {
                0 => LandKind::Smd,
                _ => LandKind::Thru,
            },
            shape,
            at,
            size,
            corner: if has_corners {
                (smaller / 4).min(ROUNDEST)
            } else {
                0
            },
            drill: (self.drill > 0).then_some(Size {
                width: self.drill,
                height: self.drill,
            }),
            ..Land::default()
        }
    }

    /// Adds the land in the middle, or the tab.
    fn add_slug(&self, lands: &mut Vec<Land>) -> Result<(), PatternError> {
        let Some(size) = self.slug else {
            return match self.package {
                Package::Tab => Err(PatternError::Slug),
                _ => Ok(()),
            };
        };
        let (number, x) = match self.package {
            Package::Tab => {
                let right = self.span.width / 2 + self.pad.width / 2;
                let middle = match self.rows % 2 {
                    0 => self.rows + 1,
                    _ => self.rows.div_ceil(2),
                };
                (middle, right - size.width / 2)
            }
            Package::TwoSides | Package::FourSides => (lands.len() + 1, 0),
            Package::Chip | Package::Header | Package::Balls => return Ok(()),
        };
        if size.width <= 0 || size.height <= 0 {
            return Err(PatternError::Slug);
        }
        let at = point(x, 0);
        let taken = Taken::around(at, size);
        if (lands.iter()).any(|land| Taken::around(land.at, land.size).meets(taken)) {
            return Err(PatternError::Slug);
        }
        lands.push(Land {
            number: number.to_string(),
            at,
            size,
            corner: (size.width.min(size.height) / 4).min(ROUNDEST),
            ..Land::default()
        });
        Ok(())
    }

    /// Whether the lands of different sides stay off each other.
    fn check_sides(&self) -> Result<(), PatternError> {
        let Size { width, height } = self.pad;
        let (is_beside, is_below) = match self.package {
            Package::Chip | Package::TwoSides | Package::Tab => (true, false),
            Package::FourSides => (self.rows > 0, self.columns > 0),
            Package::Header | Package::Balls => (false, false),
        };
        if is_beside && self.span.width <= width || is_below && self.span.height <= width {
            return Err(PatternError::Span);
        }
        if !(is_beside && is_below) {
            return Ok(());
        }
        // The lands next to a corner are the closest ones of two sides.
        let side = Taken::around(
            point(
                -self.span.width / 2,
                along(self.rows - 1, self.rows, self.pitch),
            ),
            self.pad,
        );
        let below = Taken::around(
            point(along(0, self.columns, self.pitch), self.span.height / 2),
            Size {
                width: height,
                height: width,
            },
        );
        match side.meets(below) {
            true => Err(PatternError::Span),
            false => Ok(()),
        }
    }

    /// What is printed: the edge of the body where no land is in the way, and
    /// the mark at the first pin.
    fn ink(&self, body: Option<Taken>, lands: &[Taken]) -> Vec<Ink> {
        let mut ink = Vec::new();
        let line = |from, to| Ink {
            shape: InkShape::Line { from, to },
            width: LINE,
        };
        let edge = body.map(|body| body.grown(LINE));
        let off = OFF_LANDS + LINE / 2;
        if let Some(Taken { from, to }) = edge {
            for y in [from.y, to.y] {
                let ways = (lands.iter()).map(|land| land.grown(off));
                let ways = ways.filter(|way| way.from.y < y && y < way.to.y);
                let ways = ways.map(|way| (way.from.x, way.to.x)).collect();
                let free = free_parts(from.x, to.x, ways).into_iter();
                ink.extend(free.map(|(a, b)| line(point(a, y), point(b, y))));
            }
            for x in [from.x, to.x] {
                let ways = (lands.iter()).map(|land| land.grown(off));
                let ways = ways.filter(|way| way.from.x < x && x < way.to.x);
                let ways = ways.map(|way| (way.from.y, way.to.y)).collect();
                let free = free_parts(from.y, to.y, ways).into_iter();
                ink.extend(free.map(|(a, b)| line(point(x, a), point(x, b))));
            }
        }
        let first = lands[0];
        if self.package == Package::Chip {
            if self.is_polar {
                let x = edge.map_or(first.from.x, |edge| edge.from.x.min(first.from.x)) - off;
                let tall = edge.map_or(first, |edge| edge.with(first));
                ink.push(line(point(x, tall.from.y), point(x, tall.to.y)));
            }
            return ink;
        }
        // Beside the body and above the pin if there is room, or else to the
        // left of all.
        let reach = OFF_LANDS + DOT;
        let is_beside = edge.is_some_and(|edge| first.from.x + 2 * DOT + LINE <= edge.from.x);
        let at = if is_beside {
            point(first.from.x + DOT, first.from.y - reach)
        } else {
            let left = edge.map_or(first.from.x, |edge| edge.from.x.min(first.from.x));
            point(left - reach, (first.from.y + first.to.y) / 2)
        };
        ink.push(Ink {
            shape: InkShape::Circle {
                at,
                radius: DOT,
                filled: true,
            },
            width: 0,
        });
        ink
    }
}

/// What is left of the way between two points without some parts of it.
fn free_parts(from: i64, to: i64, mut ways: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    ways.sort_unstable();
    let mut free = Vec::new();
    let mut at = from;
    for (start, end) in ways.into_iter().chain([(to, to)]) {
        if start.min(to) - at >= SHORTEST {
            free.push((at, start.min(to)));
        }
        at = at.max(end);
    }
    free
}
