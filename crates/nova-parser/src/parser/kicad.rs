//! Taking over symbol libraries of KiCad, the `.kicad_sym` files.
//!
//! The two programs differ, so some things are changed on the way:
//!
//! - `y` grows upward in KiCad and downward here.
//! - Circles and curves become straight pieces. Text in drawings is left out.
//! - The units of a part with several are put side by side in one symbol, and
//!   the second drawing style is left out.
//! - A footprint name is kept as the field `kicad-footprint`, and a data sheet
//!   only if it is a web address.
//! - Power symbols are left out: Nova draws them as power labels.
//! - `/` in a symbol name becomes `_`.

use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::path::Path;

use nova_core::{
    Direction, Entry, Field, Link, LinkKind, Pin, PinKind, Point, Shape, SymbolInfo, SymbolLibrary,
};

use crate::parser::sexpr::{self, FileError, Node, ParseError, Value};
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
/// use nova_parser::parser::kicad::import_kicad_sym_str;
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
            for (_, property) in children(ancestor, "property") {
                let (Some(key), Some(value)) = (
                    property.first().and_then(word),
                    property.get(1).and_then(word),
                ) else {
                    continue;
                };
                match properties.iter_mut().find(|(known, _)| *known == key) {
                    Some(known) => known.1 = value,
                    None => properties.push((key, value)),
                }
            }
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
            info.shapes = shapes(base, rest)?;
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

/// The first word of a list and what follows it.
fn list<'a, 'b>(node: &'b Node<'a>) -> Option<(&'b str, &'b [Node<'a>])> {
    let Value::List(items) = &node.value else {
        return None;
    };
    let (first, rest) = items.split_first()?;
    Some((first.as_atom().ok()?, rest))
}

/// The text of a word or a string.
fn word<'b>(node: &'b Node) -> Option<&'b str> {
    match &node.value {
        Value::Atom(text) | Value::Str(text) => Some(text),
        Value::List(_) => None,
    }
}

/// The lists among `items` that start with `name`.
fn children<'a, 'b>(
    items: &'b [Node<'a>],
    name: &'static str,
) -> impl Iterator<Item = (&'b Node<'a>, &'b [Node<'a>])> {
    items.iter().filter_map(move |node| match list(node) {
        Some((found, rest)) if found == name => Some((node, rest)),
        _ => None,
    })
}

fn find<'a, 'b>(items: &'b [Node<'a>], name: &'static str) -> Option<&'b [Node<'a>]> {
    children(items, name).next().map(|(_, rest)| rest)
}

/// The name, or the name with a number that makes it new.
fn unused(names: &mut HashSet<String>, name: &str) -> String {
    let name = if name.is_empty() { "unnamed" } else { name };
    let mut candidate = name.to_string();
    let mut number = 1;
    while !names.insert(candidate.clone()) {
        number += 1;
        candidate = format!("{name}_{number}");
    }
    candidate
}

