//! The buttons and panels around the symbol that is being drawn.

use std::rc::Rc;

use eframe::egui::{self, Button, ScrollArea};
use nova_core::reference::natural_cmp;
use nova_core::{Direction, Pin, Shape};
use nova_schematic::SymbolTool;

use crate::app::{Action, NovaApp};
use crate::details::type_name;
use crate::panels::shortcut_text;

use super::SymbolPage;

impl NovaApp {
    pub(crate) fn symbol_panels(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::Panel::top("actions").show(ui, |ui| self.symbol_actions(ui, actions));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        egui::Panel::left("tools")
            .default_size(104.0)
            .resizable(false)
            .show(ui, |ui| self.symbol_tools(ui, actions));
        egui::Panel::right("inspector")
            .default_size(280.0)
            .resizable(true)
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    self.symbol_values(ui);
                    ui.separator();
                    self.pin_list(ui, actions);
                    self.history_list(ui, actions);
                });
            });
        egui::CentralPanel::no_frame().show(ui, |ui| self.symbol_canvas(ui));
    }

    fn symbol_tools(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.symbol_editor() else {
            return;
        };
        let texts = &self.texts.symbol;
        let toward = Direction::Right;
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            for (name, key, tool) in [
                (&self.texts.tools.select, "Esc", SymbolTool::Select),
                (
                    &self.texts.shapes.line,
                    "L",
                    SymbolTool::Line { from: None },
                ),
                (
                    &self.texts.shapes.r#box,
                    "B",
                    SymbolTool::Box { from: None },
                ),
                (&texts.pin, "P", SymbolTool::Pin { toward }),
            ] {
                let same = std::mem::discriminant(&tool) == std::mem::discriminant(editor.tool());
                let button = ui.selectable_label(same, name).on_hover_text(key);
                if button.clicked() {
                    actions.push(Action::SymbolTool(tool));
                }
            }
        });
    }

    fn symbol_actions(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(page) = &self.symbol else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            self.undo_buttons(ui, actions);
            let (texts, symbol) = (&self.texts.actions, &self.texts.symbol);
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
            ui.separator();
            button(ui, &self.texts.buttons.save, "Ctrl+S", Action::Save);
            button(ui, &symbol.save_as_button, "", Action::SaveSymbolAs);
            button(ui, &self.texts.buttons.close, "", Action::CloseSymbol);
            ui.separator();
            ui.strong(page.lib());
        });
    }

    /// The values of the selected shape, or of the symbol if none is.
    fn symbol_values(&mut self, ui: &mut egui::Ui) {
        let selection = self.symbol_editor().map(|editor| editor.selection());
        let selected: Vec<usize> = selection.into_iter().flatten().copied().take(2).collect();
        let shape = match selected[..] {
            [] => None,
            [shape] => Some(shape),
            _ => {
                self.commit_symbol();
                let count = self.symbol_editor().map_or(0, |e| e.selection().len());
                let many = &self.texts.symbol.many;
                ui.heading(&self.texts.properties.title);
                ui.weak(many.replace("{count}", &count.to_string()));
                return;
            }
        };
        if (self.symbol.as_ref()).is_some_and(|page| !page.fields.is_of(shape)) {
            self.commit_symbol();
        }
        let texts = Rc::clone(&self.texts);
        let Some(SymbolPage { editor, fields, .. }) = &mut self.symbol else {
            return;
        };
        fields.follow(editor, shape, &texts);
        ui.heading(match shape.map(|at| &editor.shapes()[at]) {
            None => &texts.symbol.properties,
            Some(Shape::Pin(_)) => &texts.symbol.pin,
            Some(Shape::Box { .. }) => &texts.shapes.r#box,
            Some(Shape::Stroke { .. }) => &texts.shapes.line,
            Some(Shape::Arc { .. }) => &texts.shapes.arc,
            Some(Shape::Circle { .. }) => &texts.shapes.circle,
            Some(Shape::Polygon { .. }) => &texts.shapes.polygon,
            Some(Shape::Text(_)) => &texts.shapes.text,
        });
        let edited = fields.rows.show(ui, shape);
        fields.typed |= edited.typed;
        if edited.given_up {
            fields.forget();
        } else if edited.done {
            self.commit_symbol();
        }
        let is_shared = self.symbol_editor().is_some_and(|editor| {
            editor.symbol().shapes.is_empty() && !editor.inherited().shapes.is_empty()
        });
        if is_shared && shape.is_none() {
            ui.weak(&texts.symbol.shared);
        }
    }

    /// Puts what was typed in the panel into the symbol. Returns whether that
    /// was possible, and says why if it was not.
    pub(crate) fn commit_symbol(&mut self) -> bool {
        let Some(SymbolPage { editor, fields, .. }) = &mut self.symbol else {
            return true;
        };
        match fields.commit(editor, &self.texts) {
            Ok(()) => true,
            Err(error) => {
                self.message = error;
                false
            }
        }
    }

    /// Every pin by its number. A click on one selects it.
    fn pin_list(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.symbol_editor() else {
            return;
        };
        let mut pins: Vec<(usize, &Pin)> = (editor.shapes().iter().enumerate())
            .filter_map(|(index, shape)| match shape {
                Shape::Pin(pin) => Some((index, pin)),
                _ => None,
            })
            .collect();
        pins.sort_by(|(_, a), (_, b)| natural_cmp(&a.number, &b.number));
        let title = &self.texts.details.pins;
        let title = title.replace("{count}", &pins.len().to_string());
        egui::CollapsingHeader::new(title)
            .id_salt("symbol pins")
            .default_open(true)
            .show(ui, |ui| {
                if pins.is_empty() {
                    ui.weak(&self.texts.symbol.no_pins);
                }
                ScrollArea::vertical()
                    .id_salt("pin-list")
                    .max_height(240.0)
                    .show_rows(ui, 18.0, pins.len(), |ui, rows| {
                        for (index, pin) in &pins[rows] {
                            let kind = type_name(pin.kind, &self.texts.pin_types);
                            let name = match &pin.name {
                                Some(name) => format!("{}  {name}  {kind}", pin.number),
                                None => format!("{}  {kind}", pin.number),
                            };
                            let selected = editor.selection().contains(index);
                            let line = Button::selectable(selected, name).truncate();
                            if ui.add(line).clicked() {
                                actions.push(Action::SelectShape(*index));
                            }
                        }
                    });
            });
    }
}
