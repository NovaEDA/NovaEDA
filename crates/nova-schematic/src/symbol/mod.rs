//! A symbol of a library being drawn.

mod pins;
mod shapes;
mod tool;
mod units;

use std::collections::BTreeSet;

use nova_core::{
    Area, Arrangement, Pin, PlacedSymbol, Point, Shape, Steps, SymbolInfo, arrange, distance,
    is_inside, is_pin_number, snap,
};

use crate::draw::{around, shape_items, title_items};
use crate::pick::distance_from;
use crate::{Drawing, GRID, Layer};

use shapes::{Names, mirrored, name_of, turned};
use units::shapes_of;

pub use pins::{PinLine, read_pin_lines};
pub use tool::SymbolTool;

/// The grid that the lines and boxes of symbols are on, `0.254mm`.
pub const FINE_GRID: i64 = GRID / 5;

/// The most shapes that one step can make.
const MOST: usize = 1000;

/// Why a shape cannot be changed. The symbol is then as it was.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SymbolError {
    /// The number of a pin is empty or has a space, a bracket or a quote, or
    /// starts with a colon.
    #[error("{0:?} cannot be the number of a pin")]
    BadNumber(String),
    /// Another pin has the number.
    #[error("there is a pin {0} already")]
    Taken(String),
    /// A pin would be shorter than nothing.
    #[error("a pin length must not be negative")]
    NegativeLength,
    /// Repeating would make too many shapes.
    #[error("that would be more than {MOST} shapes")]
    TooMany,
    /// A unit would have no name.
    #[error("a unit needs a name")]
    NoUnitName,
    /// Another unit has the name.
    #[error("there is a unit {0} already")]
    UnitTaken(String),
    /// The shape or the unit to change is not there.
    #[error("there is no such shape")]
    Missing,
}

/// A symbol with what drawing it needs: the selection, the tool in hand and
/// the named steps that can be undone. Shapes are named by their place in
/// [`SymbolEditor::shapes`].
///
/// A symbol without a drawing of its own shows the one it takes over from its
/// groups. The first change of a shape makes it the symbol's own.
///
/// Of a symbol in units one is drawn at a time, or what all of them show. See
/// [`SymbolEditor::show_unit`].
///
/// # Examples
///
/// ```
/// use nova_core::{Point, SymbolInfo};
/// use nova_schematic::{SymbolEditor, SymbolTool};
///
/// let mut editor = SymbolEditor::new(SymbolInfo::default(), SymbolInfo::default());
/// editor.set_tool(SymbolTool::Pin { toward: nova_core::Direction::Right });
/// editor.click(Point::default(), 0, false);
/// assert_eq!(editor.shapes().len(), 1);
/// assert_eq!(editor.steps().undo_names().next(), Some("Place pin 1"));
/// ```
#[derive(Debug)]
pub struct SymbolEditor {
    /// What the symbol takes over from its groups.
    inherited: Box<SymbolInfo>,
    steps: Steps<SymbolInfo>,
    /// The unit that is drawn.
    unit: Option<usize>,
    selection: BTreeSet<usize>,
    pub(crate) tool: SymbolTool,
    /// The figures of each shape.
    drawings: Vec<Drawing>,
    /// What all units show, while one of them is drawn.
    shared: Drawing,
    /// The reference and the value.
    titles: Drawing,
    revision: u64,
    /// What the selection turns about, kept while it is turned again.
    pivot: Option<Point>,
}

impl SymbolEditor {
    /// Starts with a symbol as its library says it, and what it takes over
    /// from its groups.
    pub fn new(symbol: SymbolInfo, inherited: SymbolInfo) -> Self {
        let mut editor = SymbolEditor {
            inherited: Box::new(inherited),
            steps: Steps::new(symbol),
            unit: None,
            selection: BTreeSet::new(),
            tool: SymbolTool::Select,
            drawings: Vec::new(),
            shared: Drawing::default(),
            titles: Drawing::default(),
            revision: 0,
            pivot: None,
        };
        editor.unit = (!editor.units().is_empty()).then_some(0);
        editor.draw();
        editor
    }

    /// The symbol as its library is to say it.
    pub fn symbol(&self) -> &SymbolInfo {
        self.steps.now()
    }

    /// What it takes over from its groups.
    pub fn inherited(&self) -> &SymbolInfo {
        &self.inherited
    }

