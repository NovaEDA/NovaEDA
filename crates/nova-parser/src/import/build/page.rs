//! The sheets of a schematic as an importer reads them.

use std::collections::HashSet;

use nova_core::{
    Direction, Id, LabelKind, NoConnect, Pin, PlacedSymbol, Point, PointIndex, Shape, Wire,
};

use super::Ids;

/// The space between sheets that are put side by side.
const SHEET_GAP: i64 = 25_400_000;

/// Sheets are moved by multiples of this, so that things stay on the grid.
const SHEET_GRID: i64 = 2_540_000;

/// Where a drawing is put, as for [`PlacedSymbol`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place {
    pub(crate) at: Point,
    /// In millidegrees, a multiple of a quarter turn.
    pub(crate) turn: u32,
    pub(crate) flip: bool,
}

impl Place {
    /// Where a point of the drawing is.
    pub(crate) fn point(&self, point: Point) -> Point {
        let symbol = PlacedSymbol {
            lib: None,
            reference: String::new(),
            value: String::new(),
            footprint: None,
            at: self.at,
            turn: self.turn,
            flip: self.flip,
        };
        symbol.place(point).unwrap_or(self.at)
    }

    /// The drawing as it is on the sheet, measured from `origin`.
    pub(super) fn shape(&self, shape: &Shape, origin: Point) -> Shape {
        let put = |point: Point| minus(self.point(point), origin);
        match shape {
            Shape::Box { from, to } => Shape::Box {
                from: put(*from),
                to: put(*to),
            },
            Shape::Stroke { from, to } => Shape::Stroke {
                from: put(*from),
                to: put(*to),
            },
            Shape::Pin(pin) => Shape::Pin(Pin {
                at: put(pin.at),
                toward: self.direction(pin.toward),
                ..pin.clone()
            }),
        }
    }

    /// Where a direction of the drawing leads.
    pub(crate) fn direction(&self, direction: Direction) -> Direction {
        let (x, y) = match direction {
            Direction::Right => (1, 0),
            Direction::Left => (-1, 0),
            Direction::Up => (0, -1),
            Direction::Down => (0, 1),
        };
        let still = Place {
            at: Point::default(),
            ..*self
        };
        let toward = still.point(Point { x, y });
        match (toward.x, toward.y) {
            (1, _) => Direction::Right,
            (-1, _) => Direction::Left,
            (_, -1) => Direction::Up,
            _ => Direction::Down,
        }
    }
}

fn minus(a: Point, b: Point) -> Point {
    Point {
        x: a.x.saturating_sub(b.x),
        y: a.y.saturating_sub(b.y),
    }
}

fn plus(a: Point, b: Point) -> Point {
    Point {
        x: a.x.saturating_add(b.x),
        y: a.y.saturating_add(b.y),
    }
}

/// One unit of a part, drawn on a page.
#[derive(Debug)]
pub(crate) struct Unit {
    /// The index of the part.
    pub(crate) part: usize,
    pub(crate) shapes: Vec<Shape>,
    pub(crate) place: Place,
}

/// How far the name of a label reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Reach {
    /// Everywhere.
    Global,
    /// One sheet, whose name is in front of it.
    Local,
    /// It only links a sheet with another. If the net has a better name, it
    /// gets that.
    Link,
}

#[derive(Debug, Clone)]
pub(crate) struct NewLabel {
    pub(crate) name: String,
    pub(crate) kind: LabelKind,
    pub(crate) at: Point,
    pub(crate) reach: Reach,
}

/// What is on one sheet.
#[derive(Debug, Default)]
pub(crate) struct Page {
    pub(crate) units: Vec<Unit>,
    pub(crate) wires: Vec<(Id, Wire)>,
    pub(crate) labels: Vec<NewLabel>,
    pub(crate) no_connects: Vec<(Id, NoConnect)>,
}

