//! Finding what is at a point or in a rectangle.

use std::collections::{BTreeSet, HashMap};

use nova_core::{
    Id, Libraries, PlacedSymbol, Point, Schematic, distance, distance_to_line, is_inside, snap,
};

use crate::{Drawing, Editor, Figure, GRID, Item, Layer};

/// What picking needs to know about a design, found once after each change.
#[derive(Debug)]
pub(crate) struct Index {
    /// The box around everything each object draws.
    bounds: HashMap<Id, (Point, Point)>,
    /// The box around the body and pins of each symbol, unit and block.
    bodies: HashMap<Id, (Point, Point)>,
    /// The ends of the pins of each symbol, unit and block.
    pub(crate) pins: HashMap<Id, Vec<Point>>,
}

impl Index {
    /// `page` is a schematic of the one sheet that is drawn, and `parts` are
    /// the symbols and the units on it.
    pub(crate) fn new<'a>(
        libraries: &Libraries,
        page: &Schematic,
        parts: impl Iterator<Item = (Id, &'a PlacedSymbol)>,
        drawing: &Drawing,
    ) -> Self {
        let mut bounds = HashMap::new();
        let mut bodies = HashMap::new();
        for item in &drawing.items {
            let Some(id) = item.id else {
                continue;
            };
            let found = item.figure.bounds();
            grow(&mut bounds, id, found);
            if matches!(item.layer, Layer::Symbol | Layer::Pin | Layer::Block) {
                grow(&mut bodies, id, found);
            }
        }
        // Many parts share a symbol, which is then resolved once.
        let mut known: HashMap<(&str, Option<&str>), Vec<Point>> = HashMap::new();
        let mut pins = HashMap::new();
        for (id, symbol) in parts {
            let Some(lib) = symbol.lib.as_deref() else {
                continue;
            };
            let unit = symbol.unit.as_deref();
            let ends = known.entry((lib, unit)).or_insert_with(|| {
                let info = libraries.symbol(lib).unwrap_or_default();
                info.pins_of(unit).map(|pin| pin.at).collect()
            });
            let placed: Vec<Point> = ends.iter().filter_map(|&at| symbol.place(at)).collect();
            pins.insert(id, placed);
        }
        for (&id, block) in &page.blocks {
            pins.insert(id, block.pins.iter().map(|pin| pin.at).collect());
        }
        Index {
            bounds,
            bodies,
            pins,
        }
    }

    fn pin_ends(&self) -> impl Iterator<Item = Point> {
        self.pins.values().flatten().copied()
    }
}

fn grow(boxes: &mut HashMap<Id, (Point, Point)>, id: Id, (from, to): (Point, Point)) {
    let (low, high) = boxes.entry(id).or_insert((from, to));
    low.x = low.x.min(from.x);
    low.y = low.y.min(from.y);
    high.x = high.x.max(to.x);
    high.y = high.y.max(to.y);
}

impl Editor {
    /// The object within `tolerance` of a point. Labels and marks come before
    /// wires, wires before symbols and blocks, the lines of those before the
    /// space inside them, and all of them before a filled figure.
    pub fn hit(&self, point: Point, tolerance: i64) -> Option<Id> {
        let mut best: Option<((u8, i64), Id)> = None;
        let mut consider = |rank: (u8, i64), id: Id| {
            if best.is_none_or(|(known, _)| rank < known) {
                best = Some((rank, id));
            }
        };
        for item in &self.drawing().items {
            let Some(id) = item.id else {
                continue;
            };
            let away = distance_from(&item.figure, point);
            if away <= tolerance && self.is_picked(id) {
                consider((priority(item), away), id);
            }
        }
        // Anywhere inside a symbol, a unit or a block takes it.
        let page = &self.page;
        let bodies = page.symbols.keys().chain(page.units.keys());
        for &id in bodies.chain(page.blocks.keys()) {
            let inside = self.index.bodies.get(&id).is_some_and(|(low, high)| {
                (low.x..=high.x).contains(&point.x) && (low.y..=high.y).contains(&point.y)
            });
            if inside && self.is_picked(id) {
                consider((3, 0), id);
            }
        }
        best.map(|(_, id)| id)
    }

