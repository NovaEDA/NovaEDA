//! The units of a part that is placed in pieces, and those of a symbol that is
//! drawn.

use eframe::egui::{self, Button};
use nova_core::Id;
use nova_core::reference::unit_reference;

use crate::app::{Action, NovaApp, Page};

impl NovaApp {
    /// Lists the units of a part. A click on one goes to it, or places it if it
    /// is on no sheet.
    pub(super) fn unit_list(&self, ui: &mut egui::Ui, id: Id, actions: &mut Vec<Action>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let units = editor.units_of(id);
        let (Some(part), false) = (editor.part(id), units.is_empty()) else {
            return;
        };
        let texts = &self.texts.units;
        ui.separator();
        ui.label(&texts.title);
        ui.horizontal_wrapped(|ui| {
            for unit in &units {
                let Some(shown_by) = unit.shown_by else {
                    let place = texts.place.replace("{name}", &unit.name);
                    if ui.button(place).clicked()
                        && let Some(tool) = editor.unit_tool(id, &unit.name)
                    {
                        actions.push(Action::Tool(tool));
                    }
                    continue;
                };
                let name = unit_reference(&part.reference, Some(&unit.name));
                if ui.selectable_label(shown_by == id, name).clicked() {
                    actions.push(Action::Show(vec![shown_by]));
                }
            }
        });
    }

    /// The other units that a selected one can be.
    pub(super) fn unit_menu(&self, ui: &mut egui::Ui, id: Id, actions: &mut Vec<Action>) {
        let units = self.editor().map(|editor| editor.units_of(id));
        let units = units.unwrap_or_default();
        let others = units.iter().filter(|unit| unit.shown_by != Some(id));
        if units.len() < 2 {
            return;
        }
        ui.menu_button(&self.texts.units.change, |ui| {
            for unit in others {
                let action = Action::SetUnit(id, unit.name.clone());
                self.entry(ui, actions, &unit.name, action);
            }
        });
    }

    /// The units of the symbol that is drawn, of which one is chosen, and the
    /// buttons that make more of them.
    pub(super) fn drawn_units(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(Page::Symbol(page)) = &self.here.page else {
            return;
        };
        let (editor, texts) = (&page.editor, &self.texts.units);
        ui.separator();
        ui.label(&texts.title);
        let units = editor.units();
        if !units.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let names = units.iter().map(|unit| &unit.name);
                let names = (0..).map(Some).zip(names).chain([(None, &texts.all)]);
                for (unit, name) in names {
                    let line = Button::selectable(editor.unit() == unit, name);
                    if ui.add(line).clicked() {
                        actions.push(Action::ShowUnit(unit));
                    }
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            let mut button = |name: &str, action| {
                if ui.button(name).clicked() {
                    actions.push(action);
                }
            };
            button(&texts.add, Action::AddUnit(false));
            // There has to be something to copy.
            if !editor.shapes().is_empty() {
                button(&texts.copy, Action::AddUnit(true));
            }
            if let Some(unit) = editor.unit() {
                button(&texts.delete, Action::DeleteUnit(unit));
            }
        });
    }

    /// The other units that the selected shapes of a symbol can be moved to.
    pub(super) fn move_to_unit_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(Page::Symbol(page)) = &self.here.page else {
            return;
        };
        let (editor, texts) = (&page.editor, &self.texts.units);
        if editor.units().is_empty() {
            return;
        }
        ui.menu_button(&texts.move_to, |ui| {
            let names = editor.units().iter().map(|unit| &unit.name);
            let names = (0..).map(Some).zip(names).chain([(None, &texts.all)]);
            for (unit, name) in names.filter(|(unit, _)| *unit != editor.unit()) {
                self.entry(ui, actions, name, Action::MoveToUnit(unit));
            }
        });
    }

    /// Does what was asked for to the units of a part on the sheet. Returns
    /// `false` if it is about something else.
    pub(crate) fn perform_on_units(&mut self, action: &Action) -> bool {
        let Action::SetUnit(id, unit) = action else {
            return false;
        };
        self.commit_fields();
        self.edit(|editor| editor.set_unit(*id, unit));
        true
    }
}