    /// The shapes that are drawn: the symbol's own or those of its groups, and
    /// of a symbol in units those of one of them.
    pub fn shapes(&self) -> &[Shape] {
        let drawn = self.drawn();
        match self.unit.and_then(|unit| drawn.units.get(unit)) {
            Some(unit) => &unit.shapes,
            None => &drawn.shapes,
        }
    }

    /// The figures of each shape.
    pub fn drawings(&self) -> &[Drawing] {
        &self.drawings
    }

    /// What the unit that is drawn shows with all others. It cannot be
    /// changed there.
    pub fn shared(&self) -> &Drawing {
        &self.shared
    }

    /// The reference and the value, as a placed symbol shows them.
    pub fn titles(&self) -> &Drawing {
        &self.titles
    }

    /// The corners around everything that is shown.
    pub fn bounds(&self) -> Option<(Point, Point)> {
        let drawings = self.drawings.iter().chain([&self.shared, &self.titles]);
        around(drawings.flat_map(|drawing| &drawing.items))
    }

    /// A number that is another one after every change of the symbol.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The symbol gets another name and maybe other groups. What it took over
    /// from the old ones becomes its own. This is not a step, but has to be
    /// saved.
    pub fn move_to(&mut self, name: &str, inherited: SymbolInfo) {
        self.steps.change_all(|symbol| {
            if inherited != *self.inherited {
                *symbol = symbol.taking_over(&self.inherited);
            }
            symbol.name = name.to_string();
        });
        *self.inherited = inherited;
        self.draw();
    }

    /// Changes everything but the name and the shapes to those of
    /// `properties`.
    pub fn set_properties(&mut self, properties: SymbolInfo) {
        let own = self.symbol();
        let symbol = SymbolInfo {
            name: own.name.clone(),
            shapes: own.shapes.clone(),
            units: own.units.clone(),
            ..properties
        };
        self.apply("Change properties".to_string(), symbol);
    }

    /// Puts a shape in the place of another.
    ///
    /// # Errors
    ///
    /// Returns [`SymbolError`] if the shape is not there, or is to become a
    /// pin that cannot be.
    pub fn set_shape(&mut self, index: usize, shape: Shape) -> Result<(), SymbolError> {
        let mut shapes = self.shapes().to_vec();
        let old = shapes.get_mut(index).ok_or(SymbolError::Missing)?;
        *old = shape;
        if let Shape::Pin(pin) = &shapes[index] {
            if !is_pin_number(&pin.number) {
                return Err(SymbolError::BadNumber(pin.number.clone()));
            }
            if pin.length < 0 {
                return Err(SymbolError::NegativeLength);
            }
            let is_same = |known: &Pin| known.number == pin.number;
            let here = shapes.iter().filter_map(Shape::pin);
            if here.filter(|pin| is_same(pin)).count() > 1 || self.pins_beside().any(is_same) {
                return Err(SymbolError::Taken(pin.number.clone()));
            }
        }
        let name = format!("Change {}", name_of(&shapes[index]));
        self.set_shapes(name, shapes);
        Ok(())
    }

    /// Moves what is selected, by whole steps of its grid: that of wires if a
    /// pin is among it.
    pub fn move_selection(&mut self, by: Point) {
        let by = snap(by, self.step());
        self.change_selected("Move", |shape| moved(shape, by));
    }

    /// Lines up what is selected, or spreads it evenly. It stays on its grid.
    pub fn arrange(&mut self, how: Arrangement) {
        let step = self.step();
        let shapes = self.selection.iter().filter_map(|&index| {
            let shape = &self.shapes()[index];
            let area = match shape {
                // Pins are lined up by where wires go to.
                Shape::Pin(pin) => Area::around([pin.at]),
                _ => {
                    let bounds = around(self.drawings[index].items.iter());
                    bounds.map(|(from, to)| Area { from, to })
                }
            };
            Some((index, area?))
        });
        let (indexes, areas): (Vec<usize>, Vec<Area>) = shapes.unzip();
        let mut shapes = self.shapes().to_vec();
        for (index, by) in indexes.into_iter().zip(arrange(&areas, how)) {
            shapes[index] = moved(&shapes[index], snap(by, step));
        }
        let name = self.step_name(how.verb());
        self.pivot = None;
        self.set_shapes(name, shapes);
    }

