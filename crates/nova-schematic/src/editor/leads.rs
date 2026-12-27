//! Leading many pins out at once, each with a wire and a name at its end.

use std::cmp::Ordering;
use std::collections::HashMap;

use nova_core::{
    Block, BlockPin, Command, Direction, Id, Label, LabelKind, NoConnect, Object, Pin, PinKind,
    PlacedSymbol, Point, Wire, bus_members, text_width,
};

use super::{EditError, Editor, GRID};
use crate::draw::TEXT;

/// How pins are led out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Leads {
    /// How long the wires are. With none, what is at their ends is on the pins.
    pub length: i64,
    /// What is at the end of each wire.
    pub end: LeadEnd,
    /// Whether the name of the part is a part of the labels, as in `U1_SDA`.
    pub with_part: bool,
}

/// What is at the end of a wire that leads out of a pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeadEnd {
    /// Nothing.
    Open,
    /// A label with the name of the pin.
    Label(LabelKind),
    /// A mark that nothing is to be connected. It is on the pin, and there is
    /// no wire.
    NoConnect,
}

/// What became of the pins that were to be led out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Led {
    /// How many pins were led out.
    pub done: usize,
    /// How many were left as they are, as something is in the way.
    pub left: usize,
}

/// A pin that nothing is connected to.
#[derive(Debug)]
struct Open {
    at: Point,
    /// Away from the body.
    out: Direction,
    /// What it is called, if it has a name.
    name: Option<String>,
    number: String,
    /// The part or the block that it is a pin of.
    part: String,
    /// Whether it takes or gives power.
    is_supply: bool,
}

/// What is on a sheet that a new wire must not touch.
#[derive(Debug)]
struct Taken {
    /// The labels and the marks.
    points: Vec<Point>,
    /// The ends of all pins, those at one point beside each other.
    pins: Vec<Point>,
    /// The wires and the buses.
    lines: Vec<Wire>,
}

impl Editor {
    /// How many pins of what is selected are not connected to anything.
    pub fn open_pins(&self) -> usize {
        self.open(&self.taken()).len()
    }

    /// Whether all pins that can be led out are of one part or block.
    pub fn is_one_part_open(&self) -> bool {
        let open = self.open(&self.taken());
        open.windows(2).all(|pair| pair[0].part == pair[1].part)
    }

    /// How long the wires out of the selected pins are at least, so that the
    /// labels at their ends do not lie over the symbols.
    pub fn lead_length(&self, with_part: bool) -> i64 {
        let open = self.open(&self.taken());
        // The text goes on from the end to the right, and so back over a wire
        // that leads to the left.
        let over = open.iter().filter(|pin| pin.out == Direction::Left);
        let widest = over.map(|pin| text_width(&pin.label(with_part), TEXT) + GRID);
        let widest = widest.max().unwrap_or_default().max(2 * GRID);
        (widest + GRID - 1) / GRID * GRID
    }

    /// Leads the pins of what is selected out that nothing is connected to yet,
    /// each with a wire and a label with its name, all in one step. Pins of
    /// blocks that stand for several nets get a bus. A pin for power with the
    /// name of a supply that the design has gets the symbol of that one. A pin
    /// whose wire would touch something else is left as it is, and so are those
    /// that a part does not connect inside.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if something cannot be added.
    pub fn lead_out(&mut self, leads: Leads) -> Result<Led, EditError> {
        let sheet = self.place.sheet;
        let mut taken = self.taken();
        let labels = self.project.schematic.labels.values();
        let supplies: HashMap<String, LabelKind> = labels
            .filter(|label| label.kind.is_global())
            .map(|label| (label.name.clone(), label.kind))
            .collect();
        let (mut led, mut objects) = (Led::default(), Vec::new());
        for pin in self.open(&taken) {
            let length = match leads.end {
                LeadEnd::NoConnect => 0,
                _ => leads.length,
            };
            let line = Wire {
                sheet,
                from: pin.at,
                to: beside(pin.at, pin.out, length),
            };
            if length > 0 && taken.is_in_way(&line) {
                led.left += 1;
                continue;
            }
            led.done += 1;
            let supply = pin.name.as_ref().filter(|_| pin.is_supply);
            let supply = supply.and_then(|name| supplies.get_key_value(name));
            let name = match supply {
                Some((name, _)) => name.clone(),
                None => pin.label(leads.with_part),
            };
            if length > 0 {
                taken.lines.push(line);
                taken.points.push(line.to);
                objects.push(match bus_members(&name) {
                    Some(_) => Object::Bus(line),
                    None => Object::Wire(line),
                });
            }
            let at = line.to;
            objects.extend(match leads.end {
                LeadEnd::Open => None,
                LeadEnd::Label(kind) => Some(Object::Label(Label {
                    sheet,
                    name,
                    kind: supply.map_or(kind, |(_, kind)| *kind),
                    at,
                })),
                LeadEnd::NoConnect => Some(Object::NoConnect(NoConnect { sheet, at })),
            });
        }
        let pins = match led.done {
            1 => "1 pin".to_string(),
            count => format!("{count} pins"),
        };
        let step = match leads.end {
            LeadEnd::NoConnect => format!("Mark {pins} as not connected"),
            _ => format!("Lead {pins} out"),
        };
        let commands = objects.into_iter();
        let commands = commands.map(|object| Command::Add(Id::new_v4(), object));
        self.execute(step, commands.collect())?;
        Ok(led)
    }

