//! What a click on the drawing of a symbol does.

use nova_core::{Direction, Pin, PinKind, Point, Shape, next_pin_number, snap};

use super::{FINE_GRID, SymbolEditor};
use crate::draw::shape_items;
use crate::{GRID, Item};

/// The tool for drawing a symbol that is in hand.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum SymbolTool {
    /// Selects what is clicked.
    #[default]
    Select,
    /// Draws lines, from point to point.
    Line {
        /// Where the line being drawn starts.
        from: Option<Point>,
    },
    /// Draws boxes, from corner to corner.
    Box {
        /// The first corner of the box being drawn.
        from: Option<Point>,
    },
    /// Places pins, numbered one after the other.
    Pin {
        /// Where the body of the symbol is, seen from the end of the pin.
        toward: Direction,
    },
}

impl SymbolEditor {
    /// The tool in hand.
    pub fn tool(&self) -> &SymbolTool {
        &self.tool
    }

    /// Takes a tool in hand.
    pub fn set_tool(&mut self, tool: SymbolTool) {
        self.tool = tool;
    }

    /// Clicks at a point with the tool in hand. `tolerance` is how near counts
    /// as on, and `add` adds to the selection or takes from it.
    pub fn click(&mut self, at: Point, tolerance: i64, add: bool) {
        match self.tool.clone() {
            SymbolTool::Select => {
                let hit = self.hit(at, tolerance);
                let mut selection = match add {
                    true => self.selection().clone(),
                    false => Default::default(),
                };
                if let Some(index) = hit
                    && !selection.remove(&index)
                {
                    selection.insert(index);
                }
                self.select(selection);
            }
            SymbolTool::Line { from } => {
                let to = snap(at, FINE_GRID);
                let next = match from {
                    None => Some(to),
                    // A second click in one place ends the line.
                    Some(from) if from == to => None,
                    Some(from) => {
                        self.add(Shape::Stroke { from, to });
                        Some(to)
                    }
                };
                self.tool = SymbolTool::Line { from: next };
            }
            SymbolTool::Box { from } => {
                let to = snap(at, FINE_GRID);
                let next = match from {
                    None => Some(to),
                    Some(from) if from == to => None,
                    // Without an inside it would be a line.
                    Some(from) if from.x == to.x || from.y == to.y => Some(from),
                    Some(from) => {
                        self.add(Shape::Box { from, to });
                        None
                    }
                };
                self.tool = SymbolTool::Box { from: next };
            }
            SymbolTool::Pin { toward } => {
                let pin = self.next_pin(at, toward);
                self.add(Shape::Pin(pin));
                self.select([self.shapes().len() - 1]);
            }
        }
    }

    /// What a click at the cursor would put there, to show under it.
    pub fn preview(&self, cursor: Point) -> Vec<Item> {
        let shape = match self.tool {
            SymbolTool::Line { from: Some(from) } => Shape::Stroke {
                from,
                to: snap(cursor, FINE_GRID),
            },
            SymbolTool::Box { from: Some(from) } => Shape::Box {
                from,
                to: snap(cursor, FINE_GRID),
            },
            SymbolTool::Pin { toward } => Shape::Pin(self.next_pin(cursor, toward)),
            _ => return Vec::new(),
        };
        let (mut items, mut texts) = (Vec::new(), Vec::new());
        shape_items(&shape, 0, &self.placed(), None, &mut items, &mut texts);
        items.append(&mut texts);
        items
    }

    /// Steps back: ends the line or box being drawn, or else puts the tool
    /// away, or else clears the selection.
    pub fn cancel(&mut self) {
        match &self.tool {
            SymbolTool::Line { from: Some(_) } => self.tool = SymbolTool::Line { from: None },
            SymbolTool::Box { from: Some(_) } => self.tool = SymbolTool::Box { from: None },
            SymbolTool::Select => self.select([]),
            _ => self.tool = SymbolTool::Select,
        }
    }

    /// The pin that is placed next, of the type and length of the last one.
    fn next_pin(&self, at: Point, toward: Direction) -> Pin {
        let pins = self.shapes().iter().filter_map(|shape| match shape {
            Shape::Pin(pin) => Some(pin),
            _ => None,
        });
        let last = pins.clone().next_back();
        Pin {
            number: next_pin_number(pins.map(|pin| &*pin.number)),
            kind: last.map_or(PinKind::Passive, |pin| pin.kind),
            name: None,
            at: snap(at, GRID),
            length: last.map_or(2 * GRID, |pin| pin.length),
            toward,
        }
    }
}
