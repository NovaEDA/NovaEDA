//! The units of the parts of a schematic.
//!
//! In other programs a pin can be in several units of a part. In Nova it is in
//! one of them, and labels join it to where the others had it.

use std::collections::{HashMap, HashSet};

use nova_core::{LabelKind, Point, PointIndex, Shape, SymbolInfo, SymbolUnit};

use super::Room;
use super::page::{NewLabel, Page, Reach, Unit};
use super::schematic::{Part, supply_kind};

/// Leaves each pin of a symbol there once, in the first unit that has it. A
/// unit for which `is_placed` holds comes before the others.
pub(crate) fn share_out_pins(info: &mut SymbolInfo, is_placed: impl Fn(&str) -> bool) {
    let mut seen = HashSet::new();
    let mut is_new = |shape: &Shape| {
        let number = shape.pin().map(|pin| &pin.number);
        number.is_none_or(|number| seen.insert(number.clone()))
    };
    let (placed, others): (Vec<_>, Vec<_>) =
        (info.units.iter_mut()).partition(|unit| is_placed(&unit.name));
    let mut units = placed.into_iter().chain(others).peekable();
    if units.peek().is_some() {
        // All units have these, so the first one gets them.
        let shared: Vec<Shape> = (info.shapes)
            .extract_if(.., |shape| shape.pin().is_some())
            .collect();
        let mut shared = Some(shared);
        for unit in units {
            unit.shapes
                .splice(0..0, shared.take().into_iter().flatten());
            unit.shapes.retain(&mut is_new);
        }
    } else {
        info.shapes.retain(is_new);
    }
}

/// Lets a unit of a symbol look like this, as those of one part can be drawn in
/// different styles. `common` is what all units have in the style of this one.
pub(crate) fn draw_unit(
    info: &mut SymbolInfo,
    name: &str,
    common: Vec<Shape>,
    mut own: Vec<Shape>,
    room: &mut Room,
) -> Result<(), &'static str> {
    if info.shapes != common {
        // They have nothing in common, so that each gets all of its drawing.
        for unit in &mut info.units {
            room.take_shapes(&info.shapes)?;
            unit.shapes.splice(0..0, info.shapes.iter().cloned());
        }
        info.shapes.clear();
        own.splice(0..0, common);
    }
    match info.units.iter_mut().find(|unit| unit.name == name) {
        Some(unit) => unit.shapes = own,
        None => info.units.push(SymbolUnit {
            name: name.to_string(),
            shapes: own,
        }),
    }
    Ok(())
}

/// A pin that a symbol has only at another place.
struct Moved<'a> {
    page: usize,
    at: Point,
    /// The part, and the number of the pin.
    pin: (usize, &'a str),
    /// The page and the place where the symbol has it.
    home: (usize, Point),
}

/// The labels that join pins to all places where a part has them, each with the
/// number of its page. `units` are those of each part, with their pages. The
/// pins of the symbols are as [`share_out_pins`] leaves them.
///
/// Where nothing leads to such a place, there is no label.
pub(super) fn join_pins(
    parts: &[Part],
    units: &[Vec<(usize, Unit)>],
    pages: &[Page],
    names: &[String],
    room: &mut Room,
) -> Result<Vec<(usize, NewLabel)>, &'static str> {
    let mut kept: HashSet<(usize, Point)> = HashSet::new();
    let mut moved = Vec::new();
    let mut supplies: Vec<(usize, Point, &str)> = Vec::new();
    for (index, (part, units)) in parts.iter().zip(units).enumerate() {
        let mut homes: HashMap<&str, (usize, Point)> = HashMap::new();
        for (page, unit) in in_order(part, units) {
            for pin in unit.shapes.iter().filter_map(Shape::pin) {
                let place = (page, unit.place.point(pin.at));
                let home = *homes.entry(&pin.number).or_insert(place);
                if home == place {
                    kept.insert(place);
                } else {
                    moved.push(Moved {
                        page,
                        at: place.1,
                        pin: (index, &pin.number),
                        home,
                    });
                }
            }
            let own = unit.supplies.iter();
            supplies.extend(own.map(|(at, name)| (page, unit.place.point(*at), name.as_str())));
        }
    }

    let is_used = used_places(&moved, &supplies, pages);
    let is_used = |place| kept.contains(&place) || is_used.contains(&place);
    let mut labels = Vec::new();
    let mut joined = HashSet::new();
    for Moved {
        page,
        at,
        pin,
        home,
    } in moved
    {
        if !is_used((page, at)) {
            continue;
        }
        let (part, number) = pin;
        let name = &names[part];
        let first = joined.insert(pin).then_some(home);
        for (page, at) in first.into_iter().chain([(page, at)]) {
            room.take(1, size_of::<NewLabel>() + name.len() + number.len())?;
            let label = NewLabel {
                name: format!("{name}.{number}"),
                kind: LabelKind::Signal,
                at,
                reach: Reach::Link,
                id: None,
            };
            labels.push((page, label));
        }
    }
    for (page, at, name) in supplies
        .into_iter()
        .filter(|(page, at, _)| is_used((*page, *at)))
    {
        room.take(1, size_of::<NewLabel>() + name.len())?;
        let label = NewLabel {
            name: name.to_string(),
            kind: supply_kind(name),
            at,
            reach: Reach::Global,
            id: None,
        };
        labels.push((page, label));
    }
    Ok(labels)
}

/// The placed units of a part in the order of its symbol, with their pages.
fn in_order<'a>(
    part: &Part,
    units: &'a [(usize, Unit)],
) -> impl Iterator<Item = (usize, &'a Unit)> {
    let names = part.info.iter().flat_map(|info| &info.units);
    let places: HashMap<&str, usize> = names.map(|unit| unit.name.as_str()).zip(0..).collect();
    let mut units: Vec<_> = units.iter().map(|(page, unit)| (*page, unit)).collect();
    units.sort_by_key(|(_, unit)| {
        let place = unit.name.as_deref().and_then(|name| places.get(name));
        place.copied().unwrap_or(usize::MAX)
    });
    units.into_iter()
}

/// The places of these pins and supplies that something else leads to.
fn used_places(
    moved: &[Moved],
    supplies: &[(usize, Point, &str)],
    pages: &[Page],
) -> HashSet<(usize, Point)> {
    let mut used = HashSet::new();
    let mut points: Vec<Vec<(Point, ())>> = pages.iter().map(|_| Vec::new()).collect();
    let mut owners: HashMap<(usize, Point), (usize, &str)> = HashMap::new();
    for Moved { page, at, pin, .. } in moved {
        points[*page].push((*at, ()));
        // Two pins at one place are joined without a wire.
        if *owners.entry((*page, *at)).or_insert(*pin) != *pin {
            used.insert((*page, *at));
        }
    }
    for (page, at, _) in supplies {
        points[*page].push((*at, ()));
    }
    for (number, (page, points)) in pages.iter().zip(points).enumerate() {
        if points.is_empty() {
            continue;
        }
        let blocks = page.blocks.iter().flat_map(|(_, _, block)| &block.pins);
        used.extend(blocks.map(|pin| (number, pin.at)));
        used.extend(page.labels.iter().map(|label| (number, label.at)));
        let points = PointIndex::new(points);
        for (_, wire) in &page.wires {
            used.extend(points.on(wire).map(|(at, ())| (number, at)));
        }
    }
    used
}
