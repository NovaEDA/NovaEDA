//! Going from sheet to sheet, and changing the list of them.

use std::collections::BTreeSet;

use nova_core::{
    Command, FIRST_SHEET, Frame, Heading, Id, Object, Place, Point, Schematic, Sheet, Size, id_in,
    snap, whole,
};

use super::{EditError, Editor, GRID, object_of};
use crate::draw::{around, draw_objects};
use crate::frame::inside;

impl Editor {
    /// The sheet that is shown. What is drawn, clicked and pasted is on it.
    pub fn sheet(&self) -> Id {
        self.place.sheet
    }

    /// Where the shown sheet is in the design.
    pub fn place(&self) -> &Place {
        &self.place
    }

    /// Where all sheets are, with what each is called there. A sheet that
    /// blocks show is there for each of them.
    pub fn places(&self) -> &[(Place, String)] {
        &self.places
    }

    /// What is on the shown sheet. Its symbols have the references that are
    /// theirs at the shown place.
    pub fn page(&self) -> &Schematic {
        &self.page
    }

    /// The ID that something on the shown sheet has in the whole design, as in
    /// nets and on the board.
    pub fn whole_id(&self, id: Id) -> Id {
        id_in(&self.place.path, id)
    }

    /// Shows the sheet at a place, by the [ID of that](Place::id), or a sheet
    /// at the first place where it is. Nothing is selected then, and what was
    /// begun on the sheet before is not finished. A sheet that is not there is
    /// not shown.
    pub fn show_sheet(&mut self, id: Id) {
        let places = self.places.iter().map(|(place, _)| place);
        let mut same = places.clone().filter(|place| place.id() == id);
        let place = same
            .next()
            .or(places.clone().find(|place| place.sheet == id));
        if let Some(place) = place.cloned() {
            self.show_place(place);
        }
    }

    pub(super) fn show_place(&mut self, place: Place) {
        if place != self.place {
            self.leave_sheet();
            self.place = place;
            self.changed();
        }
    }

    /// Selects these objects, by their IDs in the whole design or on their
    /// sheets. If none of them is on the shown sheet, that of the first one is
    /// shown.
    pub fn show(&mut self, ids: impl IntoIterator<Item = Id>) {
        let ids: Vec<Id> = ids.into_iter().collect();
        if ids.iter().all(|id| self.is_shown(*id)) {
            return self.select(ids);
        }
        let whole = whole(&self.project.schematic);
        // Each with the place where it is.
        let found = ids.iter().filter_map(|id| {
            if self.is_shown(*id) {
                return Some((self.place.id(), *id));
            }
            if let Some(object) = object_of(&whole.schematic, *id) {
                return Some((object.sheet()?, whole.origin(*id)));
            }
            let sheet = self.object(*id)?.sheet()?;
            let mut places = self.places.iter().map(|(place, _)| place);
            let place = places.find(|place| place.sheet == sheet)?;
            Some((place.id(), *id))
        });
        let found: Vec<(Id, Id)> = found.collect();
        drop(whole);
        let shown = self.place.id();
        let is_here = found.iter().any(|(place, _)| *place == shown);
        let place = match found.first() {
            Some((first, _)) if !is_here => *first,
            _ => shown,
        };
        self.show_sheet(place);
        let there = found.into_iter().filter(|(known, _)| *known == place);
        self.select(there.map(|(_, id)| id).collect::<Vec<_>>());
    }

