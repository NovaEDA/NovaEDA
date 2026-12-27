//! Drawings of other programs on a sheet.

use nova_core::{Bundle, BundleNames, Command, Id, Ink, Object, Sketch};

use super::{EditError, Editor};

impl Editor {
    /// Puts a drawing on the shown sheet, such as a logo, and selects it. If
    /// it is of several pieces, they are a group that is called `name`.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if it cannot be added.
    pub fn place_artwork(&mut self, inks: Vec<Ink>, name: &str) -> Result<(), EditError> {
        /// A width of zero would be that of the other lines, which would make
        /// an area larger than it is.
        const THIN: i64 = 1_000;
        let sheet = self.place.sheet;
        let mut commands = Vec::with_capacity(inks.len() + 1);
        let mut ids = Vec::with_capacity(inks.len());
        for mut ink in inks {
            if ink.shape.is_filled() {
                ink.width = ink.width.max(THIN);
            }
            let id = Id::new_v4();
            ids.push(id);
            commands.push(Command::Add(id, Object::Sketch(Sketch { sheet, ink })));
        }
        if ids.is_empty() {
            return Ok(());
        }
        if ids.len() > 1 {
            let group = Bundle {
                sheet,
                name: BundleNames::new(&self.project.schematic.groups).take(name),
                members: ids.iter().copied().collect(),
            };
            commands.push(Command::Add(Id::new_v4(), Object::Group(group)));
        }
        self.execute(format!("Place {name}"), commands)?;
        self.select(ids);
        Ok(())
    }
}
