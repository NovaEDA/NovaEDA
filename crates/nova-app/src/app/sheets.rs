//! Going from sheet to sheet, and changing the list of them.

use nova_core::{Area, FIRST_SHEET, Id, Place, Sheet};

use super::{Action, Dialog, NovaApp, Window};
use crate::canvas::{Gesture, View};
use crate::panels::Naming;

impl NovaApp {
    /// The sheets of the schematic, and which one is shown.
    pub(crate) fn sheets(&self) -> (&[Sheet], Id) {
        self.editor().map_or((&[], FIRST_SHEET), |editor| {
            (&editor.project().schematic.sheets, editor.sheet())
        })
    }

    /// Where all sheets are, with what each is called there, and the shown
    /// place.
    pub(crate) fn places(&self) -> (&[(Place, String)], Option<&Place>) {
        self.editor().map_or((&[], None), |editor| {
            (editor.places(), Some(editor.place()))
        })
    }

    /// Does what is about the sheets as a whole. Returns whether it was that.
    pub(super) fn perform_on_sheets(&mut self, action: &Action) -> bool {
        match action {
            Action::ShowSheet(id) => self.show_sheet(*id),
            Action::SheetBeside(is_back) => {
                let (places, shown) = self.places();
                let count = places.len();
                let at = places.iter().position(|(place, _)| Some(place) == shown);
                let step = if *is_back { count.saturating_sub(1) } else { 1 };
                let next = at.map(|at| places[(at + step) % count].0.id());
                if let Some(next) = next {
                    self.show_sheet(next);
                }
            }
            Action::NewSheet => {
                self.commit_fields();
                self.here.dialog = Some(Dialog::Sheet(Naming::new(None, String::new())));
            }
            Action::ChoosePaper => self.ask_for_paper(),
            Action::RenameSheet(id) => {
                self.commit_fields();
                let naming = self.place_at(*id).and_then(|place| {
                    let schematic = &self.editor()?.project().schematic;
                    Some(match place.path.last() {
                        Some(block) => {
                            let name = schematic.blocks.get(block)?.name.clone();
                            Naming::block(place.id(), name)
                        }
                        None => {
                            let name = schematic.sheet(place.sheet)?.title().to_string();
                            Naming::new(Some(place.id()), name)
                        }
                    })
                });
                self.here.dialog = naming.map(Dialog::Sheet);
            }
            Action::MoveSheet(id, place) => self.edit(|editor| editor.move_sheet(*id, *place)),
            Action::DeleteSheet(id) => self.delete_sheet(*id),
            Action::MoveToSheet(id) => {
                self.commit_fields();
                self.edit(|editor| editor.move_to_sheet(*id));
                self.follow_sheet();
                self.bring_selected();
            }
            _ => return false,
        }
        true
    }

    fn place_at(&self, id: Id) -> Option<&Place> {
        let mut places = self.places().0.iter().map(|(place, _)| place);
        places.find(|place| place.id() == id)
    }

    fn show_sheet(&mut self, id: Id) {
        self.commit_fields();
        if let Some(editor) = self.editor_mut() {
            editor.show_sheet(id);
        }
        self.follow_sheet();
    }

    fn delete_sheet(&mut self, id: Id) {
        self.commit_fields();
        let (sheets, _) = self.sheets();
        let sheet = sheets.iter().find(|sheet| sheet.id == id);
        let Some(name) = sheet.map(|sheet| sheet.title().to_string()) else {
            return;
        };
        self.here.message = self.texts.sheet.deleted.replace("{name}", &name);
        self.edit(|editor| editor.delete_sheet(id));
        self.follow_sheet();
    }

    /// Adds or renames a sheet or a block as it was typed.
    pub(crate) fn name_sheet(&mut self, naming: &Naming) -> Result<(), String> {
        let place = naming.sheet.and_then(|id| self.place_at(id)).cloned();
        let Some(document) = &mut self.document else {
            return Ok(());
        };
        let editor = &mut document.editor;
        let blocks = &editor.project().schematic.blocks;
        let block = place.as_ref().and_then(|place| place.path.last());
        let block = block.and_then(|id| Some((*id, blocks.get(id)?.size)));
        let result = match (block, place) {
            (Some((id, size)), _) => editor.set_block(id, &naming.name, size),
            (None, Some(place)) => editor.rename_sheet(place.sheet, &naming.name),
            (None, None) => document.add_sheet(&naming.name).map(|_| ()),
        };
        result.map_err(|error| error.to_string())?;
        self.follow_sheet();
        Ok(())
    }

    /// Shows the sheet that the editor is on as it was seen last, or as a
    /// whole if it was not seen yet.
    pub(crate) fn follow_sheet(&mut self) {
        let Some(sheet) = self.editor().map(|editor| editor.place().id()) else {
            return;
        };
        if sheet == self.viewed {
            return;
        }
        let bounds = self.editor().and_then(|editor| editor.drawing().bounds());
        let rect = self.view.rect();
        let view = self.views.remove(&sheet);
        let view = view.unwrap_or_else(|| View::fitting(rect, bounds, nova_schematic::GRID));
        let left = std::mem::replace(&mut self.view, view);
        self.views.insert(self.viewed, left);
        self.viewed = sheet;
        // The board can lead to another sheet too.
        let state = self.state_mut(Window::Schematic);
        state.gesture = Gesture::None;
        state.cursor = None;
    }

    /// Scrolls to what is selected on the sheet, if it is out of sight.
    pub(crate) fn bring_selected(&mut self) {
        let Some(editor) = self.editor() else {
            return;
        };
        let areas = editor.selection().iter();
        let areas = areas.filter_map(|id| editor.drawing().bounds_of(*id));
        let around = Area::around(areas.flat_map(|(low, high)| [low, high]));
        self.view.bring(around);
    }
}
