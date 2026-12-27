//! The menus that the second button of the mouse opens on a drawing.

use eframe::egui;
use nova_core::{Alike, Id, Point};
use nova_layout::BoardItem;

use crate::app::{Action, Dialog, NovaApp, Page};
use crate::canvas::{Drawn, View};
use crate::details::Details;

/// Where the second button was clicked, if that asks for a menu: a tool in
/// hand is put away instead.
pub(crate) fn menu_point<D: Drawn>(
    response: &egui::Response,
    view: &View,
    editor: &D,
) -> Option<Point> {
    let at = response.interact_pointer_pos()?;
    (response.secondary_clicked() && editor.is_selecting()).then(|| view.to_sheet(at))
}

impl NovaApp {
    /// Opens the menu if that was asked for at a point just now, and shows it
    /// while it is open.
    pub(crate) fn context_menu(
        &mut self,
        response: &egui::Response,
        opened_at: Option<Point>,
        actions: &mut Vec<Action>,
    ) {
        if response.secondary_clicked() && opened_at.is_none() {
            return;
        }
        if opened_at.is_some() {
            self.here.menu_at = opened_at;
        }
        let before = actions.len();
        response.context_menu(|ui| match &self.here.page {
            Some(page) => self.page_menu(ui, page, actions),
            None if self.board_page().is_some() => self.board_menu(ui, actions),
            None => self.sheet_menu(ui, actions),
        });
        if actions.len() > before {
            // What is done where the pointer is means where it was.
            self.here.cursor = self.here.menu_at;
        }
    }

