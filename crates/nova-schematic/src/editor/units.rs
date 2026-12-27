//! Parts that are drawn in units, which are placed apart.

use std::collections::{BTreeSet, HashMap, HashSet};

use nova_core::reference::{natural_cmp, unit_reference};
use nova_core::{Command, Id, NetPin, Object, PlacedSymbol, PlacedUnit, Point, Whole, whole};

use super::{EditError, Editor, FULL_TURN};
use crate::Tool;
use crate::draw::parts_of;

/// A unit of a part of the design.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartUnit {
    /// Its name, such as `B`.
    pub name: String,
    /// The symbol or the further unit that shows it, or `None` if it is on no
    /// sheet.
    pub shown_by: Option<Id>,
}

impl Editor {
    /// The part that a symbol or a further unit on the shown sheet is of, as
    /// it is drawn there: with the unit and where that is.
    pub fn part(&self, id: Id) -> Option<&PlacedSymbol> {
        let unit = || self.units.get(&id).map(|unit| &unit.part);
        self.page.symbols.get(&id).or_else(unit)
    }

    /// The symbols and the further units on the shown sheet, each as
    /// [`Editor::part`].
    pub fn parts(&self) -> impl Iterator<Item = (Id, &PlacedSymbol)> {
        parts_of(&self.page, &self.units)
    }

    /// The symbol that says what is known about a part: that of a further
    /// unit, or the symbol itself. `None` for something else.
    pub fn symbol_of(&self, id: Id) -> Option<Id> {
        let schematic = &self.project.schematic;
        let unit = schematic.units.get(&id);
        let symbol = unit.map_or(id, |unit| unit.symbol);
        schematic.symbols.contains_key(&symbol).then_some(symbol)
    }

    /// The symbols of these objects, each once.
    pub(super) fn symbols_of(&self, ids: impl IntoIterator<Item = Id>) -> BTreeSet<Id> {
        let ids = ids.into_iter();
        ids.filter_map(|id| self.symbol_of(id)).collect()
    }

    /// The ID that the symbol of a part on the shown sheet has in the whole
    /// design, as in nets and on the board.
    pub fn whole_symbol(&self, id: Id) -> Id {
        let unit = self.units.get(&id);
        unit.map_or_else(|| self.whole_id(id), |unit| unit.symbol)
    }

    /// What to call a part that is shown, such as `U1A` for a unit of `U1`.
    pub(super) fn called(&self, part: &PlacedSymbol) -> String {
        let lib = part.lib.as_deref();
        let info = lib.and_then(|lib| self.project.libraries.symbol(lib));
        let unit = part.unit.as_deref();
        let unit = info
            .as_ref()
            .map_or(unit, |info| info.unit_name(unit).or(unit));
        unit_reference(&part.reference, unit)
    }

    /// The units of the part that a symbol or a further unit is of, in the
    /// order of the library. A part in one piece has none.
    pub fn units_of(&self, id: Id) -> Vec<PartUnit> {
        let schematic = &self.project.schematic;
        let Some((id, symbol)) = self
            .symbol_of(id)
            .and_then(|id| Some((id, schematic.symbols.get(&id)?)))
        else {
            return Vec::new();
        };
        let lib = symbol.in_variant(self.variant()).lib.clone();
        let info = lib.and_then(|lib| self.project.libraries.symbol(&lib));
        let info = info.unwrap_or_default();
        let own = info.unit_name(symbol.unit.as_deref());
        let further = schematic.units.iter();
        let further: HashMap<&str, Id> = (further.filter(|(_, unit)| unit.symbol == id))
            .map(|(id, unit)| (&*unit.unit, *id))
            .collect();
        let units = info.units.iter().map(|unit| PartUnit {
            name: unit.name.clone(),
            shown_by: match own == Some(&*unit.name) {
                true => Some(id),
                false => further.get(&*unit.name).copied(),
            },
        });
        units.collect()
    }

    /// The tool that places the units of a part that are on no sheet, this one
    /// first. `None` if the part has it on a sheet, or has no such unit.
    pub fn unit_tool(&self, id: Id, unit: &str) -> Option<Tool> {
        let units = self.units_of(id);
        let open = units.iter().filter(|unit| unit.shown_by.is_none());
        let unit = open.map(|unit| &unit.name).find(|name| *name == unit)?;
        Some(Tool::Unit {
            symbol: self.symbol_of(id)?,
            unit: unit.clone(),
            turn: 0,
            flip: false,
            then: None,
        })
    }