    /// Turns the pin in hand, or else what is selected, by a quarter
    /// counter-clockwise.
    pub fn rotate(&mut self) {
        if let SymbolTool::Pin { toward } = &mut self.tool {
            *toward = turned(*toward);
            return;
        }
        let pivot = self.pivot();
        self.change_selected("Rotate", |shape| {
            let mut shape = shape.map(|point| Point {
                x: pivot.x.saturating_add(point.y.saturating_sub(pivot.y)),
                y: pivot.y.saturating_sub(point.x.saturating_sub(pivot.x)),
            });
            match &mut shape {
                Shape::Pin(pin) => pin.toward = turned(pin.toward),
                Shape::Text(text) => *text = text.turned(90_000, false),
                _ => {}
            }
            shape
        });
        self.pivot = Some(pivot);
    }

    /// Mirrors the pin in hand, or else what is selected, left to right.
    pub fn flip(&mut self) {
        if let SymbolTool::Pin { toward } = &mut self.tool {
            *toward = mirrored(*toward);
            return;
        }
        let pivot = self.pivot();
        self.change_selected("Flip", |shape| {
            let mut shape = shape.map(|point| Point {
                x: pivot.x.saturating_sub(point.x.saturating_sub(pivot.x)),
                y: point.y,
            });
            match &mut shape {
                Shape::Pin(pin) => pin.toward = mirrored(pin.toward),
                Shape::Text(text) => *text = text.turned(0, true),
                _ => {}
            }
            shape
        });
        self.pivot = Some(pivot);
    }

    /// Takes away what is selected.
    pub fn delete_selection(&mut self) {
        let name = self.step_name("Delete");
        let kept = self.shapes().iter().enumerate();
        let kept = kept.filter(|(index, _)| !self.selection.contains(index));
        let kept = kept.map(|(_, shape)| shape.clone()).collect();
        self.selection.clear();
        self.set_shapes(name, kept);
    }

    /// Makes a copy of what is selected beside it, and selects that instead.
    /// Pins get the next free numbers, and names that end with one go on too:
    /// after `D0` comes `D1`.
    pub fn duplicate(&mut self) {
        let name = self.step_name("Duplicate");
        let mut shapes = self.shapes().to_vec();
        let first = shapes.len();
        self.copy_selected(&mut shapes, Point { x: GRID, y: GRID });
        let copies = first..shapes.len();
        self.set_shapes(name, shapes);
        self.select(copies);
    }

    /// Repeats what is selected in columns and rows, each so far from the one
    /// before, row by row. Pins get numbers and names as when they are
    /// duplicated.
    ///
    /// # Errors
    ///
    /// Returns [`SymbolError::TooMany`] if that would be a great many.
    pub fn repeat(&mut self, columns: usize, rows: usize, pitch: Point) -> Result<(), SymbolError> {
        let count = columns.checked_mul(rows);
        let count = count.and_then(|count| count.checked_mul(self.selection.len()));
        if count.is_none_or(|count| count > MOST) {
            return Err(SymbolError::TooMany);
        }
        let name = self.step_name("Repeat");
        let pitch = snap(pitch, self.step());
        let mut shapes = self.shapes().to_vec();
        let first = shapes.len();
        for row in 0..rows {
            for column in (0..columns).filter(|column| (row, *column) != (0, 0)) {
                let by = Point {
                    x: pitch.x.saturating_mul(column as i64),
                    y: pitch.y.saturating_mul(row as i64),
                };
                self.copy_selected(&mut shapes, by);
            }
        }
        let all: Vec<usize> = (self.selection.iter().copied())
            .chain(first..shapes.len())
            .collect();
        self.set_shapes(name, shapes);
        self.select(all);
        Ok(())
    }

    /// Adds copies of what is selected.
    fn copy_selected(&self, shapes: &mut Vec<Shape>, by: Point) {
        let here = shapes.iter().filter_map(Shape::pin);
        let mut names = Names::of(here.chain(self.pins_beside()));
        for &index in &self.selection {
            let mut shape = moved(&self.shapes()[index], by);
            if let Shape::Pin(pin) = &mut shape {
                names.rename(pin);
            }
            shapes.push(shape);
        }
    }

    /// The pins that are in another unit than the one that is drawn.
    pub fn pins_beside(&self) -> impl Iterator<Item = &Pin> {
        let drawn = self.drawn();
        let units = drawn.units.iter().enumerate();
        let units = units.filter(|(index, _)| Some(*index) != self.unit);
        let shared = self.unit.is_some().then_some(&drawn.shapes);
        let shapes = units.map(|(_, unit)| &unit.shapes).chain(shared);
        shapes.flatten().filter_map(Shape::pin)
    }

