//! The buttons and panels around the symbol that is being drawn.

use std::rc::Rc;

use eframe::egui::{self, Button, Key, Modifiers, ScrollArea};
use nova_core::reference::natural_cmp;
use nova_core::{Pin, Shape};

use crate::app::{Action, NovaApp, Page};
use crate::details::type_name;
use crate::panels::action_button;

use super::fields::rows_of;
use super::{SymbolPage, TOOLS, ToolKind};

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
                    self.symbol_values(ui, actions);
                    ui.separator();
                    self.pin_list(ui, actions);
                    self.history_list(ui, actions);
                });
            });
        egui::CentralPanel::no_frame().show(ui, |ui| self.symbol_canvas(ui));
    }

    /// The keys that only a symbol has.
    pub(crate) fn symbol_keys(&self) -> Vec<(Modifiers, Key, Action)> {
        let Some(editor) = self.symbol_editor() else {
            return Vec::new();
        };
        let tools = TOOLS.iter().filter_map(|(key, kind)| {
            // Escape does more than to put the tool away.
            let key = Key::from_name(key).filter(|key| *key != Key::Escape)?;
            let tool = Action::SymbolTool(kind.tool(editor));
            Some((Modifiers::NONE, key, tool))
        });
        let duplicate = (Modifiers::COMMAND, Key::D, Action::Duplicate);
        [duplicate].into_iter().chain(tools).collect()
    }

    fn symbol_tools(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.symbol_editor() else {
            return;
        };
        let present = ToolKind::of(editor.tool());
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            for (key, kind) in TOOLS {
                let button = ui.selectable_label(kind == present, kind.name(&self.texts));
                if button.on_hover_text(key).clicked() {
                    actions.push(Action::SymbolTool(kind.tool(editor)));
                }
            }
        });
    }

    fn symbol_actions(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(page) = self.symbol_page() else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            self.undo_buttons(ui, actions);
            let (texts, edit_pins) = (&self.texts.actions, &self.texts.symbol.edit_pins);
            let repeat = format!("{}…", self.texts.repeat.title);
            let mut button = |ui: &mut egui::Ui, name: &str, key: &str, action| {
                action_button(ui, actions, name, key, action);
            };
            button(ui, &texts.rotate, "R", Action::Rotate);
            button(ui, &texts.flip, "F", Action::Flip);
            button(ui, &texts.fit, "Home", Action::ZoomToFit);
            button(ui, &repeat, "", Action::Repeat);
            button(ui, edit_pins, "", Action::EditPins);
            ui.separator();
            button(ui, &self.texts.buttons.save, "Ctrl+S", Action::Save);
            button(ui, &self.texts.buttons.save_as, "", Action::SaveAs);
            button(ui, &self.texts.buttons.close, "", Action::ClosePage);
            ui.separator();
            ui.strong(page.lib());
        });
    }

    /// The values of the selected shape, or of the symbol if none is.
    fn symbol_values(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let selection = self.symbol_editor().map(|editor| editor.selection());
        let selected: Vec<usize> = selection.into_iter().flatten().copied().take(2).collect();
        let shape = match selected[..] {
            [] => None,
            [shape] => Some(shape),
            _ => {
                self.commit_page();
                let count = self.symbol_editor().map_or(0, |e| e.selection().len());
                let many = &self.texts.symbol.many;
                ui.heading(&self.texts.properties.title);
                ui.weak(many.replace("{count}", &count.to_string()));
                return;
            }
        };
        if (self.symbol_page()).is_some_and(|page| !page.values.is_of(shape)) {
            self.commit_page();
        }
        let texts = Rc::clone(&self.texts);
        let Some(Page::Symbol(SymbolPage { editor, values, .. })) = &mut self.page else {
            return;
        };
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
        let read = || rows_of(editor, shape, &texts);
        if values.show(ui, editor.revision(), shape, read) {
            self.commit_page();
        }
        if shape.is_none() && ui.button(&texts.footprint.pick).clicked() {
            actions.push(Action::PickFootprint);
        }
        let is_shared = self.symbol_editor().is_some_and(|editor| {
            editor.symbol().shapes.is_empty() && !editor.inherited().shapes.is_empty()
        });
        if is_shared && shape.is_none() {
            ui.weak(&texts.symbol.shared);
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