    /// Places a further unit of a part on the shown sheet.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Missing`] if there is no such symbol,
    /// [`EditError::UnknownUnit`] if it has no such unit, and
    /// [`EditError::UnitPlaced`] if that is on a sheet already.
    pub fn place_unit(
        &mut self,
        symbol: Id,
        unit: &str,
        at: Point,
        turn: u32,
        flip: bool,
    ) -> Result<Id, EditError> {
        let symbol = self.symbol_of(symbol).ok_or(EditError::Missing)?;
        let units = self.units_of(symbol);
        let known = units.iter().find(|known| known.name == unit);
        let known = known.ok_or_else(|| EditError::UnknownUnit(unit.to_string()))?;
        if known.shown_by.is_some() {
            return Err(EditError::UnitPlaced(unit.to_string()));
        }
        let placed = PlacedUnit {
            sheet: self.place.sheet,
            symbol,
            unit: unit.to_string(),
            at,
            turn: turn % FULL_TURN,
            flip,
        };
        let part = self.project.schematic.symbols[&symbol].as_unit(&placed);
        let step = format!("Place {}", self.called(&part));
        let id = Id::new_v4();
        self.execute(step, vec![Command::Add(id, Object::Unit(placed))])?;
        Ok(id)
    }

    /// Lets a symbol or a further unit show another unit of its part. If that
    /// is on a sheet already, the two change places. Wires stay where they are.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Missing`] if this is of no part, and
    /// [`EditError::UnknownUnit`] if the part has no such unit.
    pub fn set_unit(&mut self, id: Id, unit: &str) -> Result<(), EditError> {
        let symbol = self.symbol_of(id).ok_or(EditError::Missing)?;
        let units = self.units_of(symbol);
        let wanted = units.iter().find(|known| known.name == unit);
        let wanted = wanted.ok_or_else(|| EditError::UnknownUnit(unit.to_string()))?;
        if wanted.shown_by == Some(id) {
            return Ok(());
        }
        let old = units.iter().find(|known| known.shown_by == Some(id));
        let reference = match self.part(id) {
            Some(part) => part.reference.clone(),
            None => self.project.schematic.symbols[&symbol].reference.clone(),
        };
        let mut commands = vec![self.showing(id, unit)?];
        let step = match (wanted.shown_by, old) {
            (Some(other), Some(old)) => {
                commands.push(self.showing(other, &old.name)?);
                format!("Swap units {} and {unit} of {reference}", old.name)
            }
            _ => format!("Change unit of {reference} to {unit}"),
        };
        self.execute(step, commands)
    }

    /// The command that lets a symbol or a further unit show this unit.
    fn showing(&self, id: Id, unit: &str) -> Result<Command, EditError> {
        let mut object = self.object(id).ok_or(EditError::Missing)?;
        match &mut object {
            Object::Symbol(symbol) => symbol.unit = Some(unit.to_string()),
            Object::Unit(placed) => placed.unit = unit.to_string(),
            _ => return Err(EditError::Missing),
        }
        Ok(Command::Replace(id, object))
    }

    /// The commands that take these objects away. If only the symbol of a part
    /// goes and a further unit stays, the symbol goes on where that is, as all
    /// that is known about the part is in it.
    pub(super) fn removal(&self, ids: &BTreeSet<Id>) -> Vec<Command> {
        let schematic = &self.project.schematic;
        let mut staying: HashMap<Id, Vec<(Id, &PlacedUnit)>> = HashMap::new();
        for (id, unit) in &schematic.units {
            if ids.contains(&unit.symbol) && !ids.contains(id) {
                staying.entry(unit.symbol).or_default().push((*id, unit));
            }
        }
        let mut commands = Vec::new();
        let mut heirs = HashMap::new();
        for id in ids {
            let heir = schematic.symbols.get(id).and_then(|symbol| {
                let units = staying.get(id)?.iter();
                let is_away = |unit: &PlacedUnit| unit.sheet != symbol.sheet;
                let (heir, unit) = units.min_by(|(_, a), (_, b)| {
                    (is_away(a).cmp(&is_away(b))).then_with(|| natural_cmp(&a.unit, &b.unit))
                })?;
                Some((*heir, symbol.as_unit(unit)))
            });
            match heir {
                Some((heir, symbol)) => {
                    commands.push(Command::Replace(*id, Object::Symbol(symbol)));
                    commands.push(Command::Remove(heir));
                    heirs.insert(heir, *id);
                }
                None => commands.push(Command::Remove(*id)),
            }
        }
        commands.extend(self.without(ids, &heirs));
        commands
    }

