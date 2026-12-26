//! What a click on the sheet does.

use nova_core::{
    Block, Id, Ink, InkShape, Label, LabelKind, Pen, PenKind, PlacedSymbol, Point, Sheet, snap,
};

use crate::draw::{block_items, bus_item, ink_items, label_items, mark_items};
use crate::editor::{path, rectangle};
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
    /// Draws buses, from point to point.
    Bus {
        /// Where the bus being drawn starts.
        from: Option<Point>,
    },
    /// Draws wires out of a bus, each with the name of a net of it. See
    /// [`Editor::take_out`].
    Member {
        /// The names of the nets that are left, the next one first.
        names: Vec<String>,
        /// Where the wire being drawn leaves the bus.
        from: Option<Point>,
    },
    /// Draws a block that shows a sheet, from corner to corner.
    Block {
        /// What the block is called.
        name: String,
        /// The sheet, which is added to the design if it is not in it.
        sheet: Sheet,
        /// The corner where it was begun.
        from: Option<Point>,
    },
    /// Places a library symbol, over and over. Of a part in units it places the
    /// first one, and then the others with [`Tool::Unit`].
    Place {
        /// Which symbol.
        lib: String,
        /// How it is turned, in millidegrees.
        turn: u32,
        /// Whether it is mirrored.
        flip: bool,
    },
    /// Places the units of a part that are on no sheet, one after the other.
    /// See [`Editor::unit_tool`].
    Unit {
        /// The symbol of the part.
        symbol: Id,
        /// The unit that is placed next.
        unit: String,
        /// How it is turned, in millidegrees.
        turn: u32,
        /// Whether it is mirrored.
        flip: bool,
        /// The library symbol that is placed again after the last unit. Without
        /// one the tool is then put away.
        then: Option<String>,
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

    /// Goes back to before the first click of what is drawn by two.
    pub(crate) fn forget_start(&mut self) {
        match &mut self.tool {
            Tool::Wire { from }
            | Tool::Bus { from }
            | Tool::Member { from, .. }
            | Tool::Block { from, .. } => *from = None,
            Tool::Draw(pen) => while pen.cancel() {},
            _ => {}
        }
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
            Tool::Bus { from } => {
                let to = self.connect_point(at, tolerance);
                let next = match from {
                    None => Some(to),
                    Some(from) if from == to => None,
                    Some(from) => {
                        self.add_bus(from, to)?;
                        Some(to)
                    }
                };
                self.tool = Tool::Bus { from: next };
            }
            Tool::Member { names, from: None } => {
                let from = self.bus_point(at, tolerance);
                self.tool = Tool::Member { names, from };
            }
            Tool::Member {
                mut names,
                from: Some(from),
            } => {
                let to = self.connect_point(at, tolerance);
                if from != to && !names.is_empty() {
                    self.add_member(&names[0], from, to)?;
                    names.remove(0);
                }
                self.tool = match names.is_empty() {
                    true => Tool::Select,
                    false => Tool::Member { names, from: None },
                };
            }
            Tool::Block { name, sheet, from } => {
                let at = snap(at, GRID);
                let Some(from) = from else {
                    let from = Some(at);
                    self.tool = Tool::Block { name, sheet, from };
                    return Ok(());
                };
                let id = self.add_block(&name, sheet, from, at)?;
                self.tool = Tool::Select;
                self.select([id]);
            }
            Tool::Place { lib, turn, flip } => {
                let symbol = self.place_symbol(&lib, snap(at, GRID), turn, flip)?;
                if let Some(next) = self.units_of(symbol).get(1) {
                    self.tool = Tool::Unit {
                        symbol,
                        unit: next.name.clone(),
                        turn,
                        flip,
                        then: Some(lib),
                    };
                }
            }
            Tool::Unit {
                symbol,
                unit,
                turn,
                flip,
                ..
            } => {
                // It goes on with the next one by itself.
                self.place_unit(symbol, &unit, snap(at, GRID), turn, flip)?;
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
                    items.extend(path(*from, to).into_iter().map(|(from, to)| Item {
                        id: None,
                        pin: None,
                        layer: Layer::Wire,
                        width: 0,
                        figure: Figure::Line { from, to },
                    }));
                }
            }
            Tool::Bus { from } => {
                if let Some(from) = from {
                    let ways = path(*from, self.connect_point(cursor, tolerance));
                    items.extend((ways.into_iter()).map(|(from, to)| bus_item(None, from, to)));
                }
            }
            Tool::Member { names, from } => {
                let at = match from {
                    None => self.bus_point(cursor, tolerance),
                    Some(_) => Some(self.connect_point(cursor, tolerance)),
                };
                let at = at.unwrap_or_else(|| snap(cursor, GRID));
                if let Some(from) = from {
                    items.extend(path(*from, at).into_iter().map(|(from, to)| Item {
                        id: None,
                        pin: None,
                        layer: Layer::Wire,
                        width: 0,
                        figure: Figure::Line { from, to },
                    }));
                }
                if let Some(name) = names.first() {
                    let label = Label {
                        sheet: self.sheet(),
                        name: name.clone(),
                        kind: LabelKind::Signal,
                        at,
                    };
                    label_items(None, &label, &mut items);
                }
            }
            Tool::Block { name, sheet, from } => {
                if let Some(from) = from {
                    let (at, size) = rectangle(*from, snap(cursor, GRID));
                    let block = Block {
                        sheet: self.sheet(),
                        file: sheet.file.clone(),
                        name: name.clone(),
                        at,
                        size,
                        pins: Vec::new(),
                        references: Default::default(),
                        build: Default::default(),
                    };
                    block_items(None, &block, sheet.title(), &mut items);
                }
            }
            Tool::Place { lib, turn, flip } => {
                let info = self.project().libraries.symbol(lib);
                let prefix = info.as_ref().and_then(|info| info.prefix.clone());
                let symbol = PlacedSymbol {
                    lib: Some(lib.clone()),
                    reference: format!("{}?", prefix.as_deref().unwrap_or("U")),
                    at: snap(cursor, GRID),
                    turn: *turn,
                    flip: *flip,
                    ..PlacedSymbol::default()
                };
                symbol_items(info.as_ref(), &symbol, None, &mut items);
            }
            Tool::Unit {
                symbol,
                unit,
                turn,
                flip,
                ..
            } => {
                let schematic = &self.project().schematic;
                if let Some(symbol) = schematic.symbols.get(symbol) {
                    let part = PlacedSymbol {
                        unit: Some(unit.clone()),
                        at: snap(cursor, GRID),
                        turn: *turn,
                        flip: *flip,
                        ..symbol.in_variant(self.variant())
                    };
                    let lib = part.lib.as_deref();
                    let info = lib.and_then(|lib| self.project().libraries.symbol(lib));
                    symbol_items(info.as_ref(), &part, None, &mut items);
                }
            }
            Tool::Label { name, kind } => {
                let label = Label {
                    sheet: self.sheet(),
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
            Tool::Wire { from: Some(_) }
            | Tool::Bus { from: Some(_) }
            | Tool::Member { from: Some(_), .. }
            | Tool::Block { from: Some(_), .. } => self.forget_start(),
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
            Tool::Place { turn, .. } | Tool::Unit { turn, .. } => {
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
            Tool::Place { turn, flip, .. } | Tool::Unit { turn, flip, .. } => {
                *turn = (360_000 - *turn % 360_000) % 360_000;
                *flip = !*flip;
                Ok(())
            }
            _ => self.flip_selection(),
        }
    }
}