    /// The selected shapes.
    pub fn selection(&self) -> &BTreeSet<usize> {
        &self.selection
    }

    /// Selects these shapes and no others.
    pub fn select(&mut self, shapes: impl IntoIterator<Item = usize>) {
        let count = self.shapes().len();
        self.selection = shapes.into_iter().filter(|index| *index < count).collect();
        self.pivot = None;
    }

    /// Selects every shape.
    pub fn select_all(&mut self) {
        self.select(0..self.shapes().len());
    }

    /// The shape within `tolerance` of a point: pins before lines, and those
    /// before the space inside a box.
    pub fn hit(&self, point: Point, tolerance: i64) -> Option<usize> {
        let ranked = (self.shapes().iter().zip(&self.drawings).enumerate()).filter_map(
            |(index, (shape, drawing))| {
                let items = drawing.items.iter();
                let near = items.map(|item| distance_from(&item.figure, point)).min()?;
                let rank = match shape {
                    Shape::Pin(_) if near <= tolerance => 0,
                    _ if near <= tolerance => 1,
                    Shape::Box { from, to } if is_within(point, *from, *to) => 2,
                    Shape::Circle { at, radius, .. } if distance(point, *at) <= *radius as f64 => 2,
                    Shape::Polygon { contour, .. } if is_inside(point, &contour.points()) => 2,
                    _ => return None,
                };
                Some(((rank, near), index))
            },
        );
        ranked.min().map(|(_, index)| index)
    }

    /// The shapes in the rectangle from `a` to `b`: those wholly inside, or,
    /// if `b` is left of `a`, those the rectangle touches.
    pub fn hit_box(&self, a: Point, b: Point) -> Vec<usize> {
        let touching = b.x < a.x;
        let (left, right) = (a.x.min(b.x), a.x.max(b.x));
        let (top, bottom) = (a.y.min(b.y), a.y.max(b.y));
        let is_hit = |drawing: &Drawing| {
            let lines = drawing.items.iter();
            let lines = lines.filter(|item| item.layer != Layer::PinText);
            around(lines).is_some_and(|(low, high)| match touching {
                true => low.x <= right && high.x >= left && low.y <= bottom && high.y >= top,
                false => low.x >= left && high.x <= right && low.y >= top && high.y <= bottom,
            })
        };
        let drawings = self.drawings.iter().enumerate();
        let hit = drawings.filter(|(_, drawing)| is_hit(drawing));
        hit.map(|(index, _)| index).collect()
    }

    /// The steps that were taken and those that can be taken again.
    pub fn steps(&self) -> &Steps<SymbolInfo> {
        &self.steps
    }

    /// Goes to where `position` steps were taken, back or forth. A position
    /// past the last step means the last step. Returns whether that is
    /// somewhere else.
    pub fn go_to(&mut self, position: usize) -> bool {
        let before = self.drawn().clone();
        let is_new = self.steps.go_to(position);
        if is_new {
            self.follow_unit(&before);
            self.select([]);
            self.draw();
        }
        is_new
    }

