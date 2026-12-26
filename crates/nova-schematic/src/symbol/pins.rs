//! The pins of a symbol as a list, and the body that holds them.

use std::collections::{HashMap, HashSet};

use nova_core::reference::natural_cmp;
use nova_core::{Area, Direction, Pin, PinKind, Point, Shape, is_pin_number, text_width};

use super::{SymbolEditor, SymbolError};
use crate::draw::{PIN_TEXT, around};
use crate::{GRID, Layer};

/// How far pins are from each other.
const PITCH: i64 = 2 * GRID;

/// The least width of a box that is made for pins.
const LEAST_WIDTH: i64 = 4 * PITCH;

/// What a list of pins says about one of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinLine {
    /// Its number.
    pub number: String,
    /// Its name, if it has one.
    pub name: Option<String>,
    /// What is connected to it.
    pub kind: PinKind,
    /// Where the body is, seen from the end of the pin: a pin on the left
    /// goes to the right.
    pub toward: Direction,
}

impl SymbolEditor {
    /// The pins of what is drawn, by their numbers.
    pub fn pin_lines(&self) -> Vec<PinLine> {
        let mut lines: Vec<PinLine> = pins(self.shapes())
            .map(|pin| PinLine {
                number: pin.number.clone(),
                name: pin.name.clone(),
                kind: pin.kind,
                toward: pin.toward,
            })
            .collect();
        lines.sort_by(|a, b| natural_cmp(&a.number, &b.number));
        lines
    }

    /// Makes the pins those of a list. The ones that are there stay where they
    /// are, unless they go to another side. New ones follow the last one on
    /// their side, and a box around the pins grows with them. A symbol without
    /// a drawing gets a box. Pins of other units stay as they are.
    ///
    /// # Errors
    ///
    /// Returns [`SymbolError`] if a number cannot be one, or is there twice.
    pub fn set_pins(&mut self, lines: &[PinLine]) -> Result<(), SymbolError> {
        let known: HashMap<&str, &Pin> = (pins(self.shapes()))
            .map(|pin| (&*pin.number, pin))
            .collect();
        let mut placed: HashMap<&str, Option<Pin>> = HashMap::new();
        let beside: HashSet<&str> = self.pins_beside().map(|pin| &*pin.number).collect();
        for line in lines {
            if !is_pin_number(&line.number) {
                return Err(SymbolError::BadNumber(line.number.clone()));
            }
            let stays = known.get(&*line.number);
            let stays = stays.filter(|pin| pin.toward == line.toward);
            let pin = stays.map(|pin| Pin {
                name: line.name.clone(),
                kind: line.kind,
                ..(*pin).clone()
            });
            if beside.contains(&*line.number) || placed.insert(&line.number, pin).is_some() {
                return Err(SymbolError::Taken(line.number.clone()));
            }
        }
        // Whether there is more to hold than before.
        let is_more = lines.iter().any(|line| {
            let known = known.get(&*line.number);
            known.is_none_or(|pin| pin.toward != line.toward || pin.name != line.name)
        });

        let mut body = self.body(placed.values().flatten(), lines);
        let mut sides = [None; 4];
        for pin in lines
            .iter()
            .filter_map(|line| placed[&*line.number].as_ref())
        {
            let last = Last::of(pin);
            let side: &mut Option<Last> = &mut sides[pin.toward as usize];
            if side.is_none_or(|side| side.along < last.along) {
                *side = Some(last);
            }
        }
        let length = pins(self.shapes()).last().map_or(PITCH, |pin| pin.length);
        for line in lines {
            let pin = placed.get_mut(&*line.number).expect("every line is there");
            if pin.is_none() {
                let side = &mut sides[line.toward as usize];
                let next = match side {
                    Some(last) => last.next(pitch(lines, line.toward)),
                    None => body.first(line.toward, pitch(lines, line.toward), length),
                };
                *side = Some(next);
                *pin = Some(next.pin(line));
            }
        }
        if is_more {
            body.grow(&mut placed, lines);
        }

        // In the order they had, with the new ones after them.
        let mut shapes = Vec::new();
        if body.kind == BodyKind::New {
            shapes.push(body.shape());
        }
        for (index, shape) in self.shapes().iter().enumerate() {
            match shape {
                Shape::Pin(pin) => {
                    let pin = placed.get_mut(&*pin.number).and_then(Option::take);
                    shapes.extend(pin.map(Shape::Pin));
                }
                _ if body.kind == BodyKind::Box(index) => shapes.push(body.shape()),
                _ => shapes.push(shape.clone()),
            }
        }
        let new = lines
            .iter()
            .filter_map(|line| placed.remove(&*line.number)?);
        shapes.extend(new.map(Shape::Pin));
        self.select([]);
        self.set_shapes("Change pins".to_string(), shapes);
        Ok(())
    }