    fn sheet_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let (menu, texts) = (&self.texts.menu, &self.texts);
        let selection = editor.selection();
        let is_part = |id: &Id| editor.part(*id).is_some();
        let has_symbols = selection.iter().any(is_part);
        let mut only = selection.iter();
        if let (Some(id), None) = (only.next(), only.next())
            && let Some(part) = editor.part(*id)
        {
            let details = &texts.details.ask;
            self.entry(ui, actions, details, Action::Details(*id));
            if let Some(lib) = &part.lib {
                let action = Action::EditSymbol(lib.clone());
                self.entry(ui, actions, &menu.edit_symbol, action);
            }
            self.unit_menu(ui, *id, actions);
        }
        if let (Some(id), 1) = (selection.first(), selection.len()) {
            self.block_menu(ui, *id, actions);
        }
        if has_symbols {
            let change = &texts.variants.change_symbol;
            self.entry(ui, actions, change, Action::PickSymbol);
            let pick = &texts.footprint.pick;
            self.entry(ui, actions, pick, Action::PickFootprint);
        }
        self.fitted_menu(ui, actions);
        if has_symbols {
            ui.separator();
        }
        if !selection.is_empty() {
            self.entry(ui, actions, &menu.rotate, Action::Rotate);
            self.entry(ui, actions, &menu.flip, Action::Flip);
            self.arrange_menu(ui, actions);
            self.group_entries(ui, actions);
            let has_lines = selection.iter().any(|id| !is_part(id));
            self.alike_menu(ui, actions, has_symbols, has_lines);
            let is_block = |id: &Id| editor.page().blocks.contains_key(id);
            if has_symbols || selection.iter().any(is_block) {
                self.entry(ui, actions, &texts.leads.title, Action::LeadOut);
            }
            let (sheets, shown) = self.sheets();
            if sheets.len() > 1 {
                ui.menu_button(&texts.sheet.move_to, |ui| {
                    for sheet in sheets.iter().filter(|sheet| sheet.id != shown) {
                        let action = Action::MoveToSheet(sheet.id);
                        self.entry(ui, actions, sheet.title(), action);
                    }
                });
            }
            ui.separator();
            self.entry(ui, actions, &menu.cut, Action::Cut);
            self.entry(ui, actions, &menu.copy, Action::Copy);
        }
        self.entry(ui, actions, &menu.paste, Action::Paste);
        if !selection.is_empty() {
            self.entry(ui, actions, &menu.duplicate, Action::Duplicate);
            self.entry(ui, actions, &menu.delete, Action::Delete);
        }
        ui.separator();
        let highlight = &texts.net.highlight;
        self.entry(ui, actions, highlight, Action::Highlight);
        self.entry(ui, actions, &texts.net.ask_class, Action::AskClass(None));
        self.general_menu(ui, actions, selection.is_empty());
    }

    fn board_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let (Some(editor), Some(document)) = (self.board_editor(), &self.document) else {
            return;
        };
        let (menu, texts) = (&self.texts.menu, &self.texts);
        let parts = &document.editor.project().board.parts;
        let selection = editor.selection();
        let is_part = |item: &BoardItem| item.id().is_some_and(|id| parts.contains_key(&id));
        let has_parts = selection.iter().any(is_part);
        if let Some(name) = self.selected_footprint() {
            let edit = &menu.edit_footprint;
            self.entry(ui, actions, edit, Action::EditFootprint(name));
            ui.separator();
        }
        self.twins_menu(ui, actions);
        if !selection.is_empty() {
            self.entry(ui, actions, &menu.rotate, Action::Rotate);
            self.entry(ui, actions, &menu.flip, Action::Flip);
            self.arrange_menu(ui, actions);
            self.repeat_entry(ui, actions);
            self.group_entries(ui, actions);
            if has_parts {
                self.fan_entries(ui, actions);
                self.entry(ui, actions, &texts.board.lock, Action::Lock);
            }
            let has_lines = selection.iter().any(|item| !is_part(item));
            self.alike_menu(ui, actions, has_parts, has_lines);
            ui.separator();
            self.entry(ui, actions, &menu.cut, Action::Cut);
            self.entry(ui, actions, &menu.copy, Action::Copy);
        }
        self.entry(ui, actions, &menu.paste, Action::Paste);
        if !selection.is_empty() {
            self.entry(ui, actions, &menu.duplicate, Action::Duplicate);
            self.entry(ui, actions, &menu.delete, Action::Delete);
        }
        ui.separator();
        let highlight = &texts.net.highlight;
        self.entry(ui, actions, highlight, Action::Highlight);
        self.entry(ui, actions, &texts.net.ask_class, Action::AskClass(None));
        self.general_menu(ui, actions, selection.is_empty());
    }

    fn page_menu(&self, ui: &mut egui::Ui, page: &Page, actions: &mut Vec<Action>) {
        let menu = &self.texts.menu;
        let is_nothing = page.selected_count() == 0;
        if !is_nothing {
            self.entry(ui, actions, &menu.rotate, Action::Rotate);
            self.entry(ui, actions, &menu.flip, Action::Flip);
            self.arrange_menu(ui, actions);
            self.repeat_entry(ui, actions);
            self.move_to_unit_menu(ui, actions);
            ui.separator();
            self.entry(ui, actions, &menu.duplicate, Action::Duplicate);
            self.entry(ui, actions, &menu.delete, Action::Delete);
        }
        self.general_menu(ui, actions, is_nothing);
    }

    /// What can be done wherever the pointer is.
    fn general_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>, is_nothing: bool) {
        if is_nothing {
            let menu = &self.texts.menu;
            self.entry(ui, actions, &menu.select_all, Action::SelectAll);
            self.entry(ui, actions, &menu.zoom_to_fit, Action::ZoomToFit);
            let measure = &self.texts.ruler.measure;
            self.entry(ui, actions, measure, Action::Measure);
        }
    }

    /// The ways to select everything that is alike.
    fn alike_menu(
        &self,
        ui: &mut egui::Ui,
        actions: &mut Vec<Action>,
        has_parts: bool,
        has_lines: bool,
    ) {
        let texts = &self.texts.alike;
        ui.menu_button(&texts.title, |ui| {
            for how in Alike::ALL {
                let (name, is_possible) = match how {
                    Alike::Value => (&texts.value, has_parts),
                    Alike::Footprint => (&texts.footprint, has_parts),
                    Alike::Net => (&texts.net, has_lines),
                };
                ui.add_enabled_ui(is_possible, |ui| {
                    self.entry(ui, actions, name, Action::SelectAlike(how));
                });
            }
        });
    }

    /// The footprint of the only part of the board that is selected.
    fn selected_footprint(&self) -> Option<String> {
        let mut selected = self.board_editor()?.selection().iter();
        let (Some(BoardItem::Object(id)), None) = (selected.next(), selected.next()) else {
            return None;
        };
        let parts = &self.editor()?.project().board.parts;
        parts.get(id)?.footprint.clone()
    }

    /// Shows everything about a symbol in a window.
    pub(crate) fn show_details(&mut self, id: Id) {
        let Some(document) = &mut self.document else {
            return;
        };
        let editor = &mut document.editor;
        if let Some(details) = Details::of(editor, id, &self.texts) {
            editor.show([id]);
            self.here.dialog = Some(Dialog::Symbol(Box::new(details)));
        }
    }
}