    /// Ends what was begun on the shown sheet, but keeps the tool.
    pub(super) fn leave_sheet(&mut self) {
        self.selection.clear();
        self.pivot = None;
        self.forget_start();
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

    /// A sheet that is not in the design yet. It is on such paper as the shown
    /// one. `is_taken` says whether there is a file already, given by its path
    /// in the project.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::EmptyName`] for an empty name, and
    /// [`EditError::SheetName`] if another sheet has it.
    pub fn new_sheet(
        &self,
        name: &str,
        is_taken: impl Fn(&str) -> bool,
    ) -> Result<Sheet, EditError> {
        let name = self.free_name(name, None)?;
        let sheets = &self.project.schematic.sheets;
        let file = Sheet::free_file(&name, |file| {
            let lower = file.to_lowercase();
            sheets
                .iter()
                .any(|sheet| sheet.file.to_lowercase() == lower)
                || is_taken(file)
        });
        let shown = self.project.schematic.sheet(self.place.sheet);
        let frame = shown.and_then(|sheet| sheet.frame);
        Ok(Sheet {
            frame: frame.map(|frame| Frame {
                at: Point::default(),
                ..frame
            }),
            ..Sheet::new(name, file)
        })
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
        let sheet = self.new_sheet(name, is_taken)?;
        let mut sheets = self.project.schematic.sheets.clone();
        let step = format!("Add sheet {}", sheet.title());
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

    /// Puts sheets on paper of this size, or on none, and says what is written
    /// in the title block of all sheets. That is one step, and none if it is so
    /// already.
    ///
    /// Paper stays where it is if all that is drawn is inside its frame, and
    /// is put around the drawing otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::PaperSize`] if paper cannot have the size.
    pub fn set_paper(
        &mut self,
        ids: &[Id],
        size: Option<Size>,
        heading: Heading,
    ) -> Result<(), EditError> {
        if size.is_some_and(|size| !Frame::is_possible(size)) {
            return Err(EditError::PaperSize);
        }
        let mut sheets = self.project.schematic.sheets.clone();
        for sheet in sheets.iter_mut().filter(|sheet| ids.contains(&sheet.id)) {
            if sheet.frame.map(|frame| frame.size) != size {
                let old = sheet.frame.unwrap_or_default().at;
                sheet.frame = size.map(|size| self.frame_around(sheet.id, old, size));
            }
        }
        let schematic = &self.project.schematic;
        let mut commands = Vec::new();
        if sheets != schematic.sheets {
            commands.push(Command::SetSheets(sheets));
        }
        if heading != schematic.heading {
            commands.push(Command::SetHeading(heading));
        }
        let step = match &commands[..] {
            [] => return Ok(()),
            [Command::SetSheets(_)] => "Change the paper",
            [_] => "Change the title block",
            _ => "Change the paper and the title block",
        };
        self.execute(step, commands)
    }

    /// Paper of this size at `at`, or around what is on the sheet if that would
    /// not be inside its frame.
    fn frame_around(&self, sheet: Id, at: Point, size: Size) -> Frame {
        let frame = Frame { at, size };
        let schematic = &self.project.schematic;
        let place = Place {
            sheet,
            ..Place::default()
        };
        let (page, units) = (schematic.page(sheet), schematic.units_at(&place));
        let items = draw_objects(&self.project.libraries, &page, &units, &schematic.sheets);
        let Some((low, high)) = around(items.iter()) else {
            return frame;
        };
        let room = inside(frame.area());
        let is_beyond = |a: Point, b: Point| a.x >= b.x && a.y >= b.y;
        if is_beyond(low, room.from) && is_beyond(room.to, high) {
            return frame;
        }
        let start = |low: i64, high: i64, side: i64| low.midpoint(high) - side / 2;
        let at = Point {
            x: start(low.x, high.x, size.width),
            y: start(low.y, high.y, size.height),
        };
        Frame {
            at: snap(at, GRID),
            size,
        }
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

    /// Deletes a sheet with all that is on it, but for parts of which a unit is
    /// on another one. If it was shown, the one before it is shown then.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::FirstSheet`] for the first sheet,
    /// [`EditError::InBlock`] for one that a block shows and
    /// [`EditError::Missing`] if there is no such sheet.
    pub fn delete_sheet(&mut self, id: Id) -> Result<(), EditError> {
        if id == FIRST_SHEET {
            return Err(EditError::FirstSheet);
        }
        let mut sheets = self.project.schematic.sheets.clone();
        let place = sheets.iter().position(|sheet| sheet.id == id);
        let sheet = sheets.remove(place.ok_or(EditError::Missing)?);
        let blocks = self.project.schematic.blocks.values();
        let blocks = blocks.filter(|block| block.file == sheet.file);
        // The first one as it is read.
        if let Some(block) = blocks.min_by_key(|block| (block.at.y, block.at.x)) {
            return Err(EditError::InBlock(self.block_title(block)));
        }
        let before = place.and_then(|place| sheets.get(place.checked_sub(1)?));
        let before = before.map(|sheet| sheet.id);
        let page = self.project.schematic.page(id);
        let mut commands = self.removal(&page.ids().collect());
        commands.push(Command::SetSheets(sheets));
        let was_shown = self.place.sheet == id;
        self.execute_numbered(format!("Delete sheet {}", sheet.title()), commands)?;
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
    /// Returns [`EditError::Missing`] if there is no such sheet and
    /// [`EditError::Endless`] if a block would show the sheet that it is on.
    pub fn move_to_sheet(&mut self, sheet: Id) -> Result<(), EditError> {
        let to = self.project.schematic.sheet(sheet);
        let to = to.ok_or(EditError::Missing)?.title().to_string();
        if sheet == self.place.sheet || self.selection.is_empty() {
            return Ok(());
        }
        let name = format!("{} to {to}", self.step_name("Move"));
        let moved: Vec<(Id, Object)> = self.selected();
        let ids: BTreeSet<Id> = moved.iter().map(|(id, _)| *id).collect();
        let groups = self.resettled(&ids, sheet);
        let commands = moved.into_iter().map(|(id, mut object)| {
            object.set_sheet(sheet);
            Command::Replace(id, object)
        });
        self.execute_numbered(name, commands.chain(groups).collect())?;
        self.show(ids);
        Ok(())
    }
}