    /// What the pins are around: the largest box, or whatever is drawn, or
    /// the pins that stay, or a new box.
    fn body<'p>(&self, stay: impl Iterator<Item = &'p Pin>, lines: &[PinLine]) -> Body {
        let boxes = self
            .shapes()
            .iter()
            .enumerate()
            .filter_map(|(index, shape)| {
                let Shape::Box { from, to } = shape else {
                    return None;
                };
                Some((index, Area::around([*from, *to])?))
            });
        let size = |area: &Area| {
            let wide = area.to.x.abs_diff(area.from.x);
            u128::from(wide) * u128::from(area.to.y.abs_diff(area.from.y))
        };
        if let Some((index, area)) = boxes.max_by_key(|(_, area)| size(area)) {
            let kind = BodyKind::Box(index);
            return Body { area, kind };
        }
        let items = self.drawings().iter().flat_map(|drawing| &drawing.items);
        let items = items.chain(&self.shared().items);
        let drawn = around(items.filter(|item| item.layer == Layer::Symbol));
        let drawn = drawn.map(|(from, to)| Area { from, to });
        match drawn.or_else(|| Area::around(stay.map(inner_end))) {
            Some(area) => Body {
                area,
                kind: BodyKind::Drawn,
            },
            None => Body::around(lines),
        }
    }
}

fn pins(shapes: &[Shape]) -> impl DoubleEndedIterator<Item = &Pin> {
    shapes.iter().filter_map(Shape::pin)
}

/// Where a pin meets the body.
fn inner_end(pin: &Pin) -> Point {
    let Point { x, y } = pin.at;
    match pin.toward {
        Direction::Right => Point {
            x: x.saturating_add(pin.length),
            y,
        },
        Direction::Left => Point {
            x: x.saturating_sub(pin.length),
            y,
        },
        Direction::Down => Point {
            x,
            y: y.saturating_add(pin.length),
        },
        Direction::Up => Point {
            x,
            y: y.saturating_sub(pin.length),
        },
    }
}

fn is_level(toward: Direction) -> bool {
    matches!(toward, Direction::Left | Direction::Right)
}

/// The next multiple of the grid that is not less.
fn up(length: i64) -> i64 {
    match length.rem_euclid(GRID) {
        0 => length,
        rest => length.saturating_add(GRID - rest),
    }
}

/// How much room the longest name on a side takes.
fn room(lines: &[PinLine], toward: Direction) -> i64 {
    let names = lines.iter().filter(|line| line.toward == toward);
    let names = names.filter_map(|line| line.name.as_deref());
    let widths = names.map(|name| text_width(name, PIN_TEXT));
    widths.max().unwrap_or(0)
}

/// How far pins on a side are from each other. The names of those above and
/// below the body are side by side.
fn pitch(lines: &[PinLine], toward: Direction) -> i64 {
    match is_level(toward) {
        true => PITCH,
        false => up(room(lines, toward).saturating_add(GRID / 2)).max(PITCH),
    }
}

