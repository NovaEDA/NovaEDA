//! Taking over symbol libraries of KiCad, the `.kicad_sym` files.
//!
//! The two programs differ, so some things are changed on the way:
//!
//! - `y` grows upward in KiCad and downward here.
//! - Curves with control points become straight pieces.
//! - The units of a part with several are put side by side in one symbol, and
//!   the second drawing style is left out.
//! - A footprint name is kept as the field `kicad-footprint`, and a data sheet
//!   only if it is a web address.
//! - Power symbols are left out: Nova draws them as power labels.
//! - `/` in a symbol name becomes `_`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use nova_core::{
    Area, Direction, Entry, Field, Link, LinkKind, Pin, PinKind, Point, Shape, SymbolInfo,
    SymbolLibrary,
};

use super::{children, effects, find, is_filled, is_yes, list, number, pair, points, word};
use crate::import::build::schematic::upward_point as point;
use crate::import::build::{Room, clean, clean_number, millidegrees, unused};
use crate::import::curves::{self, Curve};
use crate::parser::sexpr::{self, FileError, Node, ParseError};
use crate::parser::sym_parser::serialize_sym;
use crate::utils::path::is_url;

/// The space between the units of one part.
const UNIT_GAP: i64 = 5_080_000;

/// The pins of a symbol are on this grid, so units are moved by multiples.
const UNIT_GRID: i64 = 2_540_000;

/// How many symbols a symbol may be derived through.
const MAX_PARENTS: usize = 16;

/// What [`import_kicad_sym`] made of a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    /// The symbols.
    pub library: SymbolLibrary,
    /// The names of the power symbols, which were left out.
    pub skipped: Vec<String>,
}

/// Reads a KiCad symbol library. The library is named after the file.
///
/// # Errors
///
/// Returns [`FileError::Io`] if the file cannot be read, and otherwise the
/// errors of [`import_kicad_sym_str`].
pub fn import_kicad_sym(path: impl AsRef<Path>, name: &str) -> Result<Imported, FileError> {
    import_kicad_sym_str(&std::fs::read_to_string(path)?, name)
}

/// Reads a KiCad symbol library from text, as a library called `name`.
///
/// # Errors
///
/// Returns [`FileError::Parse`] if the text is not a KiCad symbol library or
/// a part of it cannot be understood.
///
/// # Examples
///
/// ```
/// use nova_parser::import::kicad::import_kicad_sym_str;
///
/// let text = r#"(kicad_symbol_lib (symbol "R"))"#;
/// let imported = import_kicad_sym_str(text, "mine")?;
/// assert_eq!(imported.library.entries.len(), 1);
/// # Ok::<(), nova_parser::parser::sexpr::FileError>(())
/// ```
pub fn import_kicad_sym_str(text: &str, name: &str) -> Result<Imported, FileError> {
    let root = sexpr::parse(text)?;
    let Some(("kicad_symbol_lib", items)) = list(&root) else {
        return Err(root.error("this is not a KiCad symbol library").into());
    };
    if name.is_empty() || name.contains('/') {
        return Err(root
            .error("a library name must not be empty or contain `/`")
            .into());
    }

    let symbols: Vec<(&Node, String, &[Node])> = children(items, "symbol")
        .map(|(node, rest)| {
            let name = rest.first().and_then(word);
            let name = name.ok_or_else(|| node.error("a symbol needs a name"))?;
            Ok((node, name.to_string(), rest))
        })
        .collect::<Result<_, ParseError>>()?;
    let by_name: HashMap<&str, &[Node]> = (symbols.iter())
        .map(|(_, name, rest)| (name.as_str(), *rest))
        .collect();

    let mut room = Room::default();
    let mut entries = Vec::new();
    let mut skipped = Vec::new();
    let mut names = HashSet::new();
    for (node, name, rest) in &symbols {
        // The symbol and those it is derived from, itself first.
        let mut family: Vec<(&str, &[Node])> = vec![(name, rest)];
        while let Some(parent) = find(family[family.len() - 1].1, "extends") {
            let parent_name = parent.first().and_then(word).unwrap_or_default();
            let found = by_name.get_key_value(parent_name);
            let Some((&parent_name, &parent)) = found else {
                let message = format!("no symbol {parent_name:?} to derive from");
                return Err(node.error(message).into());
            };
            if family.len() > MAX_PARENTS {
                return Err(node.error("this symbol is derived from itself").into());
            }
            family.push((parent_name, parent));
        }

        let mut properties: Vec<(&str, &str)> = Vec::new();
        for (_, ancestor) in family.iter().rev() {
            add_properties(&mut properties, ancestor);
        }
        let is_power = family.iter().any(|(_, rest)| find(rest, "power").is_some())
            || properties
                .iter()
                .any(|&(key, value)| key == "Reference" && value.starts_with('#'));
        if is_power {
            skipped.push(name.clone());
            continue;
        }

        // The drawing is that of the nearest symbol that has one.
        let drawn = (family.iter()).find(|(_, rest)| find(rest, "symbol").is_some());
        let mut info = info_of(&properties);
        info.name = unused(&mut names, &name.replace('/', "_"));
        if let Some((base, rest)) = drawn {
            info.shapes = shapes(base, rest, &mut room)?;
        }
        entries.push(Entry::Symbol(info));
    }

    let library = SymbolLibrary {
        name: name.to_string(),
        entries,
    };
    // Refuse now what could not be saved.
    serialize_sym(&library)?;
    Ok(Imported { library, skipped })
}

