//! The values of the symbol that is drawn, and the list of its pins.

use std::sync::Arc;

use eframe::egui::{self, Button};
use nova_core::reference::natural_cmp;
use nova_core::{Pin, Shape};

use crate::app::{Action, NovaApp, Page};
use crate::details::type_name;
use crate::panels::numbered_list;

use super::SymbolPage;
use super::fields::rows_of;

impl NovaApp {
    /// The values of the selected shape, or of the symbol if none is.
    pub(crate) fn symbol_values(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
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
        let texts = Arc::clone(&self.texts);
        let Some(Page::Symbol(SymbolPage { editor, values, .. })) = &mut self.here.page else {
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
    pub(crate) fn pin_list(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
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
        let (title, none) = (&self.texts.details.pins, &self.texts.symbol.no_pins);
        numbered_list(ui, title, none, pins.len(), |ui, row| {
            let (index, pin) = pins[row];
            let kind = type_name(pin.kind, &self.texts.pin_types);
            let name = match &pin.name {
                Some(name) => format!("{}  {name}  {kind}", pin.number),
                None => format!("{}  {kind}", pin.number),
            };
            let selected = editor.selection().contains(&index);
            let line = Button::selectable(selected, name).truncate();
            if ui.add(line).clicked() {
                actions.push(Action::SelectShape(index));
            }
        });
    }
}
