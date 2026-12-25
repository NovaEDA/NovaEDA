//! Blocks that show a sheet inside of another one.

use std::collections::BTreeMap;

use nova_core::{
    Block, BlockPin, Command, FIRST_SHEET, Id, LabelKind, Object, Place, Point, Sheet, Size, snap,
    text_width,
};

use super::{EditError, Editor, GRID, points_of};
use crate::Tool;
use crate::draw::PIN_TEXT;

/// How far pins of a block are from one another when they are made.
const PITCH: i64 = 2 * GRID;

/// Where a pin of a block is moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinStep {
    /// Up, or to the left at the upper and lower edges.
    Back,
    /// Down, or to the right.
    On,
    /// To the opposite edge.
    Across,
}

impl PinStep {
    /// Every one of them.
    pub const ALL: [PinStep; 3] = [PinStep::Back, PinStep::On, PinStep::Across];
}

/// The top left corner and the size of the rectangle between two corners.
pub(crate) fn rectangle(a: Point, b: Point) -> (Point, Size) {
    let at = Point {
        x: a.x.min(b.x),
        y: a.y.min(b.y),
    };
    let size = Size {
        width: a.x.max(b.x).saturating_sub(at.x),
        height: a.y.max(b.y).saturating_sub(at.y),
    };
    (at, size)
}

/// The next length on the grid.
fn round_up(length: i64) -> i64 {
    let steps = length.div_euclid(GRID) + i64::from(length.rem_euclid(GRID) > 0);
    steps.saturating_mul(GRID)
}

impl Editor {
    /// What a block is called for the reader: its name, or that of its sheet.
    pub fn block_title(&self, block: &Block) -> String {
        let mut sheets = self.project.schematic.sheets.iter();
        let sheet = sheets.find(|sheet| sheet.file == block.file);
        match (block.name.as_str(), sheet) {
            ("", Some(sheet)) => sheet.title().to_string(),
            ("", None) => block.file.clone(),
            (name, _) => name.to_string(),
        }
    }

    /// The sheet that a block shows.
    fn sheet_in(&self, block: &Block) -> Option<&Sheet> {
        let sheets = &self.project.schematic.sheets;
        let mut sheets = sheets.iter().filter(|sheet| sheet.id != FIRST_SHEET);
        sheets.find(|sheet| sheet.file == block.file)
    }

    /// Goes into a block of the shown sheet. Returns whether there is one with
    /// a sheet to show.
    pub fn enter(&mut self, block: Id) -> bool {
        let shown = self.page.blocks.get(&block);
        let Some(sheet) = shown.and_then(|block| self.sheet_in(block)) else {
            return false;
        };
        let path = self.place.path.iter().copied().chain([block]).collect();
        let sheet = sheet.id;
        let place = Place { path, sheet };
        let is_there = self.places.iter().any(|(known, _)| *known == place);
        if is_there {
            self.show_place(place);
        }
        is_there
    }

    /// Goes out of the block whose sheet is shown, and selects it. Returns
    /// whether there was one.
    pub fn leave(&mut self) -> bool {
        let Some((block, path)) = self.place.path.split_last() else {
            return false;
        };
        let (block, path) = (*block, path.to_vec());
        let Some(sheet) = (self.project.schematic.blocks.get(&block)).map(|block| block.sheet)
        else {
            return false;
        };
        self.show_place(Place { path, sheet });
        self.select([block]);
        true
    }

    /// The name for a block on the shown sheet, if none but `own` has it. A
    /// block may have none.
    fn free_block_name(&self, name: &str, own: Option<Id>) -> Result<String, EditError> {
        let name = name.trim();
        let lower = name.to_lowercase();
        let others = self.page.blocks.iter().filter(|(id, _)| Some(**id) != own);
        let mut others = others.map(|(_, block)| block.name.to_lowercase());
        match !name.is_empty() && others.any(|other| other == lower) {
            true => Err(EditError::BlockName(name.to_string())),
            false => Ok(name.to_string()),
        }
    }

    /// The tool that draws a block which shows a sheet.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::BlockName`] if another block on the shown sheet has
    /// the name, and [`EditError::Endless`] if this sheet is on the way to the
    /// shown one.
    pub fn block_tool(&self, name: &str, sheet: Sheet) -> Result<Tool, EditError> {
        let name = self.free_block_name(name, None)?;
        let leads_here = |(place, _): &&(Place, String)| {
            place.sheet == sheet.id && self.place.path.starts_with(&place.path)
        };
        if sheet.id == FIRST_SHEET || self.places.iter().any(|place| leads_here(&place)) {
            return Err(EditError::Endless);
        }
        let from = None;
        Ok(Tool::Block { name, sheet, from })
    }