    /// The pins of what is selected that nothing is connected to.
    fn open(&self, taken: &Taken) -> Vec<Open> {
        let mut pins = Vec::new();
        for (id, part) in self.parts() {
            if self.selection.contains(&id) {
                pins.extend(self.pins_of_part(part));
            }
        }
        for (id, block) in &self.page.blocks {
            if self.selection.contains(id) {
                pins.extend(pins_of_block(block));
            }
        }
        pins.retain(|pin| !taken.is_connected(pin.at));
        // One column after the other, each from the top.
        pins.sort_by_key(|pin| (pin.at.x, pin.at.y));
        pins
    }

    fn pins_of_part(&self, part: &PlacedSymbol) -> Vec<Open> {
        let lib = part.lib.as_deref();
        let Some(info) = lib.and_then(|lib| self.project.libraries.symbol(lib)) else {
            return Vec::new();
        };
        let info = info.swapped(&part.swaps);
        let pins = info.pins_of(part.unit.as_deref());
        let pins = pins.filter(|pin| pin.kind != PinKind::Unconnected);
        let open = |pin: &Pin| {
            let at = part.place(pin.at)?;
            let further = part.place(beside(pin.at, opposite(pin.toward), GRID))?;
            // A pin named `~` has no name.
            let name = pin.name.clone();
            let name = name.filter(|name| !name.is_empty() && name != "~");
            Some(Open {
                at,
                out: direction(at, further),
                name,
                number: pin.number.clone(),
                part: part.reference.clone(),
                is_supply: matches!(pin.kind, PinKind::PowerIn | PinKind::PowerOut),
            })
        };
        pins.filter_map(open).collect()
    }

    fn taken(&self) -> Taken {
        let page = &self.page;
        let labels = page.labels.values().map(|label| label.at);
        let marks = page.no_connects.values().map(|mark| mark.at);
        let mut pins: Vec<Point> = self.index.pins.values().flatten().copied().collect();
        pins.sort_unstable_by_key(|at| (at.x, at.y));
        Taken {
            points: labels.chain(marks).collect(),
            pins,
            lines: (page.wires.values().chain(page.buses.values()).copied()).collect(),
        }
    }
}

impl Open {
    /// The name of its net. The number alone would say nothing.
    fn label(&self, with_part: bool) -> String {
        match &self.name {
            Some(name) if with_part && !self.part.is_empty() => format!("{}_{name}", self.part),
            Some(name) => name.clone(),
            None => format!("{}_{}", self.part, self.number),
        }
    }
}

impl Taken {
    /// Whether something is connected to the pin at a point.
    fn is_connected(&self, at: Point) -> bool {
        let place = |point: &Point| (point.x, point.y);
        let first = (self.pins).partition_point(|pin| place(pin) < place(&at));
        // Two pins at one point are connected with one another.
        self.pins.get(first + 1) == Some(&at)
            || self.points.contains(&at)
            || self.lines.iter().any(|line| line.contains(at))
    }

    /// Whether a wire out of a pin would be connected to something else too.
    fn is_in_way(&self, wire: &Wire) -> bool {
        let is_on = |at: &Point| *at != wire.from && wire.contains(*at);
        self.points.iter().chain(&self.pins).any(is_on)
            || (self.lines.iter())
                .any(|line| is_on(&line.from) || is_on(&line.to) || line.contains(wire.to))
    }
}

fn pins_of_block(block: &Block) -> Vec<Open> {
    let end = block.end();
    let open = |pin: &BlockPin| Open {
        at: pin.at,
        out: match pin.at {
            at if at.x == block.at.x => Direction::Left,
            at if at.x == end.x => Direction::Right,
            at if at.y == block.at.y => Direction::Up,
            _ => Direction::Down,
        },
        name: Some(pin.name.clone()),
        number: String::new(),
        part: block.name.clone(),
        is_supply: false,
    };
    block.pins.iter().map(open).collect()
}

/// The point that far from another in a direction.
fn beside(at: Point, to: Direction, length: i64) -> Point {
    let (x, y) = match to {
        Direction::Up => (0, -length),
        Direction::Down => (0, length),
        Direction::Left => (-length, 0),
        Direction::Right => (length, 0),
    };
    Point {
        x: at.x.saturating_add(x),
        y: at.y.saturating_add(y),
    }
}

fn opposite(way: Direction) -> Direction {
    match way {
        Direction::Up => Direction::Down,
        Direction::Down => Direction::Up,
        Direction::Left => Direction::Right,
        Direction::Right => Direction::Left,
    }
}

/// The direction from a point to one that is level with it or upright.
fn direction(from: Point, to: Point) -> Direction {
    match (to.x.cmp(&from.x), to.y.cmp(&from.y)) {
        (Ordering::Less, _) => Direction::Left,
        (Ordering::Greater, _) => Direction::Right,
        (_, Ordering::Less) => Direction::Up,
        _ => Direction::Down,
    }
}