impl Page {
    /// The corners of the area everything is in.
    fn bounds(&self) -> Option<(Point, Point)> {
        let shapes = self.units.iter().flat_map(|unit| {
            (unit.shapes.iter()).flat_map(|shape| match shape {
                Shape::Box { from, to } | Shape::Stroke { from, to } => {
                    [unit.place.point(*from), unit.place.point(*to)]
                }
                Shape::Pin(pin) => [unit.place.point(pin.at); 2],
            })
        });
        let units = self.units.iter().map(|unit| unit.place.at);
        let wires = (self.wires.iter()).flat_map(|(_, wire)| [wire.from, wire.to]);
        let labels = self.labels.iter().map(|label| label.at);
        let marks = self.no_connects.iter().map(|(_, mark)| mark.at);
        let mut all = (shapes.chain(units).chain(wires))
            .chain(labels)
            .chain(marks);
        let first = all.next()?;
        Some(all.fold((first, first), |(low, high), point| {
            let low = Point {
                x: low.x.min(point.x),
                y: low.y.min(point.y),
            };
            let high = Point {
                x: high.x.max(point.x),
                y: high.y.max(point.y),
            };
            (low, high)
        }))
    }

    /// Puts another page to the right of everything on this one.
    pub(crate) fn add_beside(&mut self, mut other: Page) {
        if let (Some((low, high)), Some((other_low, _))) = (self.bounds(), other.bounds()) {
            other.shift(Point {
                x: on_grid(high.x.saturating_add(SHEET_GAP), other_low.x),
                y: on_grid(low.y, other_low.y),
            });
        }
        self.add(other);
    }

    /// Puts another page below everything on this one.
    pub(crate) fn add_below(&mut self, mut other: Page) {
        if let (Some((low, high)), Some((other_low, _))) = (self.bounds(), other.bounds()) {
            other.shift(Point {
                x: on_grid(low.x, other_low.x),
                y: on_grid(high.y.saturating_add(SHEET_GAP), other_low.y),
            });
        }
        self.add(other);
    }

    fn add(&mut self, other: Page) {
        self.units.extend(other.units);
        self.wires.extend(other.wires);
        self.labels.extend(other.labels);
        self.no_connects.extend(other.no_connects);
    }

    fn shift(&mut self, by: Point) {
        for unit in &mut self.units {
            unit.place.at = plus(unit.place.at, by);
        }
        for (_, wire) in &mut self.wires {
            wire.from = plus(wire.from, by);
            wire.to = plus(wire.to, by);
        }
        for label in &mut self.labels {
            label.at = plus(label.at, by);
        }
        for (_, mark) in &mut self.no_connects {
            mark.at = plus(mark.at, by);
        }
    }

    /// Divides wires where a junction joins two that only cross. Where
    /// something ends on a wire, it is joined without that.
    pub(crate) fn join_at(&mut self, junctions: &[Point], ids: &mut Ids) {
        let mut ends: HashSet<Point> = (self.wires.iter())
            .flat_map(|(_, wire)| [wire.from, wire.to])
            .collect();
        let junctions = PointIndex::new(junctions.iter().map(|at| (*at, ())));
        for index in 0..self.wires.len() {
            let wire = self.wires[index].1;
            let mut cuts: Vec<Point> = (junctions.on(&wire).map(|(at, ())| at))
                .filter(|at| ends.insert(*at))
                .collect();
            cuts.sort_by_key(|at| {
                let (x, y) = (at.x.abs_diff(wire.from.x), at.y.abs_diff(wire.from.y));
                u128::from(x) + u128::from(y)
            });
            let mut last = index;
            for at in cuts {
                let to = std::mem::replace(&mut self.wires[last].1.to, at);
                last = self.wires.len();
                self.wires.push((ids.take(None), Wire { from: at, to }));
            }
        }
    }
}

/// How far to move something from `from` to get to `to` or just beyond it, in
/// whole steps of the grid.
fn on_grid(to: i64, from: i64) -> i64 {
    from.saturating_sub(to).div_euclid(SHEET_GRID) * -SHEET_GRID
}

/// Puts the pages side by side in rows. The first one stays where it is.
pub(super) fn arrange(pages: Vec<Page>) -> Page {
    let columns = (pages.len() as f64).sqrt().ceil() as usize;
    let mut all = Page::default();
    let mut pages = pages.into_iter();
    while let Some(mut row) = pages.next() {
        for page in pages.by_ref().take(columns - 1) {
            row.add_beside(page);
        }
        all.add_below(row);
    }
    all
}