    /// Draws a block from corner to corner that shows a sheet, with a pin for
    /// each port on it. It is larger if it could not hold them. A sheet that is
    /// not in the design is added in the same step.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::BlockName`] if another block on the sheet has the
    /// name, and [`EditError::Endless`] if the sheet would be inside itself.
    pub fn add_block(
        &mut self,
        name: &str,
        sheet: Sheet,
        from: Point,
        to: Point,
    ) -> Result<Id, EditError> {
        let name = self.free_block_name(name, None)?;
        if sheet.id == FIRST_SHEET {
            return Err(EditError::Endless);
        }
        let (at, size) = rectangle(snap(from, GRID), snap(to, GRID));
        let mut block = Block {
            sheet: self.place.sheet,
            file: sheet.file.clone(),
            name,
            at,
            size,
            pins: Vec::new(),
            references: BTreeMap::new(),
            build: Default::default(),
        };
        self.fit_pins(&mut block, sheet.id);
        let title = match block.name.as_str() {
            "" => sheet.title(),
            name => name,
        };
        let step = format!("Add block {title}");
        let mut commands = Vec::new();
        if self.project.schematic.sheet(sheet.id).is_none() {
            let mut sheets = self.project.schematic.sheets.clone();
            sheets.push(sheet);
            commands.push(Command::SetSheets(sheets));
        }
        let id = Id::new_v4();
        commands.push(Command::Add(id, Object::Block(block)));
        self.execute_numbered(step, commands)?;
        Ok(id)
    }

    /// The names of the ports on a sheet from top to bottom, each with whether
    /// it is on the right half of what is there.
    fn ports(&self, sheet: Id) -> Vec<(String, bool)> {
        let page = self.project.schematic.page(sheet);
        let objects = page.ids().filter_map(|id| self.object(id));
        let across = objects.flat_map(|object| points_of(&object)).map(|at| at.x);
        let ends = across.fold(None, |ends: Option<(i64, i64)>, x| {
            let (low, high) = ends.unwrap_or((x, x));
            Some((low.min(x), high.max(x)))
        });
        let (low, high) = ends.unwrap_or_default();
        let middle = low / 2 + high / 2;
        // Each name once, where it is furthest to the left.
        let mut places: BTreeMap<&str, Point> = BTreeMap::new();
        for label in page
            .labels
            .values()
            .filter(|label| label.kind == LabelKind::Port)
        {
            let known = places.entry(&label.name).or_insert(label.at);
            if (label.at.x, label.at.y) < (known.x, known.y) {
                *known = label.at;
            }
        }
        let mut ports: Vec<_> = places.into_iter().collect();
        ports.sort_by_key(|(_, at)| (at.y, at.x));
        (ports.into_iter())
            .map(|(name, at)| (name.to_string(), at.x > middle))
            .collect()
    }

    /// Gives a block a pin for each port of the sheet, and no others. Those
    /// that are there stay where they are.
    fn fit_pins(&self, block: &mut Block, sheet: Id) {
        let ports = self.ports(sheet);
        block
            .pins
            .retain(|pin| ports.iter().any(|(name, _)| *name == pin.name));
        for (name, is_right) in ports {
            if block.pins.iter().any(|pin| pin.name == name) {
                continue;
            }
            let x = if is_right { block.end().x } else { block.at.x };
            let mut at = snap(
                Point {
                    x: 0,
                    y: block.at.y.saturating_add(PITCH),
                },
                GRID,
            );
            at.x = x;
            let is_taken = |at: Point| {
                let mut pins = block.pins.iter();
                pins.any(|pin| pin.at.x == x && pin.at.y.abs_diff(at.y) < PITCH.unsigned_abs())
            };
            while is_taken(at) {
                at.y += GRID;
            }
            let room = (at.y + PITCH).saturating_sub(block.at.y);
            let height = block.size.height.max(room);
            resize(
                block,
                Size {
                    height,
                    ..block.size
                },
            );
            at.x = if is_right { block.end().x } else { block.at.x };
            block.pins.push(BlockPin { name, at });
        }
        resize(block, block.size);
    }

    fn block(&self, id: Id) -> Result<Block, EditError> {
        let block = self.project.schematic.blocks.get(&id);
        block.cloned().ok_or(EditError::Missing)
    }

