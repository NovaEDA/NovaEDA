//! The sheets of a schematic as an importer reads them.

use std::collections::HashSet;

use nova_core::{
    Area, Block, Direction, FIRST_SHEET, Id, Ink, InkShape, LabelKind, NoConnect, PlacedSymbol,
    Point, PointIndex, Shape, Sketch, Wire,
};

use super::Ids;

/// The space between a page and what is put beside it.
const PAGE_GAP: i64 = 25_400_000;

/// Pages are moved by multiples of this, so that things stay on the grid.
const PAGE_GRID: i64 = 2_540_000;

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
            sheet: FIRST_SHEET,
            lib: None,
            unit: None,
            reference: String::new(),
            value: String::new(),
            footprint: None,
            fields: Default::default(),
            at: self.at,
            turn: self.turn,
            flip: self.flip,
            build: Default::default(),
            spice: Default::default(),
        };
        symbol.place(point).unwrap_or(self.at)
    }

    /// The drawing as it is on the sheet, measured from `origin`.
    pub(super) fn shape(&self, shape: &Shape, origin: Point) -> Shape {
        let mut shape = shape.map(|point| minus(self.point(point), origin));
        match &mut shape {
            Shape::Pin(pin) => pin.toward = self.direction(pin.toward),
            Shape::Text(text) => *text = text.turned(self.turn, self.flip),
            _ => {}
        }
        shape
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
    /// One sheet, and the pins of the blocks that show it.
    Port,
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
    /// The name of the sheet. That of the first one can be empty.
    pub(crate) name: String,
    pub(crate) units: Vec<Unit>,
    pub(crate) wires: Vec<(Id, Wire)>,
    pub(crate) buses: Vec<(Id, Wire)>,
    pub(crate) labels: Vec<NewLabel>,
    pub(crate) no_connects: Vec<(Id, NoConnect)>,
    pub(crate) sketches: Vec<(Id, Sketch)>,
    /// Blocks, each with the number of the page that it shows.
    pub(crate) blocks: Vec<(Id, usize, Block)>,
}

impl Page {
    /// The corners of the area everything is in.
    fn bounds(&self) -> Option<(Point, Point)> {
        let shapes = self.units.iter().flat_map(|unit| {
            let points = unit.shapes.iter().flat_map(Shape::reach);
            points.map(|point| unit.place.point(point))
        });
        let units = self.units.iter().map(|unit| unit.place.at);
        let wires = self.wires.iter().chain(&self.buses);
        let wires = wires.flat_map(|(_, wire)| [wire.from, wire.to]);
        let blocks = self.blocks.iter();
        let blocks = blocks.flat_map(|(_, _, block)| [block.at, block.end()]);
        let labels = self.labels.iter().map(|label| label.at);
        let marks = self.no_connects.iter().map(|(_, mark)| mark.at);
        let sketches = (self.sketches.iter()).flat_map(|(_, sketch)| match &sketch.ink.shape {
            InkShape::Text(text) => text.corners().to_vec(),
            shape => shape.points(),
        });
        let all = (shapes.chain(units).chain(wires))
            .chain(labels)
            .chain(marks)
            .chain(blocks)
            .chain(sketches);
        Area::around(all).map(|area| (area.from, area.to))
    }

    /// Puts another page to the right of everything on this one.
    pub(crate) fn add_beside(&mut self, mut other: Page) {
        if let (Some((low, high)), Some((other_low, _))) = (self.bounds(), other.bounds()) {
            other.shift(Point {
                x: on_grid(high.x.saturating_add(PAGE_GAP), other_low.x),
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
                y: on_grid(high.y.saturating_add(PAGE_GAP), other_low.y),
            });
        }
        self.add(other);
    }

    fn add(&mut self, other: Page) {
        self.units.extend(other.units);
        self.wires.extend(other.wires);
        self.buses.extend(other.buses);
        self.labels.extend(other.labels);
        self.no_connects.extend(other.no_connects);
        self.sketches.extend(other.sketches);
        self.blocks.extend(other.blocks);
    }

    fn shift(&mut self, by: Point) {
        for unit in &mut self.units {
            unit.place.at = plus(unit.place.at, by);
        }
        for (_, wire) in self.wires.iter_mut().chain(&mut self.buses) {
            wire.from = plus(wire.from, by);
            wire.to = plus(wire.to, by);
        }
        for label in &mut self.labels {
            label.at = plus(label.at, by);
        }
        for (_, mark) in &mut self.no_connects {
            mark.at = plus(mark.at, by);
        }
        for (_, sketch) in &mut self.sketches {
            sketch.ink.shape = sketch.ink.shape.map(|point| plus(point, by));
        }
        for (_, _, block) in &mut self.blocks {
            *block = block.clone().moved_to(plus(block.at, by));
        }
    }

    /// Adds what is drawn on the sheet. A line without a width is as wide as
    /// others.
    pub(crate) fn draw(&mut self, inks: Vec<Ink>, wanted: Option<&str>, ids: &mut Ids) {
        let mut wanted = wanted;
        for mut ink in inks {
            if matches!(ink.shape, InkShape::Text(_)) {
                ink.width = 0;
            }
            self.sketches.push((
                ids.take(wanted.take()),
                Sketch {
                    sheet: FIRST_SHEET,
                    ink,
                },
            ));
        }
    }

    /// Divides wires and buses where a junction joins two that only cross. Where
    /// something ends on a wire, it is joined without that.
    pub(crate) fn join_at(&mut self, junctions: &[Point], ids: &mut Ids) {
        let junctions = PointIndex::new(junctions.iter().map(|at| (*at, ())));
        cut_at(&mut self.wires, &junctions, ids);
        cut_at(&mut self.buses, &junctions, ids);
    }
}

fn cut_at(lines: &mut Vec<(Id, Wire)>, junctions: &PointIndex<()>, ids: &mut Ids) {
    let mut ends: HashSet<Point> = (lines.iter())
        .flat_map(|(_, line)| [line.from, line.to])
        .collect();
    for index in 0..lines.len() {
        let line = lines[index].1;
        let mut cuts: Vec<Point> = (junctions.on(&line).map(|(at, ())| at))
            .filter(|at| ends.insert(*at))
            .collect();
        cuts.sort_by_key(|at| {
            let (x, y) = (at.x.abs_diff(line.from.x), at.y.abs_diff(line.from.y));
            u128::from(x) + u128::from(y)
        });
        let mut last = index;
        for at in cuts {
            let to = std::mem::replace(&mut lines[last].1.to, at);
            last = lines.len();
            let rest = Wire {
                sheet: FIRST_SHEET,
                from: at,
                to,
            };
            lines.push((ids.take(None), rest));
        }
    }
}

/// How far to move something from `from` to get to `to` or just beyond it, in
/// whole steps of the grid.
fn on_grid(to: i64, from: i64) -> i64 {
    from.saturating_sub(to).div_euclid(PAGE_GRID) * -PAGE_GRID
}