    /// The objects in the rectangle from `a` to `b`: those wholly inside, or,
    /// if `b` is left of `a`, those the rectangle touches. A group that is not
    /// wholly inside is not either.
    pub fn hit_box(&self, a: Point, b: Point) -> Vec<Id> {
        let low = Point {
            x: a.x.min(b.x),
            y: a.y.min(b.y),
        };
        let high = Point {
            x: a.x.max(b.x),
            y: a.y.max(b.y),
        };
        let touching = b.x < a.x;
        let inside: BTreeSet<Id> = (self.page.ids())
            .filter(|&id| {
                self.index.bounds.get(&id).is_some_and(|&(from, to)| {
                    if touching {
                        from.x <= high.x && to.x >= low.x && from.y <= high.y && to.y >= low.y
                    } else {
                        from.x >= low.x && to.x <= high.x && from.y >= low.y && to.y <= high.y
                    }
                })
            })
            .collect();
        let is_whole = |id: Id| touching || !self.is_of_more(id, &inside);
        let ids = inside.iter().copied();
        ids.filter(|id| self.is_picked(*id) && is_whole(*id))
            .collect()
    }

    /// Whether something at this point can be connected to: the end of a pin,
    /// a wire, a bus or a label.
    pub fn is_connection(&self, point: Point) -> bool {
        let page = &self.page;
        (page.wires.values().chain(page.buses.values())).any(|wire| wire.contains(point))
            || page.labels.values().any(|label| label.at == point)
            || self.index.pin_ends().any(|end| end == point)
    }

    /// Where a click near `point` connects: the nearest end of a pin, wire or
    /// bus or label within `tolerance`, or else the grid point.
    pub fn connect_point(&self, point: Point, tolerance: i64) -> Point {
        let wires = self.page.wires.values().chain(self.page.buses.values());
        let wire_ends = wires.flat_map(|wire| [wire.from, wire.to]);
        let labels = self.page.labels.values().map(|label| label.at);
        (wire_ends.chain(labels).chain(self.index.pin_ends()))
            .map(|end| (distance(end, point) as i64, end))
            .filter(|(away, _)| *away <= tolerance)
            .min_by_key(|&(away, end)| (away, end.x, end.y))
            .map_or_else(|| snap(point, GRID), |(_, end)| end)
    }
}

fn priority(item: &Item) -> u8 {
    match item.layer {
        Layer::Label | Layer::Power | Layer::NoConnect => 0,
        Layer::Wire | Layer::Junction | Layer::Bus => 1,
        Layer::Block
        | Layer::Symbol
        | Layer::Pin
        | Layer::PinText
        | Layer::Reference
        | Layer::Value
        | Layer::LeftOut
        | Layer::Frame => 2,
        // What is on something filled can still be picked.
        Layer::Sketch => match item.figure {
            Figure::Circle { filled, .. } | Figure::Path { filled, .. } if filled => 4,
            _ => 2,
        },
    }
}

/// How far a point is from what a figure shows.
pub(crate) fn distance_from(figure: &Figure, point: Point) -> i64 {
    match figure {
        Figure::Line { from, to } => distance_to_line(point, *from, *to) as i64,
        Figure::Path {
            points,
            closed,
            filled,
        } => {
            if *filled && is_inside(point, points) {
                return 0;
            }
            let back = points.last().zip(points.first()).filter(|_| *closed);
            let lines = points.windows(2).map(|ends| (ends[0], ends[1]));
            (lines.chain(back.map(|(last, first)| (*last, *first))))
                .map(|(from, to)| distance_to_line(point, from, to) as i64)
                .min()
                .unwrap_or(i64::MAX)
        }
        Figure::Circle {
            center,
            radius,
            filled,
        } => {
            let away = distance(*center, point) as i64 - radius;
            if *filled { away.max(0) } else { away.abs() }
        }
        Figure::Text { .. } => {
            let (low, high) = figure.bounds();
            let nearest = Point {
                x: point.x.clamp(low.x, high.x),
                y: point.y.clamp(low.y, high.y),
            };
            distance(nearest, point) as i64
        }
    }
}
