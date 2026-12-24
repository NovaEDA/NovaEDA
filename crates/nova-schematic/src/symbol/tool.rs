//! What a click on the drawing of a symbol does.

use nova_core::{
    Direction, InkShape, Pen, PenKind, Pin, PinKind, Point, Shape, next_pin_number, snap,
};

use super::{FINE_GRID, SymbolEditor};
use crate::draw::shape_items;
use crate::{GRID, Item};

/// The tool for drawing a symbol that is in hand.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum SymbolTool {
    /// Selects what is clicked.
    #[default]
    Select,
    /// Draws figures. See [`SymbolEditor::pen_tool`].
    Draw(Pen),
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

    /// The tool that draws figures of a kind. Letters are as high as those of
    /// the last text.
    pub fn pen_tool(&self, kind: PenKind) -> SymbolTool {
        let last = self.shapes().iter().rev().find_map(|shape| match shape {
            Shape::Text(text) => Some(text.size),
            _ => None,
        });
        SymbolTool::Draw(Pen::new(kind, last.unwrap_or(GRID)))
    }

    /// Clicks at a point with the tool in hand. `tolerance` is how near counts
    /// as on, and `add` adds to the selection or takes from it.
    pub fn click(&mut self, at: Point, tolerance: i64, add: bool) {
        let shape = match &mut self.tool {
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
                return;
            }
            SymbolTool::Draw(pen) => {
                let drawn = pen.click(snap(at, FINE_GRID));
                drawn.map(|figure| shape_of(figure, pen.kind()))
            }
            SymbolTool::Pin { toward } => {
                let toward = *toward;
                Some(Shape::Pin(self.next_pin(at, toward)))
            }
        };
        let Some(shape) = shape else {
            return;
        };
        // What is written there can then be typed right away.
        let has_words = matches!(shape, Shape::Pin(_) | Shape::Text(_));
        self.add(shape);
        if has_words {
            self.select([self.shapes().len() - 1]);
        }
    }

    /// What a click at the cursor would put there, to show under it.
    pub fn preview(&self, cursor: Point) -> Vec<Item> {
        let shapes = match &self.tool {
            SymbolTool::Select => Vec::new(),
            SymbolTool::Draw(pen) => (pen.preview(snap(cursor, FINE_GRID)).into_iter())
                .map(|figure| shape_of(figure, pen.kind()))
                .collect(),
            SymbolTool::Pin { toward } => vec![Shape::Pin(self.next_pin(cursor, *toward))],
        };
        let symbol = self.placed();
        let (mut items, mut texts) = (Vec::new(), Vec::new());
        for shape in &shapes {
            shape_items(shape, 0, &symbol, None, &mut items, &mut texts);
        }
        items.append(&mut texts);
        items
    }

    /// Steps back: gives up the figure that is begun, or else puts the tool
    /// away, or else clears the selection.
    pub fn cancel(&mut self) {
        if let SymbolTool::Draw(pen) = &mut self.tool
            && pen.cancel()
        {
            return;
        }
        if std::mem::take(&mut self.tool) == SymbolTool::Select {
            self.select([]);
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

/// The shape of a symbol that a figure of a pen is.
fn shape_of(figure: InkShape, kind: PenKind) -> Shape {
    match figure {
        InkShape::Line { from, to } => Shape::Stroke { from, to },
        InkShape::Arc { from, over, to } => Shape::Arc { from, over, to },
        InkShape::Circle { at, radius, filled } => Shape::Circle { at, radius, filled },
        // The corners of a box, one after the other.
        InkShape::Polygon { contour, .. } if kind == PenKind::Box => Shape::Box {
            from: contour.corners[0].at,
            to: contour.corners[2].at,
        },
        InkShape::Polygon { contour, filled } => Shape::Polygon { contour, filled },
        InkShape::Text(text) => Shape::Text(text),
    }
}