/// How wide a box has to be for the names of the pins on its sides.
fn width(lines: &[PinLine]) -> i64 {
    let names = room(lines, Direction::Right).saturating_add(room(lines, Direction::Left));
    up(names.saturating_add(PITCH))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum BodyKind {
    /// The box that is this shape.
    Box(usize),
    /// A box that is not there yet.
    New,
    /// Something else, which stays as it is.
    Drawn,
}

/// What pins are around.
struct Body {
    area: Area,
    kind: BodyKind,
}

impl Body {
    /// A box about the origin with room for these pins.
    fn around(lines: &[PinLine]) -> Self {
        let along = |toward| {
            let count = lines.iter().filter(|line| line.toward == toward).count();
            (count as i64 + 1).saturating_mul(pitch(lines, toward))
        };
        let tall = along(Direction::Right).max(along(Direction::Left));
        let wide = (width(lines).max(LEAST_WIDTH))
            .max(along(Direction::Down))
            .max(along(Direction::Up));
        let (x, y) = (up(wide / 2), up(tall / 2));
        let area = Area {
            from: Point { x: -x, y: -y },
            to: Point { x, y },
        };
        Body {
            area,
            kind: BodyKind::New,
        }
    }

    fn shape(&self) -> Shape {
        Shape::Box {
            from: self.area.from,
            to: self.area.to,
        }
    }

    /// Where the first pin on a side goes. It is on the grid, and long enough
    /// to reach the body from there.
    fn first(&self, toward: Direction, pitch: i64, length: i64) -> Last {
        let Area { from, to } = self.area;
        let start = if is_level(toward) { from.y } else { from.x };
        let (across, length) = match toward {
            Direction::Right | Direction::Down => {
                let edge = if is_level(toward) { from.x } else { from.y };
                let end = -up(length.saturating_sub(edge));
                (end, edge.saturating_sub(end))
            }
            Direction::Left | Direction::Up => {
                let edge = if is_level(toward) { to.x } else { to.y };
                let end = up(edge.saturating_add(length));
                (end, end.saturating_sub(edge))
            }
        };
        Last {
            across,
            along: up(start).saturating_add(pitch),
            length,
        }
    }

    /// Makes a box wide and high enough for the pins, and takes those on its
    /// right and below it along.
    fn grow(&mut self, placed: &mut HashMap<&str, Option<Pin>>, lines: &[PinLine]) {
        if self.kind == BodyKind::Drawn {
            return;
        }
        let Area { from, to } = self.area;
        let mut need = Point {
            x: from.x.saturating_add(width(lines)),
            y: from.y,
        };
        for pin in placed.values().flatten() {
            match is_level(pin.toward) {
                true => need.y = need.y.max(pin.at.y.saturating_add(PITCH)),
                false => need.x = need.x.max(pin.at.x.saturating_add(PITCH)),
            }
        }
        let by = Point {
            x: up(need.x.saturating_sub(to.x).max(0)),
            y: up(need.y.saturating_sub(to.y).max(0)),
        };
        self.area.to = Point {
            x: to.x.saturating_add(by.x),
            y: to.y.saturating_add(by.y),
        };
        for pin in placed.values_mut().flatten() {
            match pin.toward {
                Direction::Left => pin.at.x = pin.at.x.saturating_add(by.x),
                Direction::Up => pin.at.y = pin.at.y.saturating_add(by.y),
                _ => {}
            }
        }
    }
}

/// The last pin on a side: where its end is across the side and along it.
#[derive(Debug, Clone, Copy)]
struct Last {
    across: i64,
    along: i64,
    length: i64,
}

impl Last {
    fn of(pin: &Pin) -> Self {
        let (across, along) = match is_level(pin.toward) {
            true => (pin.at.x, pin.at.y),
            false => (pin.at.y, pin.at.x),
        };
        Last {
            across,
            along,
            length: pin.length,
        }
    }

    fn next(self, pitch: i64) -> Self {
        Last {
            along: up(self.along.saturating_add(pitch)),
            ..self
        }
    }

    /// The pin of a line, here.
    fn pin(self, line: &PinLine) -> Pin {
        let at = match is_level(line.toward) {
            true => Point {
                x: self.across,
                y: self.along,
            },
            false => Point {
                x: self.along,
                y: self.across,
            },
        };
        Pin {
            number: line.number.clone(),
            kind: line.kind,
            name: line.name.clone(),
            at,
            length: self.length,
            toward: line.toward,
        }
    }
}

/// Reads a list of pins from a table: in each line the number, the name, the
/// type and the side, parted by tabs, commas or spaces. All but the number can
/// be left out. Of the pins without a side the first half goes to the left of
/// the symbol and the rest to its right. A heading is left out.
///
/// # Examples
///
/// ```
/// use nova_core::PinKind;
///
/// let pins = nova_schematic::read_pin_lines("1 VDD power\n2 OUT output right");
/// assert_eq!(pins[0].kind, PinKind::PowerIn);
/// assert_eq!(pins[1].name.as_deref(), Some("OUT"));
/// ```
pub fn read_pin_lines(text: &str) -> Vec<PinLine> {
    let mut lines = Vec::new();
    // Those that say no side.
    let mut free = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let words: Vec<&str> = match ['\t', ',', ';'].into_iter().find(|by| line.contains(*by)) {
            Some(by) => line.split(by).map(str::trim).collect(),
            None => line.split_whitespace().collect(),
        };
        let number = words.first().copied().unwrap_or_default();
        if number.is_empty() || (index == 0 && is_heading(number)) {
            continue;
        }
        let name = words.get(1).copied().unwrap_or_default();
        let (mut kind, mut toward) = (None, None);
        let rest = words.get(2..).unwrap_or_default();
        for (at, word) in rest.iter().enumerate() {
            // Some types are of two words.
            let both = rest.get(at + 1).map(|next| format!("{word} {next}"));
            let found = both.and_then(|both| kind_of(&both));
            kind = kind.or(found).or_else(|| kind_of(word));
            toward = toward.or_else(|| side_of(word));
        }
        if toward.is_none() {
            free.push(lines.len());
        }
        lines.push(PinLine {
            number: number.to_string(),
            name: (!matches!(name, "" | "~" | "-")).then(|| name.to_string()),
            kind: kind.unwrap_or(PinKind::Passive),
            toward: toward.unwrap_or(Direction::Right),
        });
    }
    for index in &free[free.len().div_ceil(2)..] {
        lines[*index].toward = Direction::Left;
    }
    lines
}

