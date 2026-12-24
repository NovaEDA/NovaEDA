//! What a click on the sheet does.

use nova_core::{Ink, InkShape, Label, LabelKind, Pen, PenKind, PlacedSymbol, Point, snap};

use crate::draw::{ink_items, label_items, mark_items};
use crate::editor::path;
use crate::{EditError, Editor, FINE_GRID, Figure, GRID, Item, Layer, symbol_items};

/// The tool in hand.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Tool {
    /// Selects what is clicked.
    #[default]
    Select,
    /// Draws wires, from point to point.
    Wire {
        /// Where the wire being drawn starts.
        from: Option<Point>,
    },
    /// Places a library symbol, over and over.
    Place {
        /// Which symbol.
        lib: String,
        /// How it is turned, in millidegrees.
        turn: u32,
        /// Whether it is mirrored.
        flip: bool,
    },
    /// Places labels of one name.
    Label {
        /// The name of the net.
        name: String,
        /// A signal, a supply or ground.
        kind: LabelKind,
    },
    /// Marks pins that are not to be connected.
    NoConnect,
    /// Draws texts and figures. See [`Editor::pen_tool`].
    Draw(Pen),
    /// Shows the net that is clicked apart from the others.
    Highlight,
}

impl Editor {
    /// The tool in hand.
    pub fn tool(&self) -> &Tool {
        &self.tool
    }

    /// Takes a tool in hand.
    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
    }

    /// The tool that draws figures of a kind. Letters are as high as those of
    /// a text that is there.
    pub fn pen_tool(&self, kind: PenKind) -> Tool {
        let sketches = self.project().schematic.sketches.values();
        let mut sizes = sketches.filter_map(|sketch| match &sketch.ink.shape {
            InkShape::Text(text) => Some(text.size),
            _ => None,
        });
        Tool::Draw(Pen::new(kind, sizes.next().unwrap_or(GRID)))
    }

    /// Clicks at a point of the sheet with the tool in hand. `tolerance` is
    /// how near counts as on, and `add` adds to the selection or takes from
    /// it.
    ///
    /// # Errors
    ///
    /// Returns [`EditError`] if what the click would do cannot be done.
    pub fn click(&mut self, at: Point, tolerance: i64, add: bool) -> Result<(), EditError> {
        if let Tool::Draw(pen) = &mut self.tool {
            let shape = pen.click(snap(at, FINE_GRID));
            return shape.map_or(Ok(()), |shape| self.add_sketch(shape).map(drop));
        }
        match self.tool.clone() {
            Tool::Select => {
                let hit = self.hit(at, tolerance);
                let mut selection = if add {
                    self.selection().clone()
                } else {
                    Default::default()
                };
                if let Some(id) = hit
                    && !selection.remove(&id)
                {
                    selection.insert(id);
                }
                self.select(selection);
            }
            Tool::Wire { from } => {
                let to = self.connect_point(at, tolerance);
                let next = match from {
                    None => Some(to),
                    // A second click in one place ends the wire.
                    Some(from) if from == to => None,
                    Some(from) => {
                        // Seen before the wire is there to be connected to.
                        let arrives = self.is_connection(to);
                        self.add_wire(from, to)?;
                        (!arrives).then_some(to)
                    }
                };
                self.tool = Tool::Wire { from: next };
            }
            Tool::Place { lib, turn, flip } => {
                self.place_symbol(&lib, snap(at, GRID), turn, flip)?;
            }
            Tool::Label { name, kind } => {
                let at = self.connect_point(at, tolerance);
                self.add_label(&name, kind, at)?;
            }
            Tool::NoConnect => {
                let at = self.connect_point(at, tolerance);
                self.add_no_connect(at)?;
            }
            Tool::Highlight => {
                self.highlight_at(at, tolerance);
            }
            // It has clicked already.
            Tool::Draw(_) => {}
        }
        Ok(())
    }

    /// What a click at the cursor would put there, to show under it.
    pub fn preview(&self, cursor: Point, tolerance: i64) -> Vec<Item> {
        let mut items = Vec::new();
        match &self.tool {
            Tool::Select | Tool::Highlight => {}
            Tool::Wire { from } => {
                if let Some(from) = from {
                    let to = self.connect_point(cursor, tolerance);
                    items.extend(path(*from, to).into_iter().map(|wire| Item {
                        id: None,
                        pin: None,
                        layer: Layer::Wire,
                        width: 0,
                        figure: Figure::Line {
                            from: wire.from,
                            to: wire.to,
                        },
                    }));
                }
            }
            Tool::Place { lib, turn, flip } => {
                let info = self.project().libraries.symbol(lib);
                let prefix = info.as_ref().and_then(|info| info.prefix.clone());
                let symbol = PlacedSymbol {
                    lib: Some(lib.clone()),
                    reference: format!("{}?", prefix.as_deref().unwrap_or("U")),
                    value: String::new(),
                    footprint: None,
                    at: snap(cursor, GRID),
                    turn: *turn,
                    flip: *flip,
                };
                symbol_items(info.as_ref(), &symbol, None, &mut items);
            }
            Tool::Label { name, kind } => {
                let label = Label {
                    name: name.clone(),
                    kind: *kind,
                    at: self.connect_point(cursor, tolerance),
                };
                label_items(None, &label, &mut items);
            }
            Tool::NoConnect => {
                mark_items(None, self.connect_point(cursor, tolerance), &mut items);
            }
            Tool::Draw(pen) => {
                for shape in pen.preview(snap(cursor, FINE_GRID)) {
                    ink_items(None, &Ink { shape, width: 0 }, &mut items);
                }
            }
        }
        items
    }

    /// Steps back: ends the wire or the figure being drawn, or else puts the
    /// tool away, or else clears the selection and the highlighted net.
    pub fn cancel(&mut self) {
        if let Tool::Draw(pen) = &mut self.tool
            && pen.cancel()
        {
            return;
        }
        match &self.tool {
            Tool::Wire { from: Some(_) } => self.tool = Tool::Wire { from: None },
            Tool::Select => {
                self.select([]);
                self.clear_highlight();
            }
            _ => self.tool = Tool::Select,
        }
    }

    /// Turns the symbol in hand, or else what is selected.
    ///
    /// # Errors
    ///
    /// Returns [`EditError`] if the selection cannot be turned.
    pub fn rotate(&mut self) -> Result<(), EditError> {
        match &mut self.tool {
            Tool::Place { turn, .. } => {
                *turn = (*turn + 90_000) % 360_000;
                Ok(())
            }
            _ => self.rotate_selection(),
        }
    }

    /// Mirrors the symbol in hand, or else what is selected.
    ///
    /// # Errors
    ///
    /// Returns [`EditError`] if the selection cannot be mirrored.
    pub fn flip(&mut self) -> Result<(), EditError> {
        match &mut self.tool {
            Tool::Place { turn, flip, .. } => {
                *turn = (360_000 - *turn % 360_000) % 360_000;
                *flip = !*flip;
                Ok(())
            }
            _ => self.flip_selection(),
        }
    }
}
