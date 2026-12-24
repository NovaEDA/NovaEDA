//! Going from sheet to sheet, and changing the list of them.

use nova_core::{Command, FIRST_SHEET, Id, Object, Sheet};

use super::{EditError, Editor};
use crate::Tool;

impl Editor {
    /// The sheet that is shown. What is drawn, clicked and pasted is on it.
    pub fn sheet(&self) -> Id {
        self.sheet
    }

    /// Shows another sheet. Nothing is selected then, and what was begun on
    /// the sheet before is not finished. A sheet that is not there is not
    /// shown.
    pub fn show_sheet(&mut self, sheet: Id) {
        if sheet == self.sheet || self.project.schematic.sheet(sheet).is_none() {
            return;
        }
        self.leave_sheet();
        self.sheet = sheet;
        self.changed();
    }

    /// Selects these objects. If none of them is on the shown sheet, that of
    /// the first one is shown.
    pub fn show(&mut self, ids: impl IntoIterator<Item = Id>) {
        let ids: Vec<Id> = ids.into_iter().collect();
        if !ids.iter().any(|id| self.is_shown(*id)) {
            let mut sheets = ids.iter().filter_map(|id| self.object(*id)?.sheet());
            if let Some(sheet) = sheets.next() {
                self.show_sheet(sheet);
            }
        }
        self.select(ids);
    }

    /// Ends what was begun on the shown sheet, but keeps the tool.
    pub(super) fn leave_sheet(&mut self) {
        self.selection.clear();
        self.pivot = None;
        match &mut self.tool {
            Tool::Wire { from } => *from = None,
            Tool::Draw(pen) => while pen.cancel() {},
            _ => {}
        }
    }

    /// The name for a sheet, if it is not empty and no sheet but `own` has it.
    fn free_name(&self, name: &str, own: Option<Id>) -> Result<String, EditError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(EditError::EmptyName);
        }
        let lower = name.to_lowercase();
        let mut others = (self.project.schematic.sheets.iter())
            .filter(|sheet| Some(sheet.id) != own)
            .map(|sheet| sheet.title().to_lowercase());
        match others.any(|other| other == lower) {
            true => Err(EditError::SheetName(name.to_string())),
            false => Ok(name.to_string()),
        }
    }

    /// Adds a sheet after the others, and shows it. `is_taken` says whether
    /// there is a file already, given by its path in the project.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::EmptyName`] for an empty name, and
    /// [`EditError::SheetName`] if another sheet has it.
    pub fn add_sheet(
        &mut self,
        name: &str,
        is_taken: impl Fn(&str) -> bool,
    ) -> Result<Id, EditError> {
        let name = self.free_name(name, None)?;
        let mut sheets = self.project.schematic.sheets.clone();
        let file = Sheet::free_file(&name, |file| {
            let lower = file.to_lowercase();
            sheets
                .iter()
                .any(|sheet| sheet.file.to_lowercase() == lower)
                || is_taken(file)
        });
        let step = format!("Add sheet {name}");
        let sheet = Sheet::new(name, file);
        let id = sheet.id;
        sheets.push(sheet);
        self.execute(step, vec![Command::SetSheets(sheets)])?;
        self.show_sheet(id);
        Ok(id)
    }

    /// Gives a sheet another name. Its file stays the same.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::EmptyName`] for an empty name,
    /// [`EditError::SheetName`] if another sheet has it and
    /// [`EditError::Missing`] if there is no such sheet.
    pub fn rename_sheet(&mut self, id: Id, name: &str) -> Result<(), EditError> {
        let old = self.project.schematic.sheet(id).ok_or(EditError::Missing)?;
        let old = old.title().to_string();
        let name = self.free_name(name, Some(id))?;
        if name == old {
            return Ok(());
        }
        let step = format!("Rename sheet {old} to {name}");
        let mut sheets = self.project.schematic.sheets.clone();
        for sheet in sheets.iter_mut().filter(|sheet| sheet.id == id) {
            sheet.name.clone_from(&name);
        }
        self.execute(step, vec![Command::SetSheets(sheets)])
    }

    /// Moves a sheet to another place in the list, counted from 0. The first
    /// one stays the first, as the project file names it apart.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Missing`] if there is no such sheet.
    pub fn move_sheet(&mut self, id: Id, place: usize) -> Result<(), EditError> {
        let mut sheets = self.project.schematic.sheets.clone();
        let old = sheets.iter().position(|sheet| sheet.id == id);
        let old = old.ok_or(EditError::Missing)?;
        let place = place.clamp(1, sheets.len().saturating_sub(1).max(1));
        if id == FIRST_SHEET || old == place {
            return Ok(());
        }
        let sheet = sheets.remove(old);
        let step = format!("Move sheet {}", sheet.title());
        sheets.insert(place, sheet);
        self.execute(step, vec![Command::SetSheets(sheets)])
    }

    /// Deletes a sheet with all that is on it. If it was shown, the one before
    /// it is shown then.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::FirstSheet`] for the first sheet and
    /// [`EditError::Missing`] if there is no such sheet.
    pub fn delete_sheet(&mut self, id: Id) -> Result<(), EditError> {
        if id == FIRST_SHEET {
            return Err(EditError::FirstSheet);
        }
        let mut sheets = self.project.schematic.sheets.clone();
        let place = sheets.iter().position(|sheet| sheet.id == id);
        let sheet = sheets.remove(place.ok_or(EditError::Missing)?);
        let before = place.and_then(|place| sheets.get(place.checked_sub(1)?));
        let before = before.map(|sheet| sheet.id);
        let page = self.project.schematic.page(id);
        let mut commands: Vec<Command> = page.ids().map(Command::Remove).collect();
        commands.push(Command::SetSheets(sheets));
        let was_shown = self.sheet == id;
        self.execute(format!("Delete sheet {}", sheet.title()), commands)?;
        if let Some(before) = before.filter(|_| was_shown) {
            self.show_sheet(before);
        }
        Ok(())
    }

    /// Moves what is selected to the same place on another sheet, and shows
    /// that. Wires that were on it do not go along.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Missing`] if there is no such sheet.
    pub fn move_to_sheet(&mut self, sheet: Id) -> Result<(), EditError> {
        let to = self.project.schematic.sheet(sheet);
        let to = to.ok_or(EditError::Missing)?.title().to_string();
        if sheet == self.sheet || self.selection.is_empty() {
            return Ok(());
        }
        let name = format!("{} to {to}", self.step_name("Move"));
        let moved: Vec<(Id, Object)> = self.selected();
        let ids: Vec<Id> = moved.iter().map(|(id, _)| *id).collect();
        let commands = moved.into_iter().map(|(id, mut object)| {
            object.set_sheet(sheet);
            Command::Replace(id, object)
        });
        self.execute(name, commands.collect())?;
        self.show(ids);
        Ok(())
    }
}
