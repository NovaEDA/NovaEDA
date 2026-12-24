//! The buttons and panels around the footprint that is being drawn.

use std::rc::Rc;

use eframe::egui::{self, Button, ComboBox, Key, Modifiers, ScrollArea};
use nova_core::reference::natural_cmp;
use nova_core::units::format_mm;
use nova_core::{InkShape, Land};
use nova_layout::{Piece, PieceId};

use crate::app::{Action, NovaApp, Page};
use crate::panels::shortcut_text;

use super::fields::{kind_name, rows_of};
use super::{FootprintPage, TOOLS, ToolKind};

/// The grids there are to choose from, in nanometers.
const GRIDS: [i64; 10] = [
    2_540_000, 1_270_000, 1_000_000, 500_000, 250_000, 100_000, 50_000, 25_000, 10_000, 1_000,
];

impl NovaApp {
    pub(crate) fn footprint_panels(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::Panel::top("actions").show(ui, |ui| self.footprint_actions(ui, actions));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        egui::Panel::left("tools")
            .default_size(104.0)
            .resizable(false)
            .show(ui, |ui| self.footprint_tools(ui, actions));
        egui::Panel::right("inspector")
            .default_size(280.0)
            .resizable(true)
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    self.footprint_values(ui);
                    ui.separator();
                    self.pad_list(ui, actions);
                    self.history_list(ui, actions);
                });
            });
        egui::CentralPanel::no_frame().show(ui, |ui| self.footprint_canvas(ui));
    }

    /// The keys that only a footprint has.
    pub(crate) fn footprint_keys(&self) -> Vec<(Modifiers, Key, Action)> {
        let Some(editor) = self.footprint_editor() else {
            return Vec::new();
        };
        let tools = TOOLS.iter().filter_map(|(key, kind)| {
            // Escape does more than to put the tool away.
            let key = Key::from_name(key).filter(|key| *key != Key::Escape)?;
            let tool = Action::FootprintTool(kind.tool(editor));
            Some((Modifiers::NONE, key, tool))
        });
        let duplicate = (Modifiers::COMMAND, Key::D, Action::Duplicate);
        [duplicate].into_iter().chain(tools).collect()
    }

    fn footprint_tools(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.footprint_editor() else {
            return;
        };
        let present = ToolKind::of(editor.tool());
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            for (key, kind) in TOOLS {
                let button = ui.selectable_label(kind == present, kind.name(&self.texts));
                if button.on_hover_text(key).clicked() {
                    actions.push(Action::FootprintTool(kind.tool(editor)));
                }
            }
        });
    }

    fn footprint_actions(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.footprint_editor() else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            self.undo_buttons(ui, actions);
            let (texts, buttons) = (&self.texts.actions, &self.texts.buttons);
            let repeat = format!("{}…", self.texts.footprint.repeat);
            let mut button = |ui: &mut egui::Ui, name: &str, key: &str, action| {
                let mut button = ui.button(name);
                if !key.is_empty() {
                    button = button.on_hover_text(shortcut_text(ui.ctx(), key));
                }
                if button.clicked() {
                    actions.push(action);
                }
            };
            button(ui, &texts.rotate, "R", Action::Rotate);
            button(ui, &texts.flip, "F", Action::Flip);
            button(ui, &texts.fit, "Home", Action::ZoomToFit);
            button(ui, &repeat, "", Action::Repeat);
            ui.separator();
            button(ui, &buttons.save, "Ctrl+S", Action::Save);
            button(ui, &buttons.save_as, "", Action::SaveAs);
            button(ui, &buttons.close, "", Action::ClosePage);
            ui.separator();
            if let Some(grid) = choose_grid(ui, &self.texts.footprint.grid, editor.grid()) {
                actions.push(Action::SetGrid(grid));
            }
            ui.separator();
            ui.strong(&editor.footprint().name);
        });
    }

    /// The values of the selected piece, or of the footprint if none is.
    fn footprint_values(&mut self, ui: &mut egui::Ui) {
        let Some(page) = self.footprint_page() else {
            return;
        };
        let mut selected = page.editor.selection().iter().copied();
        let (id, more) = (selected.next(), selected.next().is_some());
        if more {
            self.commit_page();
            let count = (self.footprint_editor()).map_or(0, |editor| editor.selection().len());
            let many = &self.texts.footprint.many;
            ui.heading(&self.texts.properties.title);
            ui.weak(many.replace("{count}", &count.to_string()));
            return;
        }
        if !page.values.is_of(id) {
            self.commit_page();
        }
        let texts = Rc::clone(&self.texts);
        let Some(Page::Footprint(FootprintPage { editor, values, .. })) = &mut self.page else {
            return;
        };
        let (words, shapes) = (&texts.footprint, &texts.shapes);
        ui.heading(match id.and_then(|id| editor.piece(id)) {
            None => &words.properties,
            Some(Piece::Land(_)) => &words.pad,
            Some(Piece::Hole(_)) => &words.hole,
            Some(Piece::Keepout(_)) => &words.courtyard,
            Some(Piece::Ink(ink)) => match ink.shape {
                InkShape::Line { .. } => &shapes.line,
                InkShape::Arc { .. } => &shapes.arc,
                InkShape::Circle { .. } => &shapes.circle,
                InkShape::Polygon { .. } => &shapes.polygon,
                InkShape::Text(_) => &shapes.text,
            },
        });
        let read = || rows_of(editor, id, &texts);
        if values.show(ui, editor.revision(), id, read) {
            self.commit_page();
        }
    }

    /// Every pad by its number. A click on one selects it.
    fn pad_list(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.footprint_editor() else {
            return;
        };
        let mut pads: Vec<(usize, &Land)> = editor.footprint().lands.iter().enumerate().collect();
        pads.sort_by(|(_, a), (_, b)| natural_cmp(&a.number, &b.number));
        let title = &self.texts.footprint.pads;
        let title = title.replace("{count}", &pads.len().to_string());
        egui::CollapsingHeader::new(title)
            .id_salt("pads")
            .default_open(true)
            .show(ui, |ui| {
                if pads.is_empty() {
                    ui.weak(&self.texts.footprint.no_pads);
                }
                ScrollArea::vertical()
                    .id_salt("pad-list")
                    .max_height(240.0)
                    .show_rows(ui, 18.0, pads.len(), |ui, rows| {
                        for (index, land) in &pads[rows] {
                            let id = PieceId::Land(*index);
                            let kind = kind_name(land.kind, &self.texts);
                            let name = format!("{}  {kind}", land.number);
                            let selected = editor.selection().contains(&id);
                            let line = Button::selectable(selected, name).truncate();
                            if ui.add(line).clicked() {
                                actions.push(Action::SelectPiece(id));
                            }
                        }
                    });
            });
    }
}

/// A list of grids. Returns the one that was chosen.
fn choose_grid(ui: &mut egui::Ui, title: &str, present: i64) -> Option<i64> {
    // With a space before the unit, for reading.
    let name = |grid: i64| format_mm(grid).replace("mm", " mm");
    let title = ui.label(title).id;
    let mut chosen = None;
    ComboBox::from_id_salt("grid")
        .width(76.0)
        .selected_text(name(present))
        .show_ui(ui, |ui| {
            for grid in GRIDS {
                if ui.selectable_label(grid == present, name(grid)).clicked() {
                    chosen = Some(grid);
                }
            }
        })
        .response
        .labelled_by(title);
    chosen
}