/// Adds the properties of a symbol to those it takes over.
pub(super) fn add_properties<'b>(properties: &mut Vec<(&'b str, &'b str)>, items: &'b [Node]) {
    for (_, property) in children(items, "property") {
        let mut words = property.iter().filter_map(word);
        let (Some(key), Some(value)) = (words.next(), words.next()) else {
            continue;
        };
        match properties.iter_mut().find(|(known, _)| *known == key) {
            Some(known) => known.1 = value,
            None => properties.push((key, value)),
        }
    }
}

/// What the properties say about a symbol. The name and the drawing are left
/// to the caller.
pub(super) fn info_of(properties: &[(&str, &str)]) -> SymbolInfo {
    let mut info = SymbolInfo::default();
    let mut fields = HashSet::new();
    for &(key, value) in properties {
        let value = clean(value);
        if value.is_empty() || value == "~" {
            continue;
        }
        match key {
            "Reference" => {
                let prefix = value.trim_end_matches(['?', '0', '1', '2', '3', '4']);
                info.prefix = Some(prefix.to_string()).filter(|prefix| !prefix.is_empty());
            }
            "Description" | "ki_description" => info.about = Some(value),
            "ki_keywords" => {
                for tag in value.split_whitespace() {
                    if !info.tags.iter().any(|known| known == tag) {
                        info.tags.push(tag.to_string());
                    }
                }
            }
            "Datasheet" => {
                if is_url(&value) {
                    info.links.push(Link {
                        kind: LinkKind::Datasheet,
                        target: value,
                        about: None,
                    });
                }
            }
            "Value" | "ki_fp_filters" | "ki_locked" => {}
            _ => {
                let name = match key {
                    "Footprint" => "kicad-footprint".to_string(),
                    _ => clean(key),
                };
                if fields.insert(name.clone()) {
                    info.fields.push(Field { name, value });
                }
            }
        }
    }
    info
}

/// The drawing of a symbol, its units side by side.
fn shapes(base: &str, items: &[Node], room: &mut Room) -> Result<Vec<Shape>, ParseError> {
    let Drawing { common, mut units } = drawing(base, items, 1, room)?;
    if units.is_empty() {
        units.push((1, UnitDrawing::default()));
    }
    let mut all = Vec::new();
    let mut pins = HashSet::new();
    let mut right: Option<i64> = None;
    for (index, (_, own)) in units.into_iter().enumerate() {
        // Shared pins are there once; the shared drawing is in every unit.
        if let Some(node) = items.first() {
            room.take_shapes(&common.shapes)
                .map_err(|why| node.error(why))?;
        }
        let shared = (common.shapes.iter())
            .filter(|shape| index == 0 || !matches!(shape, Shape::Pin(_)))
            .cloned();
        let mut unit: Vec<Shape> = shared.chain(own.shapes).collect();
        let Some((low, high)) = span(&unit) else {
            continue;
        };
        let shift = right.map_or(0, |right| {
            let needed = right.saturating_add(UNIT_GAP).saturating_sub(low);
            needed.div_euclid(UNIT_GRID).saturating_add(1) * UNIT_GRID
        });
        for shape in &mut unit {
            *shape = shape.map(|point| Point {
                x: point.x.saturating_add(shift),
                ..point
            });
        }
        right = Some(high.saturating_add(shift));
        unit.retain(|shape| match shape {
            Shape::Pin(pin) => pins.insert(pin.number.clone()),
            _ => true,
        });
        all.extend(unit);
    }
    Ok(all)
}

/// What a symbol draws, by unit.
pub(super) struct Drawing {
    /// What belongs to every unit.
    pub(super) common: UnitDrawing,
    /// The units with something of their own, in order.
    pub(super) units: Vec<(u32, UnitDrawing)>,
}

