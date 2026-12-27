//! Putting objects on the shown sheet and taking them away.

use nova_core::reference::{next_reference, unit_reference};
use nova_core::{
    Command, Id, Ink, InkShape, Label, LabelKind, NoConnect, Object, PlacedSymbol, Point, Sketch,
    Wire,
};

use super::{EditError, Editor, FULL_TURN};

impl Editor {
    /// Places a library symbol, numbered with the next free reference. Of a
    /// part in units it is the first one. See [`Editor::place_unit`].
    ///
    /// # Errors
    ///
    /// Returns [`EditError::UnknownSymbol`] if no library has `lib`.
    pub fn place_symbol(
        &mut self,
        lib: &str,
        at: Point,
        turn: u32,
        flip: bool,
    ) -> Result<Id, EditError> {
        let info = (self.project.libraries.symbol(lib))
            .ok_or_else(|| EditError::UnknownSymbol(lib.to_string()))?;
        let prefix = info.prefix.as_deref().unwrap_or("U");
        let reference = next_reference(prefix, self.references().iter().map(String::as_str));
        let unit = info.unit_name(None).map(str::to_string);
        let name = format!("Place {}", unit_reference(&reference, unit.as_deref()));
        let symbol = PlacedSymbol {
            sheet: self.place.sheet,
            lib: Some(lib.to_string()),
            unit,
            reference,
            value: info.name,
            at,
            turn: turn % FULL_TURN,
            flip,
            ..PlacedSymbol::default()
        };
        let id = Id::new_v4();
        self.execute_numbered(name, vec![Command::Add(id, Object::Symbol(symbol))])?;
        Ok(id)
    }

    /// Draws a wire, with one corner if the points are not level or upright
    /// from one another: first across, then up or down.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if a wire cannot be added.
    pub fn add_wire(&mut self, from: Point, to: Point) -> Result<Vec<Id>, EditError> {
        let sheet = self.place.sheet;
        let wires: Vec<(Id, Wire)> = (path(from, to).into_iter())
            .map(|(from, to)| (Id::new_v4(), Wire { sheet, from, to }))
            .collect();
        let commands = (wires.iter())
            .map(|&(id, wire)| Command::Add(id, Object::Wire(wire)))
            .collect();
        self.execute("Draw wire", commands)?;
        Ok(wires.into_iter().map(|(id, _)| id).collect())
    }

    /// Names the net at a point.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::EmptyName`] for an empty name.
    pub fn add_label(&mut self, name: &str, kind: LabelKind, at: Point) -> Result<Id, EditError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(EditError::EmptyName);
        }
        let label = Label {
            sheet: self.place.sheet,
            name: name.to_string(),
            kind,
            at,
        };
        let id = Id::new_v4();
        let step = format!("Add label {name}");
        self.execute(step, vec![Command::Add(id, Object::Label(label))])?;
        Ok(id)
    }

    /// Marks a pin as not to be connected. A mark that is there is kept.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if the mark cannot be added.
    pub fn add_no_connect(&mut self, at: Point) -> Result<Id, EditError> {
        let marks = &self.page.no_connects;
        if let Some((&id, _)) = marks.iter().find(|(_, mark)| mark.at == at) {
            return Ok(id);
        }
        let id = Id::new_v4();
        let mark = Object::NoConnect(NoConnect {
            sheet: self.place.sheet,
            at,
        });
        self.execute("Add no-connect mark", vec![Command::Add(id, mark)])?;
        Ok(id)
    }

    /// Draws a text or a figure. A text is then selected, so that it can be
    /// written.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if it cannot be added.
    pub fn add_sketch(&mut self, shape: InkShape) -> Result<Id, EditError> {
        let id = Id::new_v4();
        let name = format!("Draw {}", shape.name());
        let is_text = matches!(shape, InkShape::Text(_));
        let ink = Ink { shape, width: 0 };
        let sketch = Object::Sketch(Sketch {
            sheet: self.place.sheet,
            ink,
        });
        self.execute(name, vec![Command::Add(id, sketch)])?;
        if is_text {
            self.select([id]);
        }
        Ok(id)
    }

    /// Removes what is selected. A part of which another unit is on a sheet
    /// stays with that one.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if an object cannot be removed.
    pub fn delete_selection(&mut self) -> Result<(), EditError> {
        let name = self.step_name("Delete");
        let commands = self.removal(&self.selection);
        self.execute_numbered(name, commands)
    }
}

/// The ends of the wires from one point to another, level and upright.
pub(crate) fn path(from: Point, to: Point) -> Vec<(Point, Point)> {
    let corner = Point { x: to.x, y: from.y };
    [(from, corner), (corner, to)]
        .into_iter()
        .filter(|(from, to)| from != to)
        .collect()
}
