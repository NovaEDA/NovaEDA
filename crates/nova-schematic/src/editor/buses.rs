//! Drawing buses, and wires that leave them.

use std::collections::BTreeSet;

use nova_core::{Command, Id, Label, LabelKind, Object, Point, Wire, bus_members, distance, snap};

use super::{EditError, Editor, GRID, path};
use crate::Tool;

impl Editor {
    /// Draws a bus, with one corner as [`Editor::add_wire`] does.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if a bus cannot be added.
    pub fn add_bus(&mut self, from: Point, to: Point) -> Result<Vec<Id>, EditError> {
        let sheet = self.place.sheet;
        let buses: Vec<(Id, Wire)> = (path(from, to).into_iter())
            .map(|(from, to)| (Id::new_v4(), Wire { sheet, from, to }))
            .collect();
        let commands = (buses.iter())
            .map(|&(id, bus)| Command::Add(id, Object::Bus(bus)))
            .collect();
        self.execute("Draw bus", commands)?;
        Ok(buses.into_iter().map(|(id, _)| id).collect())
    }

    /// The names of the nets of a bus on the shown sheet, as the labels and the
    /// pins of blocks on it and on those that it is joined with say.
    pub fn members_of(&self, bus: Id) -> Vec<String> {
        let page = &self.page;
        let mut waiting: Vec<Id> = page
            .buses
            .contains_key(&bus)
            .then_some(bus)
            .into_iter()
            .collect();
        let mut joined: BTreeSet<Id> = waiting.iter().copied().collect();
        while let Some(line) = waiting.pop().map(|id| page.buses[&id]) {
            for (id, other) in &page.buses {
                let is_beside = [other.from, other.to].iter().any(|end| line.contains(*end))
                    || [line.from, line.to].iter().any(|end| other.contains(*end));
                if is_beside && joined.insert(*id) {
                    waiting.push(*id);
                }
            }
        }
        let labels = page.labels.values().map(|label| (label.at, &label.name));
        let pins = page.blocks.values().flat_map(|block| &block.pins);
        let names = labels.chain(pins.map(|pin| (pin.at, &pin.name)));
        let mut members: Vec<String> = Vec::new();
        for (at, name) in names {
            if joined.iter().any(|id| page.buses[id].contains(at)) {
                let more = bus_members(name).unwrap_or_default();
                let more: Vec<String> = (more.into_iter())
                    .filter(|name| !members.contains(name))
                    .collect();
                members.extend(more);
            }
        }
        members
    }

    /// Takes the tool in hand that draws wires out of a bus, beginning with the
    /// one for the net `name`. The others follow in their order.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Missing`] if the bus has no net of that name.
    pub fn take_out(&mut self, bus: Id, name: &str) -> Result<(), EditError> {
        let mut names = self.members_of(bus);
        let first = names.iter().position(|known| known == name);
        names.drain(..first.ok_or(EditError::Missing)?);
        self.set_tool(Tool::Member { names, from: None });
        Ok(())
    }

    /// The point of the grid on a bus that is near another point.
    pub(crate) fn bus_point(&self, near: Point, tolerance: i64) -> Option<Point> {
        let at = snap(near, GRID);
        let is_near = distance(at, near) as i64 <= tolerance.max(GRID);
        let mut buses = self.page.buses.values();
        (is_near && buses.any(|bus| bus.contains(at))).then_some(at)
    }

    /// Draws a wire out of a bus with the name of one of its nets at the end.
    pub(crate) fn add_member(
        &mut self,
        name: &str,
        from: Point,
        to: Point,
    ) -> Result<(), EditError> {
        let sheet = self.place.sheet;
        let wires = path(from, to).into_iter();
        let wires = wires.map(|(from, to)| Object::Wire(Wire { sheet, from, to }));
        let label = Object::Label(Label {
            sheet,
            name: name.to_string(),
            kind: LabelKind::Signal,
            at: to,
        });
        let commands = wires
            .chain([label])
            .map(|object| Command::Add(Id::new_v4(), object));
        self.execute(format!("Take {name} out of a bus"), commands.collect())
    }
}