#[derive(Default)]
pub(super) struct UnitDrawing {
    pub(super) shapes: Vec<Shape>,
    /// Where hidden supply pins are, and their names. In KiCad such a pin is
    /// on the global net of its name, whatever the sheet shows.
    pub(super) supplies: Vec<(Point, String)>,
}

/// Reads the drawing of a symbol from its parts named
/// `<base>_<unit>_<style>`. `style` is 1, or 2 for the second way that some
/// symbols are drawn.
pub(super) fn drawing(
    base: &str,
    items: &[Node],
    style: u32,
    room: &mut Room,
) -> Result<Drawing, ParseError> {
    let mut units: Vec<(u32, UnitDrawing)> = Vec::new();
    for (node, rest) in children(items, "symbol") {
        let name = rest.first().and_then(word).unwrap_or_default();
        let numbers = (name.strip_prefix(base))
            .and_then(|end| end.strip_prefix('_'))
            .and_then(|end| end.split_once('_'))
            .and_then(|(unit, style)| Some((unit.parse().ok()?, style.parse::<u32>().ok()?)));
        let Some((unit, own_style)) = numbers else {
            return Err(node.error(format!("cannot tell which part of {base:?} {name:?} is")));
        };
        if own_style != 0 && own_style != style {
            continue;
        }
        let index = match units.iter().position(|(known, _)| *known == unit) {
            Some(index) => index,
            None => {
                units.push((unit, UnitDrawing::default()));
                units.len() - 1
            }
        };
        for item in &rest[1..] {
            add_shapes(item, &mut units[index].1, room)?;
        }
    }
    units.sort_by_key(|(unit, _)| *unit);
    let common = match units.first() {
        Some((0, _)) => units.remove(0).1,
        _ => UnitDrawing::default(),
    };
    Ok(Drawing { common, units })
}

/// The least and greatest `x` of a drawing.
fn span(shapes: &[Shape]) -> Option<(i64, i64)> {
    let area = Area::around(shapes.iter().flat_map(Shape::reach))?;
    Some((area.from.x, area.to.x))
}

/// Adds what one item of a symbol's part draws. Unknown items draw nothing.
fn add_shapes(node: &Node, drawing: &mut UnitDrawing, room: &mut Room) -> Result<(), ParseError> {
    let Some((name, items)) = list(node) else {
        return Ok(());
    };
    let shapes = &mut drawing.shapes;
    let known = shapes.len();
    let mut add = |curve: Curve| curve.downward().add_to_symbol(is_filled("", items), shapes);
    match name {
        "rectangle" => shapes.push(Shape::Box {
            from: point(pair(node, items, "start")?),
            to: point(pair(node, items, "end")?),
        }),
        "polyline" => {
            let spots = points(node, items)?;
            let is_closed = spots.len() > 3 && spots.first() == spots.last();
            // One that is filled is closed for that.
            add(match is_closed || is_filled("", items) && spots.len() > 2 {
                true => Curve::Closed(spots),
                false => Curve::Open(spots),
            });
        }
        "circle" => {
            let center = pair(node, items, "center")?;
            let radius = match find(items, "radius") {
                Some([radius, ..]) => number(radius)?,
                _ => return Err(node.error("a circle needs `radius`")),
            };
            add(Curve::Circle { center, radius });
        }
        "arc" => {
            let [start, middle, end] = ["start", "mid", "end"].map(|name| pair(node, items, name));
            add(Curve::Arc([start?, middle?, end?]));
        }
        "bezier" => {
            let controls = <[_; 4]>::try_from(points(node, items)?);
            let controls = controls.map_err(|_| node.error("a curve needs four points"))?;
            add(curves::bezier(controls));
        }
        "text" => {
            let effects = effects(items)?;
            let turn = match find(items, "at") {
                Some([_, _, angle, ..]) => number(angle)?,
                _ => 0.0,
            };
            // In symbols the angles of texts are in tenths of a degree.
            let turn = millidegrees(if turn.abs() < 360.0 {
                turn
            } else {
                turn / 10.0
            });
            let says = items.first().and_then(word).unwrap_or_default();
            let (x, y) = pair(node, items, "at")?;
            let text = curves::text(says, (x, -y), effects.align, effects.size, turn);
            shapes.extend(text.filter(|_| !effects.is_hidden).map(Shape::Text));
        }
        "pin" => {
            if let Some(pin) = pin(node, items)? {
                let is_hidden =
                    (items.iter()).any(|item| word(item) == Some("hide")) || is_yes(items, "hide");
                if let (PinKind::PowerIn, true, Some(name)) = (pin.kind, is_hidden, &pin.name) {
                    drawing.supplies.push((pin.at, name.clone()));
                }
                // Several pins at one point can be written as one.
                let numbers = stacked(&pin.number);
                let name = pin.name.as_deref().unwrap_or_default();
                room.take(numbers.len(), name.len())
                    .map_err(|why| node.error(why))?;
                shapes.extend(numbers.into_iter().map(|number| {
                    Shape::Pin(Pin {
                        number,
                        ..pin.clone()
                    })
                }));
            }
        }
        _ => {}
    }
    room.take_shapes(&shapes[known..])
        .map_err(|why| node.error(why))
}

