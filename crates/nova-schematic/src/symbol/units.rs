//! The units of a symbol that is drawn in pieces.

use std::collections::HashSet;

use nova_core::reference::unit_letters;
use nova_core::{Shape, SymbolInfo, SymbolUnit};

use super::shapes::Names;
use super::{SymbolEditor, SymbolError, SymbolTool};

impl SymbolEditor {
    /// The symbol whose drawing is shown: the one that is drawn, or what it
    /// takes over.
    pub(super) fn drawn(&self) -> &SymbolInfo {
        match self.symbol().is_drawn() {
            true => self.symbol(),
            false => &self.inherited,
        }
    }

    /// The symbol with the drawing that is shown as its own.
    pub(super) fn with_drawing(&self) -> SymbolInfo {
        let drawn = self.drawn();
        SymbolInfo {
            shapes: drawn.shapes.clone(),
            units: drawn.units.clone(),
            ..self.symbol().clone()
        }
    }

    /// The units that the symbol is drawn in. A part in one piece has none.
    pub fn units(&self) -> &[SymbolUnit] {
        &self.drawn().units
    }

    /// The place of the unit that is drawn, or `None` for what all units show
    /// and for a part in one piece.
    pub fn unit(&self) -> Option<usize> {
        self.unit
    }

    /// Draws another unit, or with `None` what all units show.
    pub fn show_unit(&mut self, unit: Option<usize>) {
        let is_there = unit.is_none_or(|unit| unit < self.units().len());
        if !is_there || unit == self.unit {
            return;
        }
        if let SymbolTool::Draw(pen) = &mut self.tool {
            pen.cancel();
        }
        self.unit = unit;
        self.select([]);
        self.draw();
    }

    /// Adds a unit, called by the next free letter, and draws it. What was
    /// drawn of a part in one piece is then its first unit. The new one is
    /// empty, or is a copy of the unit that is drawn, whose pins get the next
    /// free numbers.
    pub fn add_unit(&mut self, is_copy: bool) {
        let mut symbol = self.with_drawing();
        if symbol.units.is_empty() {
            symbol.units.push(SymbolUnit {
                name: unit_letters(0),
                shapes: std::mem::take(&mut symbol.shapes),
            });
        }
        let known: HashSet<&str> = symbol.units.iter().map(|unit| &*unit.name).collect();
        let mut letters = (0..).map(unit_letters);
        let name = letters.find(|name| !known.contains(&**name));
        let name = name.expect("there are more names than units");
        let mut shapes = Vec::new();
        if is_copy {
            let mut names = Names::of(symbol.pins());
            shapes.clone_from(&symbol.units[self.unit.unwrap_or(0)].shapes);
            for shape in &mut shapes {
                if let Shape::Pin(pin) = shape {
                    names.rename(pin);
                }
            }
        }
        let step = format!("Add unit {name}");
        symbol.units.push(SymbolUnit { name, shapes });
        self.unit = Some(symbol.units.len() - 1);
        self.select([]);
        self.apply(step, symbol);
    }

    /// Gives a unit another name. What is placed under the old one has to be
    /// placed again.
    ///
    /// # Errors
    ///
    /// Returns [`SymbolError`] if there is no such unit, if the name is empty
    /// or if another unit has it.
    pub fn rename_unit(&mut self, unit: usize, name: &str) -> Result<(), SymbolError> {
        let name = name.trim();
        let old = self.units().get(unit).ok_or(SymbolError::Missing)?;
        if name.is_empty() {
            return Err(SymbolError::NoUnitName);
        }
        let mut others = self.units().iter().enumerate();
        if others.any(|(index, known)| index != unit && known.name == name) {
            return Err(SymbolError::UnitTaken(name.to_string()));
        }
        if old.name != name {
            let step = format!("Rename unit {} to {name}", old.name);
            let mut symbol = self.with_drawing();
            symbol.units[unit].name = name.to_string();
            self.apply(step, symbol);
        }
        Ok(())
    }

    /// Takes a unit away with its drawing. If only one is left, the part is in
    /// one piece again.
    pub fn delete_unit(&mut self, unit: usize) {
        if unit >= self.units().len() {
            return;
        }
        let mut symbol = self.with_drawing();
        let deleted = symbol.units.remove(unit);
        if symbol.units.len() == 1 {
            let last = symbol.units.remove(0);
            symbol.shapes.extend(last.shapes);
        }
        self.unit = match symbol.units.len() {
            0 => None,
            count => Some(unit.min(count - 1)),
        };
        self.select([]);
        self.apply(format!("Delete unit {}", deleted.name), symbol);
    }

    /// Moves what is selected into another unit, or with `None` to what all
    /// units show, and draws that.
    pub fn move_to_unit(&mut self, unit: Option<usize>) {
        let is_there = unit.is_none_or(|unit| unit < self.units().len());
        if !is_there || unit == self.unit || self.selection.is_empty() {
            return;
        }
        let target = match unit {
            Some(unit) => format!("to unit {}", self.units()[unit].name),
            None => "to all units".to_string(),
        };
        let step = format!("{} {target}", self.step_name("Move"));
        let mut symbol = self.with_drawing();
        let (mut moved, mut kept) = (Vec::new(), Vec::new());
        for (index, shape) in self.shapes().iter().enumerate() {
            let list = match self.selection.contains(&index) {
                true => &mut moved,
                false => &mut kept,
            };
            list.push(shape.clone());
        }
        *shapes_of(&mut symbol, self.unit) = kept;
        let shapes = shapes_of(&mut symbol, unit);
        let first = shapes.len();
        shapes.extend(moved);
        let all = first..shapes.len();
        self.unit = unit;
        self.apply(step, symbol);
        self.select(all);
    }

    /// Shows a unit whose drawing is another than `before`, unless the one that
    /// is drawn is.
    pub(super) fn follow_unit(&mut self, before: &SymbolInfo) {
        let now = self.drawn();
        let count = now.units.len();
        let is_split = before.units.is_empty() && count > 0;
        let is_there = self.unit.is_none_or(|unit| unit < count) && !is_split;
        let is_changed = |unit: &Option<usize>| match *unit {
            Some(unit) => {
                let old = before.units.get(unit).map(|old| &old.shapes);
                old != Some(&now.units[unit].shapes)
            }
            None => before.shapes != now.shapes,
        };
        if is_there && is_changed(&self.unit) {
            return;
        }
        let mut all = (0..count).map(Some).chain([None]);
        self.unit = match all.find(is_changed) {
            Some(changed) => changed,
            None if is_there => self.unit,
            None => count.checked_sub(1),
        };
    }
}

/// What is drawn of a unit, or with `None` of all units.
pub(super) fn shapes_of(symbol: &mut SymbolInfo, unit: Option<usize>) -> &mut Vec<Shape> {
    match unit {
        Some(unit) => &mut symbol.units[unit].shapes,
        None => &mut symbol.shapes,
    }
}