/// Whether this is the title of the column with the numbers.
fn is_heading(word: &str) -> bool {
    let word = word.to_lowercase();
    [
        "#", "pin", "pins", "no", "no.", "nr", "nr.", "number", "pad",
    ]
    .contains(&&*word)
        || word.starts_with("pin ")
}

fn kind_of(word: &str) -> Option<PinKind> {
    let word = word.to_lowercase().replace(['-', '_'], " ");
    Some(match &*word {
        "passive" => PinKind::Passive,
        "input" | "in" | "i" => PinKind::Input,
        "output" | "out" | "o" => PinKind::Output,
        "bidirectional" | "input/output" | "in/out" | "inout" | "i/o" | "io" => {
            PinKind::Bidirectional
        }
        "power input" | "power in" | "power" | "pwr" | "p" | "supply" | "ground" => {
            PinKind::PowerIn
        }
        "power output" | "power out" => PinKind::PowerOut,
        "open drain" | "open collector" | "od" | "oc" => PinKind::OpenDrain,
        "tri state" | "tristate" | "three state" | "3 state" => PinKind::TriState,
        "unconnected" | "not connected" | "no connect" | "nc" => PinKind::Unconnected,
        _ => return None,
    })
}

/// The way that a pin on this side goes.
fn side_of(word: &str) -> Option<Direction> {
    Some(match &*word.to_lowercase() {
        "left" => Direction::Right,
        "right" => Direction::Left,
        "top" => Direction::Down,
        "bottom" => Direction::Up,
        _ => return None,
    })
}
