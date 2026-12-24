//! Going from sheet to sheet, and changing the list of them.

use nova_core::{Area, FIRST_SHEET, Id, Sheet};
use nova_schematic::Editor;

use super::{Action, Dialog, NovaApp};
use crate::canvas::{Gesture, View};
use crate::panels::Naming;

impl NovaApp {
    /// The sheets of the schematic, and which one is shown.
    pub(crate) fn sheets(&self) -> (&[Sheet], Id) {
        self.editor().map_or((&[], FIRST_SHEET), |editor| {
            (&editor.project().schematic.sheets, editor.sheet())
        })
    }

    /// Does what is about the sheets as a whole. Returns whether it was that.
    pub(super) fn perform_on_sheets(&mut self, action: &Action) -> bool {
        match action {
            Action::ShowSheet(id) => self.show_sheet(*id),
            Action::SheetBeside(is_back) => {
                let (sheets, shown) = self.sheets();
                let count = sheets.len();
                let at = sheets.iter().position(|sheet| sheet.id == shown);
                let step = if *is_back { count.saturating_sub(1) } else { 1 };
                let next = at.map(|at| sheets[(at + step) % count].id);
                if let Some(next) = next {
                    self.show_sheet(next);
                }
            }
            Action::NewSheet => {
                self.commit_fields();
                self.dialog = Some(Dialog::Sheet(Naming::new(None, String::new())));
            }
            Action::RenameSheet(id) => {
                self.commit_fields();
                let (sheets, _) = self.sheets();
                let sheet = sheets.iter().find(|sheet| sheet.id == *id);
                let name = sheet.map(|sheet| sheet.title().to_string());
                self.dialog = name.map(|name| Dialog::Sheet(Naming::new(Some(*id), name)));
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
        self.message = self.texts.sheet.deleted.replace("{name}", &name);
        self.edit(|editor| editor.delete_sheet(id));
        self.follow_sheet();
    }

    /// Adds or renames a sheet as it was typed.
    pub(crate) fn name_sheet(&mut self, naming: &Naming) -> Result<(), String> {
        let Some(document) = &mut self.document else {
            return Ok(());
        };
        let result = match naming.sheet {
            Some(id) => document.editor.rename_sheet(id, &naming.name),
            None => document.add_sheet(&naming.name).map(|_| ()),
        };
        result.map_err(|error| error.to_string())?;
        self.follow_sheet();
        Ok(())
    }

    /// Shows the sheet that the editor is on as it was seen last, or as a
    /// whole if it was not seen yet.
    pub(crate) fn follow_sheet(&mut self) {
        let Some(sheet) = self.editor().map(Editor::sheet) else {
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
        self.gesture = Gesture::None;
        self.cursor = None;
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
