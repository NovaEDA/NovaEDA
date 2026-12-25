//! What is done to a single shape of a symbol.

use std::collections::HashSet;

use nova_core::{Direction, Pin, PinKind, Shape, next_pin_number};

/// The names and numbers that the pins of a symbol have.
pub(super) struct Names {
    numbers: HashSet<String>,
    names: HashSet<String>,
}

impl Names {
    pub(super) fn of(shapes: &[Shape]) -> Self {
        let pins = shapes.iter().filter_map(|shape| match shape {
            Shape::Pin(pin) => Some(pin),
            _ => None,
        });
        Names {
            numbers: pins.clone().map(|pin| pin.number.clone()).collect(),
            names: pins.filter_map(|pin| pin.name.clone()).collect(),
        }
    }

    /// Gives a copy of a pin the next free number and name. Many pins for
    /// power have the same name, and keep it.
    pub(super) fn rename(&mut self, pin: &mut Pin) {
        pin.number = next_pin_number(self.numbers.iter().map(String::as_str));
        self.numbers.insert(pin.number.clone());
        if matches!(pin.kind, PinKind::PowerIn | PinKind::PowerOut) {
            return;
        }
        if let Some(name) = &mut pin.name {
            while self.names.contains(name)
                && let Some(next) = next_name(name)
            {
                *name = next;
            }
            self.names.insert(name.clone());
        }
    }
}

/// The name with the number at its end one higher, which stays as long as it
/// was: after `IO09` comes `IO10`.
fn next_name(name: &str) -> Option<String> {
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let number = &name[stem.len()..];
    let next = number.parse::<u32>().ok()?.checked_add(1)?;
    Some(format!("{stem}{next:0width$}", width = number.len()))
}

/// The direction after a quarter turn counter-clockwise.
pub(super) fn turned(toward: Direction) -> Direction {
    match toward {
        Direction::Up => Direction::Left,
        Direction::Left => Direction::Down,
        Direction::Down => Direction::Right,
        Direction::Right => Direction::Up,
    }
}

/// The direction seen in a mirror beside it.
pub(super) fn mirrored(toward: Direction) -> Direction {
    match toward {
        Direction::Left => Direction::Right,
        Direction::Right => Direction::Left,
        other => other,
    }
}

/// What a step calls the shape.
pub(super) fn name_of(shape: &Shape) -> String {
    match shape {
        Shape::Box { .. } => "box".to_string(),
        Shape::Stroke { .. } => "line".to_string(),
        Shape::Arc { .. } => "arc".to_string(),
        Shape::Circle { .. } => "circle".to_string(),
        Shape::Polygon { .. } => "polygon".to_string(),
        Shape::Text(_) => "text".to_string(),
        Shape::Pin(pin) => format!("pin {}", pin.number),
    }
}