    /// What is selected as it can stand alone, each with its ID. The first of
    /// the units whose symbol is not selected is a symbol then, which has the
    /// ID of that.
    pub(super) fn pieces(&self) -> Vec<(Id, Object)> {
        let symbols = &self.project.schematic.symbols;
        let selected = self.selection.iter().copied();
        let mut own: HashSet<Id> = selected.filter(|id| symbols.contains_key(id)).collect();
        let pieces = self.selected().into_iter().map(|(id, object)| {
            let Object::Unit(unit) = &object else {
                return (id, object);
            };
            match symbols.get(&unit.symbol) {
                Some(symbol) if own.insert(unit.symbol) => {
                    (unit.symbol, Object::Symbol(symbol.as_unit(unit)))
                }
                _ => (id, object),
            }
        });
        pieces.collect()
    }

    /// The parts of some [`pieces`](Editor::pieces) that are still in the
    /// design and have none of the units that are among those, as after they
    /// were cut. The pieces go back to them.
    pub(super) fn waiting(&self, pieces: &[(Id, Object)]) -> HashSet<Id> {
        let symbols = &self.project.schematic.symbols;
        let mut units: HashMap<Id, Vec<Option<&str>>> = HashMap::new();
        for (id, object) in pieces {
            match object {
                Object::Symbol(symbol) => {
                    let is_same = |known: &PlacedSymbol| known.lib == symbol.lib;
                    if symbols.get(id).is_some_and(is_same) {
                        units.entry(*id).or_default().push(symbol.unit.as_deref());
                    }
                }
                Object::Unit(unit) => {
                    let own = units.entry(unit.symbol).or_default();
                    own.push(Some(&unit.unit));
                }
                _ => {}
            }
        }
        let waiting = units.into_iter().filter(|(id, wanted)| {
            let known = self.units_of(*id);
            let first = known.first().map(|unit| &*unit.name);
            wanted.iter().all(|wanted| {
                let wanted = wanted.or(first);
                let mut known = known.iter();
                known.any(|unit| Some(&*unit.name) == wanted && unit.shown_by.is_none())
            })
        });
        waiting.map(|(id, _)| id).collect()
    }

    /// Lets the tool that places units go on with the next one after a change
    /// of the design, or puts it away if the part has them all.
    pub(super) fn follow_tool(&mut self) {
        let Tool::Unit {
            symbol,
            unit,
            turn,
            flip,
            then,
        } = self.tool.clone()
        else {
            return;
        };
        let units = self.units_of(symbol).into_iter();
        let open = units.filter(|unit| unit.shown_by.is_none());
        let open: Vec<String> = open.map(|unit| unit.name).collect();
        let same = open.iter().find(|name| then.is_none() && **name == unit);
        self.tool = match (same.or(open.first()), then) {
            (Some(unit), then) => Tool::Unit {
                symbol,
                unit: unit.clone(),
                turn,
                flip,
                then,
            },
            (None, Some(lib)) => Tool::Place { lib, turn, flip },
            (None, None) => Tool::Select,
        };
    }

    /// Selects what shows a pin: its symbol, or the further unit that has it.
    /// If that is on another sheet, the sheet is shown.
    pub fn show_pin(&mut self, pin: &NetPin) {
        let whole = whole(&self.project.schematic);
        let id = self.shown_by(&whole, pin);
        drop(whole);
        self.show([id]);
    }

    /// Selects all that shows these parts on the shown sheet, by the IDs that
    /// their symbols have in the whole design. If nothing does, the sheet of
    /// the first one is shown.
    pub fn show_parts(&mut self, symbols: &BTreeSet<Id>) {
        let shown = |editor: &Self| -> Vec<Id> {
            let parts = editor.parts().map(|(id, _)| id);
            let own = parts.filter(|id| symbols.contains(&editor.whole_symbol(*id)));
            own.collect()
        };
        let mut found = shown(self);
        if found.is_empty() {
            self.show(symbols.iter().copied());
            found = shown(self);
        }
        self.select(found);
    }

    /// What shows a pin of a net, by its ID in the whole design. For a unit
    /// that is on no sheet it is the symbol.
    pub fn shown_by(&self, whole: &Whole, pin: &NetPin) -> Id {
        let schematic = &whole.schematic;
        let further = || {
            let symbol = schematic.symbols.get(&pin.symbol)?;
            let mut units = schematic.units.iter();
            // Most parts are in one piece, for which nothing is looked up.
            units.clone().find(|(_, unit)| unit.symbol == pin.symbol)?;
            let info = self.project.libraries.symbol(symbol.lib.as_deref()?)?;
            let mut pins = info.pins_by_unit();
            let (wanted, _) = pins.find(|(_, known)| known.number == pin.number)?;
            if info.unit_name(symbol.unit.as_deref()) == wanted {
                return None;
            }
            let (id, _) =
                units.find(|(_, unit)| unit.symbol == pin.symbol && Some(&*unit.unit) == wanted)?;
            Some(*id)
        };
        further().unwrap_or(pin.symbol)
    }
}
