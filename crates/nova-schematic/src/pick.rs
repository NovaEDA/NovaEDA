//! Finding what is at a point or in a rectangle.

use std::collections::HashMap;

use nova_core::{Id, Point, Project, Shape};

use crate::{Drawing, Editor, Figure, GRID, Item, Layer, snap};

/// What picking needs to know about a design, found once after each change.
#[derive(Debug)]
pub(crate) struct Index {
    /// The box around everything each object draws.
    bounds: HashMap<Id, (Point, Point)>,
    /// The box around the body and pins of each symbol.
    bodies: HashMap<Id, (Point, Point)>,
    /// The ends of the pins of each symbol.
    pub(crate) pins: HashMap<Id, Vec<Point>>,
}

impl Index {
    pub(crate) fn new(project: &Project, drawing: &Drawing) -> Self {
        let mut bounds = HashMap::new();
        let mut bodies = HashMap::new();
        for item in &drawing.items {
            let Some(id) = item.id else {
                continue;
            };
            let found = item.figure.bounds();
            grow(&mut bounds, id, found);
            if matches!(item.layer, Layer::Symbol | Layer::Pin) {
                grow(&mut bodies, id, found);
            }
        }
        // Many parts share a symbol, which is then resolved once.
        let mut known: HashMap<&str, Vec<Point>> = HashMap::new();
        let mut pins = HashMap::new();
        for (&id, symbol) in &project.schematic.symbols {
            let Some(lib) = symbol.lib.as_deref() else {
                continue;
            };
            let ends = known.entry(lib).or_insert_with(|| {
                let info = project.libraries.symbol(lib);
                (info.into_iter())
                    .flat_map(|info| info.shapes)
                    .filter_map(|shape| match shape {
                        Shape::Pin(pin) => Some(pin.at),
                        _ => None,
                    })
                    .collect()
            });
            let placed: Vec<Point> = ends.iter().filter_map(|&at| symbol.place(at)).collect();
            pins.insert(id, placed);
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
    /// wires, wires before symbols, and the lines of a symbol before the
    /// space inside it.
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
            let distance = distance(&item.figure, point);
            if distance <= tolerance {
                consider((priority(item), distance), id);
            }
        }
        // Anywhere inside a symbol takes it.
        for &id in self.project().schematic.symbols.keys() {
            let inside = self.index.bodies.get(&id).is_some_and(|(low, high)| {
                (low.x..=high.x).contains(&point.x) && (low.y..=high.y).contains(&point.y)
            });
            if inside {
                consider((3, 0), id);
            }
        }
        best.map(|(_, id)| id)
    }

    /// The objects in the rectangle from `a` to `b`: those wholly inside, or,
    /// if `b` is left of `a`, those the rectangle touches.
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
        let schematic = &self.project().schematic;
        let mut ids: Vec<Id> = (schematic.symbols.keys())
            .chain(schematic.wires.keys())
            .chain(schematic.labels.keys())
            .chain(schematic.no_connects.keys())
            .copied()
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
        ids.sort_unstable();
        ids
    }

    /// Whether something at this point can be connected to: the end of a pin,
    /// a wire or a label.
    pub fn is_connection(&self, point: Point) -> bool {
        let schematic = &self.project().schematic;
        schematic.wires.values().any(|wire| wire.contains(point))
            || schematic.labels.values().any(|label| label.at == point)
            || self.index.pin_ends().any(|end| end == point)
    }

    /// Where a click near `point` connects: the nearest end of a pin or wire
    /// or label within `tolerance`, or else the grid point.
    pub fn connect_point(&self, point: Point, tolerance: i64) -> Point {
        let schematic = &self.project().schematic;
        let wire_ends = schematic.wires.values().flat_map(|w| [w.from, w.to]);
        let labels = schematic.labels.values().map(|label| label.at);
        (wire_ends.chain(labels).chain(self.index.pin_ends()))
            .map(|end| (length(end, point), end))
            .filter(|(distance, _)| *distance <= tolerance)
            .min_by_key(|&(distance, end)| (distance, end.x, end.y))
            .map_or_else(|| snap(point, GRID), |(_, end)| end)
    }
}

fn priority(item: &Item) -> u8 {
    match item.layer {
        Layer::Label | Layer::Power | Layer::NoConnect => 0,
        Layer::Wire | Layer::Junction => 1,
        Layer::Symbol | Layer::Pin | Layer::PinText | Layer::Reference | Layer::Value => 2,
    }
}

/// The straight distance between two points.
fn length(a: Point, b: Point) -> i64 {
    let (x, y) = (a.x.abs_diff(b.x) as f64, a.y.abs_diff(b.y) as f64);
    x.hypot(y) as i64
}

/// How far a point is from what a figure shows.
pub(crate) fn distance(figure: &Figure, point: Point) -> i64 {
    match figure {
        Figure::Line { from, to } => from_line(point, *from, *to),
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
                .map(|(from, to)| from_line(point, from, to))
                .min()
                .unwrap_or(i64::MAX)
        }
        Figure::Circle {
            center,
            radius,
            filled,
        } => {
            let away = length(*center, point) - radius;
            if *filled { away.max(0) } else { away.abs() }
        }
        Figure::Text { .. } => {
            let (low, high) = figure.bounds();
            let nearest = Point {
                x: point.x.clamp(low.x, high.x),
                y: point.y.clamp(low.y, high.y),
            };
            length(nearest, point)
        }
    }
}

/// How far a point is from a line.
fn from_line(point: Point, from: Point, to: Point) -> i64 {
    let (ax, ay) = (from.x as f64, from.y as f64);
    let (dx, dy) = (to.x as f64 - ax, to.y as f64 - ay);
    let (px, py) = (point.x as f64 - ax, point.y as f64 - ay);
    let squared = dx * dx + dy * dy;
    let along = if squared == 0.0 {
        0.0
    } else {
        ((px * dx + py * dy) / squared).clamp(0.0, 1.0)
    };
    (px - along * dx).hypot(py - along * dy) as i64
}

/// Whether a point is inside a closed line.
pub(crate) fn is_inside(point: Point, line: &[Point]) -> bool {
    let (x, y) = (point.x as f64, point.y as f64);
    let ends = line.iter().zip(line.iter().cycle().skip(1));
    let crossed = ends.filter(|(a, b)| {
        let (ax, ay, bx, by) = (a.x as f64, a.y as f64, b.x as f64, b.y as f64);
        (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax)
    });
    crossed.count() % 2 == 1
}