/// The numbers of pins written as one, such as `[1-3,8]`.
pub(super) fn stacked(number: &str) -> Vec<String> {
    /// More pins than any part has.
    const MOST: usize = 10_000;
    /// More letters than are in front of any number, each of which gets them.
    const MOST_LETTERS: usize = 100;
    let whole = vec![number.to_string()];
    let Some(inside) = (number.strip_prefix('[')).and_then(|rest| rest.strip_suffix(']')) else {
        return whole;
    };
    let mut numbers = Vec::new();
    for item in inside.split(',').map(|item| item.trim_matches([' ', '_'])) {
        let Some((from, to)) = item.split_once('-') else {
            numbers.push(item.to_string());
            continue;
        };
        // Both ends have the same letters in front, such as `A1-A4`.
        let letters = from.trim_end_matches(|c: char| c.is_ascii_digit());
        let ends = (to.strip_prefix(letters))
            .filter(|_| letters.len() <= MOST_LETTERS)
            .and_then(|to| Some((from[letters.len()..].parse::<u32>().ok()?, to.parse().ok()?)));
        match ends {
            Some((from, to))
                if from <= to && numbers.len().saturating_add((to - from) as usize) < MOST =>
            {
                numbers.extend((from..=to).map(|number| format!("{letters}{number}")));
            }
            _ => return whole,
        }
    }
    if numbers.iter().any(String::is_empty) {
        return whole;
    }
    numbers
}

/// Reads `(pin <type> <shape> (at x y angle) (length l) (name n) (number n))`.
/// A pin without a number cannot be connected and gives `None`.
fn pin(node: &Node, items: &[Node]) -> Result<Option<Pin>, ParseError> {
    let kind = match items.first().and_then(word) {
        Some("input") => PinKind::Input,
        Some("output") => PinKind::Output,
        Some("bidirectional") => PinKind::Bidirectional,
        Some("tri_state") => PinKind::TriState,
        Some("power_in") => PinKind::PowerIn,
        Some("power_out") => PinKind::PowerOut,
        Some("open_collector" | "open_emitter") => PinKind::OpenDrain,
        Some("no_connect") => PinKind::Unconnected,
        _ => PinKind::Passive,
    };
    let (at, angle) = match find(items, "at") {
        Some([x, y, angle, ..]) => ((number(x)?, number(y)?), number(angle)?),
        Some([x, y]) => ((number(x)?, number(y)?), 0.0),
        _ => return Err(node.error("a pin needs `at`")),
    };
    let toward = match (angle.round() as i64).rem_euclid(360) {
        0 => Direction::Right,
        90 => Direction::Up,
        180 => Direction::Left,
        270 => Direction::Down,
        _ => return Err(node.error("a pin must point left, right, up or down")),
    };
    let length = match find(items, "length") {
        Some([length, ..]) => point((number(length)?, 0.0)).x.max(0),
        _ => return Err(node.error("a pin needs `length`")),
    };
    let text = |name| {
        find(items, name)
            .and_then(|rest| rest.first())
            .and_then(word)
    };
    let number = clean_number(text("number").unwrap_or_default());
    if number.is_empty() {
        return Ok(None);
    }
    let name = clean(text("name").unwrap_or_default());
    let name = Some(without_overbars(&name)).filter(|name| !name.is_empty() && name != "~");
    Ok(Some(Pin {
        number,
        kind,
        name,
        at: point(at),
        length,
        toward,
    }))
}

/// KiCad draws a bar over `~{RESET}`; here it is written `/RESET`.
pub(super) fn without_overbars(name: &str) -> String {
    let mut text = String::with_capacity(name.len());
    let mut rest = name.chars().peekable();
    // For each open brace, whether it started a bar.
    let mut braces = Vec::new();
    while let Some(character) = rest.next() {
        match character {
            '~' if rest.peek() == Some(&'{') => {
                rest.next();
                braces.push(true);
                text.push('/');
            }
            '{' => {
                braces.push(false);
                text.push('{');
            }
            '}' => {
                if braces.pop() != Some(true) {
                    text.push('}');
                }
            }
            _ => text.push(character),
        }
    }
    text
}