    /// Takes back the last step. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        self.go_to(self.steps.position().saturating_sub(1))
    }

    /// Takes a step that was taken back. Returns whether there was one.
    pub fn redo(&mut self) -> bool {
        self.go_to(self.steps.position() + 1)
    }

    /// Records that the symbol as it is now was saved.
    pub fn mark_saved(&mut self) {
        self.steps.mark_saved();
    }

    /// The grid that what is selected moves on.
    pub fn step(&self) -> i64 {
        let shapes = self.shapes();
        let mut selected = self.selection.iter().map(|&index| &shapes[index]);
        match selected.any(|shape| matches!(shape, Shape::Pin(_))) {
            true => GRID,
            false => FINE_GRID,
        }
    }

    /// Makes a step of a changed symbol, unless nothing changed.
    fn apply(&mut self, name: String, symbol: SymbolInfo) {
        if self.steps.take(name, symbol) {
            self.draw();
        }
    }

    fn set_shapes(&mut self, name: String, shapes: Vec<Shape>) {
        if shapes != self.shapes() {
            let mut symbol = self.with_drawing();
            *shapes_of(&mut symbol, self.unit) = shapes;
            self.apply(name, symbol);
        }
    }

    fn add(&mut self, shape: Shape) {
        let name = match &shape {
            Shape::Pin(_) => format!("Place {}", name_of(&shape)),
            _ => format!("Draw {}", name_of(&shape)),
        };
        let mut shapes = self.shapes().to_vec();
        shapes.push(shape);
        self.set_shapes(name, shapes);
    }

    fn change_selected(&mut self, verb: &str, change: impl Fn(&Shape) -> Shape) {
        let name = self.step_name(verb);
        let mut shapes = self.shapes().to_vec();
        for &index in &self.selection {
            shapes[index] = change(&shapes[index]);
        }
        self.pivot = None;
        self.set_shapes(name, shapes);
    }

    /// Such as `Move pin 1` or `Delete 3 shapes`.
    fn step_name(&self, verb: &str) -> String {
        let mut selected = self.selection.iter();
        match (selected.next(), selected.next()) {
            (Some(&only), None) => format!("{verb} {}", name_of(&self.shapes()[only])),
            _ => format!("{verb} {} shapes", self.selection.len()),
        }
    }

    /// What the selection turns about: the end of a pin alone, or else the
    /// middle, on the grid.
    fn pivot(&self) -> Point {
        if let Some(pivot) = self.pivot {
            return pivot;
        }
        let shapes = self.shapes();
        let mut selected = self.selection.iter();
        if let (Some(&only), None) = (selected.next(), selected.next())
            && let Shape::Pin(pin) = &shapes[only]
        {
            return pin.at;
        }
        let drawings = self.selection.iter().map(|&index| &self.drawings[index]);
        let lines = (drawings.flat_map(|drawing| &drawing.items))
            .filter(|item| item.layer != Layer::PinText);
        let (low, high) = around(lines).unwrap_or_default();
        let middle = Point {
            x: low.x / 2 + high.x / 2,
            y: low.y / 2 + high.y / 2,
        };
        snap(middle, self.step())
    }

    /// Makes the figures again after a change.
    fn draw(&mut self) {
        self.revision += 1;
        let symbol = self.placed();
        let mut pins = 0;
        let mut drawings = Vec::new();
        for shape in self.shapes() {
            let (mut items, mut texts) = (Vec::new(), Vec::new());
            shape_items(shape, pins, &symbol, None, &mut items, &mut texts);
            pins += usize::from(matches!(shape, Shape::Pin(_)));
            items.append(&mut texts);
            drawings.push(Drawing { items, paper: None });
        }
        self.shared = self.draw_shared(&symbol);
        let items = drawings.iter().flat_map(|drawing| &drawing.items);
        let items = items.chain(&self.shared.items);
        let body = around(items.filter(|item| item.layer != Layer::PinText));
        let unit = self.unit.map(|unit| &*self.units()[unit].name);
        let mut titles = Vec::new();
        title_items(&symbol, unit, None, body, &mut titles);
        self.titles = Drawing {
            items: titles,
            paper: None,
        };
        self.drawings = drawings;
    }

    /// The figures of what the unit that is drawn shows with all others. The
    /// pins there belong to the first one.
    fn draw_shared(&self, symbol: &PlacedSymbol) -> Drawing {
        let (mut items, mut texts) = (Vec::new(), Vec::new());
        if let Some(unit) = self.unit {
            let shapes = self.drawn().shapes.iter();
            for shape in shapes.filter(|shape| unit == 0 || shape.pin().is_none()) {
                shape_items(shape, 0, symbol, None, &mut items, &mut texts);
            }
        }
        items.append(&mut texts);
        Drawing { items, paper: None }
    }

    /// The symbol as it is placed at the origin of a sheet.
    fn placed(&self) -> PlacedSymbol {
        let own = self.symbol();
        let prefix = own.prefix.as_ref().or(self.inherited.prefix.as_ref());
        PlacedSymbol {
            reference: format!("{}?", prefix.map_or("U", String::as_str)),
            value: own.name.clone(),
            ..PlacedSymbol::default()
        }
    }
}

fn moved(shape: &Shape, by: Point) -> Shape {
    shape.map(|point| Point {
        x: point.x.saturating_add(by.x),
        y: point.y.saturating_add(by.y),
    })
}

fn is_within(point: Point, a: Point, b: Point) -> bool {
    (a.x.min(b.x)..=a.x.max(b.x)).contains(&point.x)
        && (a.y.min(b.y)..=a.y.max(b.y)).contains(&point.y)
}
