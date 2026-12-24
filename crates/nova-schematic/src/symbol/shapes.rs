//! What is done to a single shape of a symbol.

use nova_core::{Direction, Shape};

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
