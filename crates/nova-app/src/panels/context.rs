//! The menus that the second button of the mouse opens on a drawing.

use eframe::egui;
use nova_core::{Alike, Id, Point};
use nova_layout::BoardItem;

use super::entry;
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
            self.menu_at = opened_at;
        }
        let before = actions.len();
        response.context_menu(|ui| match &self.page {
            Some(page) => self.page_menu(ui, page, actions),
            None if self.board_page().is_some() => self.board_menu(ui, actions),
            None => self.sheet_menu(ui, actions),
        });
        if actions.len() > before {
            // What is done where the pointer is means where it was.
            self.cursor = self.menu_at;
        }
    }

    fn sheet_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let (menu, texts) = (&self.texts.menu, &self.texts);
        let symbols = &editor.project().schematic.symbols;
        let selection = editor.selection();
        let has_symbols = selection.iter().any(|id| symbols.contains_key(id));
        let mut only = selection.iter();
        if let (Some(id), None) = (only.next(), only.next())
            && let Some(symbol) = symbols.get(id)
        {
            let details = &texts.details.ask;
            entry(ui, actions, details, "", Action::Details(*id));
            if let Some(lib) = &symbol.lib {
                let action = Action::EditSymbol(lib.clone());
                entry(ui, actions, &menu.edit_symbol, "", action);
            }
        }
        if has_symbols {
            let pick = &texts.footprint.pick;
            entry(ui, actions, pick, "", Action::PickFootprint);
            ui.separator();
        }
        if !selection.is_empty() {
            entry(ui, actions, &menu.rotate, "R", Action::Rotate);
            entry(ui, actions, &menu.flip, "F", Action::Flip);
            self.arrange_menu(ui, actions);
            let has_lines = selection.iter().any(|id| !symbols.contains_key(id));
            self.alike_menu(ui, actions, has_symbols, has_lines);
            ui.separator();
            entry(ui, actions, &menu.cut, "Ctrl+X", Action::Cut);
            entry(ui, actions, &menu.copy, "Ctrl+C", Action::Copy);
        }
        entry(ui, actions, &menu.paste, "Ctrl+V", Action::Paste);
        if !selection.is_empty() {
            entry(ui, actions, &menu.duplicate, "Ctrl+D", Action::Duplicate);
            entry(ui, actions, &menu.delete, "Del", Action::Delete);
        }
        ui.separator();
        let highlight = &texts.net.highlight;
        entry(ui, actions, highlight, "`", Action::Highlight);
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
            entry(ui, actions, edit, "", Action::EditFootprint(name));
            ui.separator();
        }
        if !selection.is_empty() {
            entry(ui, actions, &menu.rotate, "R", Action::Rotate);
            entry(ui, actions, &menu.flip, "F", Action::Flip);
            self.arrange_menu(ui, actions);
            if has_parts {
                entry(ui, actions, &texts.board.lock, "K", Action::Lock);
            }
            let has_lines = selection.iter().any(|item| !is_part(item));
            self.alike_menu(ui, actions, has_parts, has_lines);
            ui.separator();
            entry(ui, actions, &menu.delete, "Del", Action::Delete);
            ui.separator();
        }
        let highlight = &texts.net.highlight;
        entry(ui, actions, highlight, "`", Action::Highlight);
        self.general_menu(ui, actions, selection.is_empty());
    }

    fn page_menu(&self, ui: &mut egui::Ui, page: &Page, actions: &mut Vec<Action>) {
        let (menu, texts) = (&self.texts.menu, &self.texts);
        let is_nothing = page.selected_count() == 0;
        if !is_nothing {
            entry(ui, actions, &menu.rotate, "R", Action::Rotate);
            entry(ui, actions, &menu.flip, "F", Action::Flip);
            self.arrange_menu(ui, actions);
            let repeat = format!("{}…", texts.repeat.title);
            entry(ui, actions, &repeat, "", Action::Repeat);
            ui.separator();
            entry(ui, actions, &menu.duplicate, "Ctrl+D", Action::Duplicate);
            entry(ui, actions, &menu.delete, "Del", Action::Delete);
        }
        self.general_menu(ui, actions, is_nothing);
    }

    /// What can be done wherever the pointer is.
    fn general_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>, is_nothing: bool) {
        if is_nothing {
            let menu = &self.texts.menu;
            entry(ui, actions, &menu.select_all, "Ctrl+A", Action::SelectAll);
            entry(ui, actions, &menu.zoom_to_fit, "Home", Action::ZoomToFit);
            let measure = &self.texts.ruler.measure;
            entry(ui, actions, measure, "M", Action::Measure);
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
                    entry(ui, actions, name, "", Action::SelectAlike(how));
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
        if let Some(details) = Details::of(editor.project(), id, &self.texts) {
            editor.select([id]);
            self.dialog = Some(Dialog::Symbol(Box::new(details)));
        }
    }
}