/// Text on one line, without characters that no file holds.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// What the properties say about a symbol. The name and the drawing are left
/// to the caller.
fn info_of(properties: &[(&str, &str)]) -> SymbolInfo {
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

/// The drawing of a symbol, from its parts named `<base>_<unit>_<style>`.
fn shapes(base: &str, items: &[Node]) -> Result<Vec<Shape>, ParseError> {
    // By unit; unit 0 belongs to all of them.
    let mut units: Vec<(u32, Vec<Shape>)> = Vec::new();
    for (node, rest) in children(items, "symbol") {
        let name = rest.first().and_then(word).unwrap_or_default();
        let numbers = (name.strip_prefix(base))
            .and_then(|end| end.strip_prefix('_'))
            .and_then(|end| end.split_once('_'))
            .and_then(|(unit, style)| Some((unit.parse().ok()?, style.parse::<u32>().ok()?)));
        let Some((unit, style)) = numbers else {
            return Err(node.error(format!("cannot tell which part of {base:?} {name:?} is")));
        };
        if style > 1 {
            continue;
        }
        let index = match units.iter().position(|(known, _)| *known == unit) {
            Some(index) => index,
            None => {
                units.push((unit, Vec::new()));
                units.len() - 1
            }
        };
        for item in &rest[1..] {
            add_shapes(item, &mut units[index].1)?;
        }
    }
    units.sort_by_key(|(unit, _)| *unit);

    let common = match units.first() {
        Some((0, _)) => units.remove(0).1,
        _ => Vec::new(),
    };
    if units.is_empty() {
        units.push((1, Vec::new()));
    }
    let mut all = Vec::new();
    let mut pins = HashSet::new();
    let mut right: Option<i64> = None;
    for (index, (_, own)) in units.into_iter().enumerate() {
        // Shared pins are there once; the shared drawing is in every unit.
        let shared = (common.iter())
            .filter(|shape| index == 0 || !matches!(shape, Shape::Pin(_)))
            .cloned();
        let mut unit: Vec<Shape> = shared.chain(own).collect();
        let Some((low, high)) = span(&unit) else {
            continue;
        };
        let shift = right.map_or(0, |right| {
            let needed = right.saturating_add(UNIT_GAP).saturating_sub(low);
            needed.div_euclid(UNIT_GRID).saturating_add(1) * UNIT_GRID
        });
        for shape in &mut unit {
            move_right(shape, shift);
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

/// The least and greatest `x` of a drawing.
fn span(shapes: &[Shape]) -> Option<(i64, i64)> {
    shapes
        .iter()
        .flat_map(|shape| match shape {
            Shape::Box { from, to } | Shape::Stroke { from, to } => [from.x, to.x],
            Shape::Pin(pin) => [pin.at.x, pin.at.x],
        })
        .fold(None, |span, x| {
            let (low, high) = span.unwrap_or((x, x));
            Some((low.min(x), high.max(x)))
        })
}

fn move_right(shape: &mut Shape, by: i64) {
    let step = |point: &mut Point| point.x = point.x.saturating_add(by);
    match shape {
        Shape::Box { from, to } | Shape::Stroke { from, to } => {
            step(from);
            step(to);
        }
        Shape::Pin(pin) => step(&mut pin.at),
    }
}

/// A number of millimeters.
fn number(node: &Node) -> Result<f64, ParseError> {
    word(node)
        .and_then(|text| text.parse::<f64>().ok())
        // Far beyond any drawing, and safely within an `i64` in nanometers.
        .filter(|value| value.is_finite() && value.abs() < 1e6)
        .ok_or_else(|| node.error("expected a number"))
}

/// The two numbers of a list such as `(start 1 2)`.
fn pair(node: &Node, items: &[Node], name: &'static str) -> Result<(f64, f64), ParseError> {
    match find(items, name) {
        Some([x, y, ..]) => Ok((number(x)?, number(y)?)),
        _ => Err(node.error(format!("needs `{name}` with two numbers"))),
    }
}

/// A KiCad position in Nova's coordinates, where `y` grows downward.
fn point((x, y): (f64, f64)) -> Point {
    let nanometers = |value: f64| (value * 1e6).round() as i64;
    Point {
        x: nanometers(x),
        y: nanometers(-y),
    }
}

fn add_strokes(shapes: &mut Vec<Shape>, points: impl IntoIterator<Item = (f64, f64)>) {
    let mut last = None;
    for next in points.into_iter().map(point) {
        if let Some(from) = last
            && from != next
        {
            shapes.push(Shape::Stroke { from, to: next });
        }
        last = Some(next);
    }
}

/// Adds what one item of a symbol's part draws. Text and unknown items draw
/// nothing.
fn add_shapes(node: &Node, shapes: &mut Vec<Shape>) -> Result<(), ParseError> {
    let Some((name, items)) = list(node) else {
        return Ok(());
    };
    match name {
        "rectangle" => shapes.push(Shape::Box {
            from: point(pair(node, items, "start")?),
            to: point(pair(node, items, "end")?),
        }),
        "polyline" => add_strokes(shapes, points(node, items)?),
        "circle" => {
            let center = pair(node, items, "center")?;
            let radius = match find(items, "radius") {
                Some([radius, ..]) => number(radius)?,
                _ => return Err(node.error("a circle needs `radius`")),
            };
            add_strokes(shapes, arc_points(center, radius, 0.0, 2.0 * PI, 16));
        }
        "arc" => {
            let start = pair(node, items, "start")?;
            let middle = pair(node, items, "mid")?;
            let end = pair(node, items, "end")?;
            match circle_through(start, middle, end) {
                Some((center, radius)) => {
                    let angle = |(x, y): (f64, f64)| (y - center.1).atan2(x - center.0);
                    let turn = |to: (f64, f64)| (angle(to) - angle(start)).rem_euclid(2.0 * PI);
                    // Counter-clockwise, unless the middle is then not passed.
                    let mut sweep = turn(end);
                    if turn(middle) > sweep {
                        sweep -= 2.0 * PI;
                    }
                    let pieces = ((sweep.abs() / (PI / 8.0)).ceil() as usize).max(2);
                    let curve = arc_points(center, radius, angle(start), sweep, pieces);
                    add_strokes(shapes, curve);
                }
                None => add_strokes(shapes, [start, middle, end]),
            }
        }
        "bezier" => {
            let controls = points(node, items)?;
            let [a, b, c, d] = controls[..] else {
                return Err(node.error("a curve needs four points"));
            };
            add_strokes(
                shapes,
                (0..=8).map(|step| {
                    let t = f64::from(step) / 8.0;
                    let s = 1.0 - t;
                    let mix = |a: f64, b: f64, c: f64, d: f64| {
                        s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d
                    };
                    (mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1))
                }),
            );
        }
        "pin" => {
            if let Some(pin) = pin(node, items)? {
                shapes.push(Shape::Pin(pin));
            }
        }
        _ => {}
    }
    Ok(())
}

/// The points of a `(pts (xy 1 2) …)` list.
fn points(node: &Node, items: &[Node]) -> Result<Vec<(f64, f64)>, ParseError> {
    let list = find(items, "pts").ok_or_else(|| node.error("needs `pts`"))?;
    children(list, "xy")
        .map(|(node, rest)| match rest {
            [x, y] => Ok((number(x)?, number(y)?)),
            _ => Err(node.error("a point needs two numbers")),
        })
        .collect()
}

fn arc_points(
    center: (f64, f64),
    radius: f64,
    start: f64,
    sweep: f64,
    pieces: usize,
) -> impl Iterator<Item = (f64, f64)> {
    (0..=pieces).map(move |piece| {
        let angle = start + sweep * piece as f64 / pieces as f64;
        (
            center.0 + radius * angle.cos(),
            center.1 + radius * angle.sin(),
        )
    })
}

/// The center and radius of the circle through three points, unless they are
/// on one line.
fn circle_through(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> Option<((f64, f64), f64)> {
    let d = 2.0 * (a.0 * (b.1 - c.1) + b.0 * (c.1 - a.1) + c.0 * (a.1 - b.1));
    if d.abs() < 1e-9 {
        return None;
    }
    let square = |p: (f64, f64)| p.0 * p.0 + p.1 * p.1;
    let (a2, b2, c2) = (square(a), square(b), square(c));
    let x = (a2 * (b.1 - c.1) + b2 * (c.1 - a.1) + c2 * (a.1 - b.1)) / d;
    let y = (a2 * (c.0 - b.0) + b2 * (a.0 - c.0) + c2 * (b.0 - a.0)) / d;
    Some(((x, y), (a.0 - x).hypot(a.1 - y)))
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
    // A number is written without quotes in a Nova file.
    let number: String = (clean(text("number").unwrap_or_default()).chars())
        .map(|c| match c {
            '(' | ')' | '"' => '_',
            _ if c.is_whitespace() => '_',
            _ => c,
        })
        .collect();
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
fn without_overbars(name: &str) -> String {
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
