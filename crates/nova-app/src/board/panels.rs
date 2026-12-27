//! The buttons and panels around the board.

use std::sync::Arc;

use eframe::egui::{self, Button, Role, ScrollArea, Sense, Vec2, WidgetInfo};
use nova_core::Side;
use nova_layout::{BoardItem, Film};

use super::fields::{layer_name, rows_of, title};
use crate::app::{Action, NovaApp};
use crate::language::BoardTexts;
use crate::panels::choose_grid;

impl NovaApp {
    pub(crate) fn board_panels(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::Panel::top("actions").show(ui, |ui| self.board_actions(ui, actions));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        egui::Panel::left("tools")
            .default_size(104.0)
            .resizable(false)
            .show(ui, |ui| self.board_tools(ui, actions));
        egui::Panel::right("inspector")
            .default_size(260.0)
            .resizable(true)
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    self.board_values(ui);
                    self.counting_rules(ui);
                    ui.separator();
                    self.fault_list(ui, actions);
                    self.length_list(ui);
                    ui.heading(&self.texts.board.layers);
                    self.layer_list(ui, actions);
                    ui.separator();
                    self.pick_boxes(ui);
                    self.history_list(ui, actions);
                });
            });
        egui::CentralPanel::no_frame().show(ui, |ui| self.board_canvas(ui, actions));
    }

    /// The values of what is selected.
    fn board_values(&mut self, ui: &mut egui::Ui) {
        let texts = Arc::clone(&self.texts);
        let Some(page) = self.board_page() else {
            return;
        };
        let mut selected = page.editor.selection().iter().copied();
        let (item, more) = (selected.next(), selected.next().is_some());
        let group = || Some(BoardItem::Object(page.editor.group()?.0));
        let item = item.filter(|_| !more).or_else(group);
        if !page.values.is_of(item) {
            self.commit_board();
        }
        let (Some(document), Some(page)) = (&self.document, &mut self.board) else {
            return;
        };
        let project = document.editor.project();
        let Some(item) = item else {
            ui.heading(&texts.properties.title);
            let count = page.editor.selection().len().to_string();
            ui.weak(match more {
                true => texts.board.many.replace("{count}", &count),
                false => texts.properties.nothing.clone(),
            });
            return;
        };
        ui.heading(title(project, item, &texts));
        let variant = document.editor.variant();
        let read = || rows_of(project, item, variant, &texts);
        if (page.values).show(ui, page.editor.revision(), Some(item), read) {
            self.commit_board();
        }
    }

    fn board_actions(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.board_editor() else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            self.board_button(ui, actions);
            ui.separator();
            self.undo_buttons(ui, actions);
            let update = &self.texts.update.ask;
            self.action_button(ui, actions, update, Action::UpdateBoard);
            let set_up = &self.texts.setup.ask;
            self.action_button(ui, actions, set_up, Action::SetUpBoard);
            ui.separator();
            let texts = &self.texts.actions;
            for (name, action) in [
                (&texts.rotate, Action::Rotate),
                (&texts.flip, Action::Flip),
                (&texts.check, Action::Check),
                (&texts.fit, Action::ZoomToFit),
            ] {
                self.action_button(ui, actions, name, action);
            }
            ui.separator();
            if let Some(grid) = choose_grid(ui, &self.texts.footprint.grid, editor.grid()) {
                actions.push(Action::SetGrid(grid));
            }
            self.choose_width(ui, actions);
            self.choose_variant(ui, actions);
        });
    }

    /// What goes from the sheet to the board and back.
    pub(crate) fn board_button(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        self.action_button(ui, actions, self.other_side(), Action::ToggleBoard);
    }

    /// What going from the sheet to the board and back is called.
    pub(crate) fn other_side(&self) -> &str {
        match self.board_page() {
            Some(_) => &self.texts.board.show_schematic,
            None => &self.texts.board.show_board,
        }
    }

    /// Every layer with its color and whether it is shown. A click on one of
    /// copper works on it.
    fn layer_list(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.board_editor() else {
            return;
        };
        let texts = &self.texts.board;
        let open = editor.scene().air.len().to_string();
        let films = (editor.layers().iter().map(|layer| Film::Copper(*layer))).chain([
            Film::Thru,
            Film::Drill,
            Film::Ink(Side::Top),
            Film::Ink(Side::Bottom),
            Film::Courtyard(Side::Top),
            Film::Courtyard(Side::Bottom),
            Film::Edge,
            Film::Note,
            Film::Air,
        ]);
        for film in films {
            let name = match film {
                Film::Air => texts.air.replace("{count}", &open),
                film => film_name(film, texts),
            };
            ui.horizontal(|ui| {
                let mut is_shown = editor.is_shown(film);
                let shown = ui.checkbox(&mut is_shown, "");
                let title = texts.shown.replace("{name}", &name);
                shown.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, is_shown, &title));
                if shown.changed() {
                    actions.push(Action::ShowFilm(film, is_shown));
                }
                let (patch, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                let color = match film {
                    // Holes are as dark as what is around the board.
                    Film::Drill => egui::Color32::BLACK,
                    film => self.settings.colors.mark(film, false),
                };
                ui.painter().rect_filled(patch, 2.0, color);
                match film {
                    Film::Copper(layer) => {
                        let line = Button::selectable(layer == editor.layer(), name);
                        if ui.add(line).clicked() {
                            actions.push(Action::WorkOn(layer));
                        }
                    }
                    _ => {
                        ui.label(name);
                    }
                }
            });
        }
    }
}

/// What is on a film.
pub(crate) fn film_name(film: Film, texts: &BoardTexts) -> String {
    match film {
        Film::Copper(layer) => layer_name(layer, texts),
        Film::Drill => texts.drill.clone(),
        Film::Ink(Side::Top) => texts.ink_top.clone(),
        Film::Ink(Side::Bottom) => texts.ink_bottom.clone(),
        Film::Courtyard(Side::Top) => texts.courtyard_top.clone(),
        Film::Courtyard(Side::Bottom) => texts.courtyard_bottom.clone(),
        Film::Edge => texts.edge.clone(),
        Film::Note => texts.note.clone(),
        _ => texts.thru.clone(),
    }
}