    /// Puts a block in the place of the one it was, if it is another one.
    fn change_block(&mut self, id: Id, block: Block, step: String) -> Result<(), EditError> {
        if self.block(id)? == block {
            return Ok(());
        }
        self.execute(step, vec![Command::Replace(id, Object::Block(block))])
    }

    /// Changes the name and the size of a block. It never gets too small for
    /// its pins, which go along with the edges.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::BlockName`] if another block on the sheet has the
    /// name, and [`EditError::Missing`] if there is no such block.
    pub fn set_block(&mut self, id: Id, name: &str, size: Size) -> Result<(), EditError> {
        let mut block = self.block(id)?;
        block.name = self.free_block_name(name, Some(id))?;
        if size != block.size {
            resize(&mut block, size);
        }
        let step = format!("Change block {}", self.block_title(&block));
        self.change_block(id, block, step)
    }

    /// Gives a block the pins that the ports of its sheet ask for. New ones are
    /// put below the others.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Missing`] if there is no such block, or no sheet
    /// for it.
    pub fn update_pins(&mut self, id: Id) -> Result<(), EditError> {
        let mut block = self.block(id)?;
        let sheet = self.sheet_in(&block).ok_or(EditError::Missing)?.id;
        self.fit_pins(&mut block, sheet);
        let step = format!("Update pins of {}", self.block_title(&block));
        self.change_block(id, block, step)
    }

    /// Moves a pin of a block, counted from 0, to the next free place along its
    /// edge or to the opposite edge. At a corner it stays.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Missing`] if there is no such pin.
    pub fn move_pin(&mut self, id: Id, pin: usize, step: PinStep) -> Result<(), EditError> {
        let mut block = self.block(id)?;
        let BlockPin { name, at } = block.pins.get(pin).cloned().ok_or(EditError::Missing)?;
        let (from, to) = (block.at, block.end());
        let is_side = at.x == from.x || at.x == to.x;
        let moved = |by: i64| match is_side {
            true => Point { y: at.y + by, ..at },
            false => Point { x: at.x + by, ..at },
        };
        let across = |at: Point| match is_side {
            true => Point {
                x: if at.x == from.x { to.x } else { from.x },
                ..at
            },
            false => Point {
                y: if at.y == from.y { to.y } else { from.y },
                ..at
            },
        };
        let is_free = |at: &Point| {
            let is_inside = match is_side {
                true => from.y < at.y && at.y < to.y,
                false => from.x < at.x && at.x < to.x,
            };
            is_inside && !block.pins.iter().any(|pin| pin.at == *at)
        };
        let edge = if is_side {
            block.size.height
        } else {
            block.size.width
        };
        let ways = |sign: i64, first: i64| (first..=edge / GRID).map(move |by| sign * by * GRID);
        let new = match step {
            PinStep::Back => ways(-1, 1).map(moved).find(is_free),
            PinStep::On => ways(1, 1).map(moved).find(is_free),
            PinStep::Across => (ways(1, 0).chain(ways(-1, 1)))
                .map(|by| across(moved(by)))
                .find(is_free),
        };
        let Some(new) = new else {
            return Ok(());
        };
        block.pins[pin].at = new;
        let step = format!("Move pin {name} of {}", self.block_title(&block));
        self.change_block(id, block, step)
    }
}

/// Gives a block another size, or if its pins and their names need more, that.
/// Pins at the right and the lower edge go along.
fn resize(block: &mut Block, size: Size) {
    let (from, to) = (block.at, block.end());
    let (mut width, mut height) = (4 * GRID, 3 * GRID);
    let mut names = [0, 0];
    for pin in &block.pins {
        if pin.at.x == from.x || pin.at.x == to.x {
            height = height.max(pin.at.y.saturating_sub(from.y).saturating_add(GRID));
            let longest = &mut names[usize::from(pin.at.x != from.x)];
            *longest = text_width(&pin.name, PIN_TEXT).max(*longest);
        } else {
            width = width.max(pin.at.x.saturating_sub(from.x).saturating_add(GRID));
        }
    }
    let names = names[0].saturating_add(names[1]).saturating_add(3 * GRID);
    block.size = Size {
        width: round_up(size.width.max(width).max(names)),
        height: round_up(size.height.max(height)),
    };
    let end = block.end();
    for pin in &mut block.pins {
        if pin.at.x == from.x {
            continue;
        }
        if pin.at.x == to.x {
            pin.at.x = end.x;
        } else if pin.at.y == to.y {
            pin.at.y = end.y;
        }
    }
}
