//! The buttons and panels around the symbol or the footprint that is drawn in
//! the place of the sheet.

use eframe::egui::{self, ScrollArea};

use super::{choose_grid, on_hover};
use crate::app::{Action, NovaApp, Page};
use crate::keys::Deed;

/// A tool in the column on the left.
pub(crate) struct ToolButton<'t> {
    /// What its key is listed under.
    pub deed: Deed,
    pub name: &'t str,
    /// Whether it is in hand.
    pub is_present: bool,
    /// What takes it.
    pub action: Action,
}

impl NovaApp {
    pub(super) fn page_panels(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::Panel::top("actions").show(ui, |ui| self.page_actions(ui, actions));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        egui::Panel::left("tools")
            .default_size(104.0)
            .resizable(false)
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                    for tool in self.page_tools() {
                        let is_present = tool.is_present && !self.is_measuring();
                        let button = ui.selectable_label(is_present, tool.name);
                        let keys = self.settings.keys.text(ui.ctx(), tool.deed);
                        if on_hover(button, &keys).clicked() {
                            actions.push(tool.action);
                        }
                    }
                    self.measure_button(ui, actions);
                });
            });
        let is_symbol = matches!(self.here.page, Some(Page::Symbol(_)));
        egui::Panel::right("inspector")
            .default_size(280.0)
            .resizable(true)
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    if is_symbol {
                        self.symbol_values(ui, actions);
                        self.drawn_units(ui, actions);
                        ui.separator();
                        self.pin_list(ui, actions);
                    } else {
                        self.footprint_values(ui);
                        ui.separator();
                        self.pad_list(ui, actions);
                    }
                    self.history_list(ui, actions);
                });
            });
        egui::CentralPanel::no_frame().show(ui, |ui| match is_symbol {
            true => self.symbol_canvas(ui, actions),
            false => self.footprint_canvas(ui, actions),
        });
    }

    /// The tools of what is drawn, in the order they are listed.
    pub(crate) fn page_tools(&self) -> Vec<ToolButton<'_>> {
        match &self.here.page {
            None => Vec::new(),
            Some(Page::Symbol(page)) => page.tools(&self.texts),
            Some(Page::Footprint(page)) => page.tools(&self.texts),
        }
    }

    fn page_actions(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(page) = &self.here.page else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            self.undo_buttons(ui, actions);
            let (texts, buttons) = (&self.texts.actions, &self.texts.buttons);
            let repeat = format!("{}…", self.texts.repeat.title);
            let mut button = |ui: &mut egui::Ui, name: &str, action| {
                self.action_button(ui, actions, name, action);
            };
            button(ui, &texts.rotate, Action::Rotate);
            button(ui, &texts.flip, Action::Flip);
            button(ui, &texts.fit, Action::ZoomToFit);
            button(ui, &repeat, Action::Repeat);
            if let Page::Symbol(_) = page {
                button(ui, &self.texts.symbol.edit_pins, Action::EditPins);
            }
            ui.separator();
            button(ui, &buttons.save, Action::Save);
            button(ui, &buttons.save_as, Action::SaveAs);
            button(ui, &buttons.close, Action::ClosePage);
            ui.separator();
            if let Page::Footprint(page) = page {
                let title = &self.texts.footprint.grid;
                if let Some(grid) = choose_grid(ui, title, page.editor.grid()) {
                    actions.push(Action::SetGrid(grid));
                }
                ui.separator();
            }
            ui.strong(page.name());
        });
    }
}

/// A list of pins or pads that can be folded away. Only the lines in sight are
/// made.
pub(crate) fn numbered_list(
    ui: &mut egui::Ui,
    title: &str,
    none: &str,
    count: usize,
    mut line: impl FnMut(&mut egui::Ui, usize),
) {
    egui::CollapsingHeader::new(title.replace("{count}", &count.to_string()))
        .id_salt("numbered")
        .default_open(true)
        .show(ui, |ui| {
            if count == 0 {
                ui.weak(none);
            }
            ScrollArea::vertical()
                .id_salt("numbered-lines")
                .max_height(240.0)
                .show_rows(ui, 18.0, count, |ui, rows| {
                    rows.for_each(|row| line(ui, row));
                });
        });
}
