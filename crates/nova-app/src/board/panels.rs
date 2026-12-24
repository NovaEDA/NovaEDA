//! The buttons and panels around the board.

use std::rc::Rc;

use eframe::egui::{self, Button, Key, Modifiers, Role, ScrollArea, Sense, Vec2, WidgetInfo};
use nova_core::Side;
use nova_layout::Film;

use super::fields::{layer_name, rows_of, title};
use crate::app::{Action, NovaApp};
use crate::canvas::mark_color;
use crate::panels::{choose_grid, shortcut_text};

impl NovaApp {
    pub(crate) fn board_panels(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        if let (Some(document), Some(page)) = (&self.document, &mut self.board) {
            let editor = &document.editor;
            page.editor.follow(editor.project(), editor.revision());
        }
        egui::Panel::top("actions").show(ui, |ui| self.board_actions(ui, actions));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        egui::Panel::right("inspector")
            .default_size(260.0)
            .resizable(true)
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    self.board_values(ui);
                    ui.separator();
                    ui.heading(&self.texts.board.layers);
                    self.layer_list(ui, actions);
                    ui.separator();
                    self.history_list(ui, actions);
                });
            });
        egui::CentralPanel::no_frame().show(ui, |ui| self.board_canvas(ui));
    }

    /// The values of what is selected.
    fn board_values(&mut self, ui: &mut egui::Ui) {
        let texts = Rc::clone(&self.texts);
        let Some(page) = self.board_page() else {
            return;
        };
        let mut selected = page.editor.selection().iter().copied();
        let (item, more) = (selected.next(), selected.next().is_some());
        let item = item.filter(|_| !more);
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
        let read = || rows_of(project, item, &texts);
        if (page.values).show(ui, page.editor.revision(), Some(item), read) {
            self.commit_board();
        }
    }

    /// The keys that only a board has.
    pub(crate) fn board_keys(&self) -> Vec<(Modifiers, Key, Action)> {
        let Some(editor) = self.board_editor() else {
            return Vec::new();
        };
        let layers = editor.layers();
        let present = layers.iter().position(|layer| *layer == editor.layer());
        let present = present.unwrap_or_default();
        let next = (present + 1) % layers.len();
        let before = (present + layers.len() - 1) % layers.len();
        let keys = [
            (Key::PageUp, layers[0]),
            (Key::PageDown, layers[layers.len() - 1]),
            (Key::Plus, layers[next]),
            (Key::Minus, layers[before]),
        ];
        let keys = keys.map(|(key, layer)| (Modifiers::NONE, key, Action::WorkOn(layer)));
        keys.into()
    }

    fn board_actions(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.board_editor() else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            self.board_button(ui, actions);
            ui.separator();
            self.undo_buttons(ui, actions);
            let update = ui.button(&self.texts.update.ask).on_hover_text("F8");
            if update.clicked() {
                actions.push(Action::UpdateBoard);
            }
            ui.separator();
            let texts = &self.texts.actions;
            for (name, key, action) in [
                (&texts.rotate, "R", Action::Rotate),
                (&texts.flip, "F", Action::Flip),
                (&texts.fit, "Home", Action::ZoomToFit),
            ] {
                if ui.button(name).on_hover_text(key).clicked() {
                    actions.push(action);
                }
            }
            ui.separator();
            if let Some(grid) = choose_grid(ui, &self.texts.footprint.grid, editor.grid()) {
                actions.push(Action::SetGrid(grid));
            }
        });
    }

    /// What goes from the sheet to the board and back.
    pub(crate) fn board_button(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let key = shortcut_text(ui.ctx(), "Ctrl+B");
        if ui.button(self.other_side()).on_hover_text(key).clicked() {
            actions.push(Action::ToggleBoard);
        }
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
                Film::Copper(layer) => layer_name(layer, texts),
                Film::Drill => texts.drill.clone(),
                Film::Ink(Side::Top) => texts.ink_top.clone(),
                Film::Ink(Side::Bottom) => texts.ink_bottom.clone(),
                Film::Courtyard(Side::Top) => texts.courtyard_top.clone(),
                Film::Courtyard(Side::Bottom) => texts.courtyard_bottom.clone(),
                Film::Edge => texts.edge.clone(),
                Film::Note => texts.note.clone(),
                Film::Air => texts.air.replace("{count}", &open),
                _ => texts.thru.clone(),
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
                    film => mark_color(film, false),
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
