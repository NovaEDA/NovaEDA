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

/// Whether a file can hold this as the number of a pin.
pub(super) fn is_number(text: &str) -> bool {
    let is_bad = |c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"');
    !text.is_empty() && !text.starts_with(':') && !text.contains(is_bad)
}

/// The number after the highest one, or `1`. Numbers such as `A1` do not count.
pub(super) fn next_number(shapes: &[Shape]) -> String {
    let numbers = shapes.iter().filter_map(|shape| match shape {
        Shape::Pin(pin) => pin.number.parse::<u32>().ok(),
        _ => None,
    });
    let highest = numbers.max().unwrap_or(0);
    // Past the highest there is, letters keep it apart from the others.
    match highest.checked_add(1) {
        Some(next) => next.to_string(),
        None => format!("P{}", shapes.len() + 1),
    }
}
