//! The menus, buttons and panels around the sheet.

mod artwork;
mod blocks;
mod bom;
mod context;
mod dialogs;
mod form;
mod groups;
mod heading;
mod inspector;
mod leads;
mod library;
mod menu;
mod net_class;
mod page;
mod parts;
mod pieces;
mod problems;
mod repeat;
mod settings;
mod sheets;
mod start;
mod table;
mod target;
mod units;
mod variants;

pub(crate) use artwork::Bringing;
pub(crate) use blocks::{BlockAsked, NewBlock};
pub(crate) use bom::Billing;
pub(crate) use context::menu_point;
pub(crate) use form::{Reader, Rows, Values, choose_grid, pick, read_length};
pub(crate) use heading::Papering;
pub(crate) use inspector::{Edited, NetPins, arrow_button, text_field};
pub(crate) use leads::Leading;
pub(crate) use library::Supply;
pub(crate) use net_class::Classing;
pub(crate) use page::{ToolButton, numbered_list};
pub(crate) use parts::PartTable;
pub(crate) use pieces::Adding;
pub(crate) use problems::{ERROR, Problems, WARNING, color_of};
pub(crate) use repeat::{Offer, Repeat, Repeated, Wanted};
pub(crate) use settings::{Changed, Changing, Part};
pub(crate) use sheets::{Named, Naming};
pub(crate) use target::{Target, Targeted};
pub(crate) use variants::{Listed, Listing, call, is_fitted};

use std::sync::Arc;

use eframe::egui::{self, Button, Response};
use nova_core::{LabelKind, Sheet};
use nova_schematic::Tool;

use crate::app::{Action, NovaApp, Window};
use crate::keys::{Deed, SHEET_PENS};

impl NovaApp {
    pub(crate) fn panels(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui, actions));
        if self.here.plots.is_some() {
            return self.plot_panels(ui, actions);
        }
        if self.here.scene.is_some() {
            return self.scene_panels(ui, actions);
        }
        if self.is_simulating() {
            return self.simulation_panels(ui, actions);
        }
        if self.window == Window::Start || self.document.is_none() {
            return self.start_panels(ui, actions);
        }
        if self.window == Window::Board {
            // Another project can have come into the window.
            self.prepare_board();
            if let (Some(document), Some(page)) = (&self.document, &mut self.board) {
                page.follow(&document.editor);
            }
        }
        match (&self.here.page, self.window) {
            (Some(_), _) => return self.page_panels(ui, actions),
            (None, Window::Board) => return self.board_panels(ui, actions),
            (None, _) => {}
        }
        egui::Panel::top("actions").show(ui, |ui| self.actions(ui, actions));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        egui::Panel::bottom("sheets").show(ui, |ui| self.sheet_tabs(ui, actions));
        egui::Panel::left("tools")
            .default_size(104.0)
            .resizable(false)
            .show(ui, |ui| self.tools(ui, actions));
        egui::Panel::right("inspector")
            .default_size(260.0)
            .resizable(true)
            .show(ui, |ui| self.inspector(ui, actions));
        egui::CentralPanel::no_frame().show(ui, |ui| self.canvas(ui, actions));
    }

    /// How many things are selected of what is worked on.
    fn selected_count(&self) -> usize {
        match (&self.here.page, self.board_page()) {
            (Some(page), _) => page.selected_count(),
            (None, Some(board)) => board.editor().selection().len(),
            (None, None) => self.editor().map_or(0, |editor| editor.selection().len()),
        }
    }

    /// The button that takes the ruler in hand, in a column of tools.
    pub(crate) fn measure_button(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let button = Button::selectable(self.is_measuring(), &self.texts.ruler.measure);
        let keys = self.keys_of(ui.ctx(), &Action::Measure);
        if on_hover(ui.add(button), &keys).clicked() {
            actions.push(Action::Measure);
        }
    }

    /// The library symbol of the only part that is selected.
    fn selected_lib(&self) -> Option<String> {
        let editor = self.editor()?;
        let mut selected = editor.selection().iter();
        let (Some(only), None) = (selected.next(), selected.next()) else {
            return None;
        };
        editor.part(*only)?.lib.clone()
    }

    /// The names of the steps of what is being edited, in the order they were
    /// taken, and how many of them are in effect.
    fn steps(&self) -> (Vec<&str>, usize) {
        if let Some(page) = &self.here.page {
            page.steps()
        } else if let Some(editor) = self.editor() {
            let history = editor.history();
            let mut names: Vec<&str> = history.undo_names().collect();
            names.reverse();
            names.extend(history.redo_names());
            (names, history.position())
        } else {
            (Vec::new(), 0)
        }
    }

    /// Undo and redo, each with an arrow close to it, which opens the history.
    pub(crate) fn undo_buttons(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let texts = &self.texts.actions;
        let (steps, position) = self.steps();
        let (undo, redo) = (position > 0, position < steps.len());
        for (name, history, enabled, action) in [
            (&texts.undo, &texts.undo_history, undo, Action::Undo),
            (&texts.redo, &texts.redo_history, redo, Action::Redo),
        ] {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                let button = ui.add_enabled(enabled, Button::new(name));
                let keys = self.keys_of(ui.ctx(), &action);
                if on_hover(button, &keys).clicked() {
                    actions.push(action);
                }
                self.history_popup(ui, history, actions);
            });
        }
    }

    /// What the pointer does on the sheet, one button below the other.
    fn tools(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(tool) = self.editor().map(|editor| editor.tool()) else {
            return;
        };
        let label = |kind| Tool::Label {
            name: String::new(),
            kind,
        };
        let place = Tool::Place {
            lib: String::new(),
            turn: 0,
            flip: false,
        };
        let block = Tool::Block {
            name: String::new(),
            sheet: Sheet::new("", ""),
            from: None,
        };
        let texts = &self.texts.tools;
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            for (name, deed, choice) in [
                (&texts.select, Deed::Cancel, Tool::Select),
                (&texts.symbol, Deed::Symbol, place),
                (&texts.wire, Deed::Wire, Tool::Wire { from: None }),
                (&texts.label, Deed::Label, label(LabelKind::Signal)),
                (
                    &texts.global_label,
                    Deed::GlobalLabel,
                    label(LabelKind::Global),
                ),
                (&texts.power, Deed::Power, label(LabelKind::Power)),
                (&texts.ground, Deed::Ground, label(LabelKind::Ground)),
                (&texts.port, Deed::Port, label(LabelKind::Port)),
                (&texts.no_connect, Deed::NoConnect, Tool::NoConnect),
                (&texts.bus, Deed::Bus, Tool::Bus { from: None }),
                (&texts.block, Deed::Block, block),
                (&texts.highlight, Deed::Highlight, Tool::Highlight),
            ] {
                let is_present = !self.is_measuring() && is_same_tool(&choice, tool);
                let button = ui.selectable_label(is_present, name);
                let keys = self.settings.keys.text(ui.ctx(), deed);
                if on_hover(button, &keys).clicked() {
                    actions.push(match choice {
                        // Which symbol or sheet is asked first.
                        Tool::Place { .. } => Action::ChooseSymbol,
                        Tool::Block { .. } => Action::NewBlock,
                        choice => Action::Tool(choice),
                    });
                }
            }
            self.measure_button(ui, actions);
            ui.separator();
            for (deed, kind) in SHEET_PENS {
                let is_present = matches!(tool, Tool::Draw(pen) if pen.kind() == kind);
                let is_present = is_present && !self.is_measuring();
                let button = ui.selectable_label(is_present, self.texts.shapes.of(kind));
                let keys = self.settings.keys.text(ui.ctx(), deed);
                if on_hover(button, &keys).clicked() {
                    actions.push(Action::Draw(kind));
                }
            }
        });
    }

    /// What can be done with the design and the selection.
    fn actions(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let texts = Arc::clone(&self.texts);
        let texts = &texts.actions;
        let tool = editor.tool().clone();
        ui.horizontal_wrapped(|ui| {
            self.board_button(ui, actions);
            ui.separator();
            self.undo_buttons(ui, actions);
            for (name, action) in [
                (&texts.rotate, Action::Rotate),
                (&texts.flip, Action::Flip),
                (&texts.number, Action::Annotate),
                (&texts.check, Action::Check),
                (&texts.fit, Action::ZoomToFit),
            ] {
                self.action_button(ui, actions, name, action);
            }
            self.choose_variant(ui, actions);
            if let Tool::Label { name, kind } = &tool {
                ui.separator();
                let title = ui.label(&texts.net_name);
                let mut text = name.clone();
                let field = ui
                    .add(egui::TextEdit::singleline(&mut text).desired_width(100.0))
                    .labelled_by(title.id);
                if std::mem::take(&mut self.focus_label) {
                    field.request_focus();
                }
                if field.changed() {
                    if matches!(
                        kind,
                        LabelKind::Signal | LabelKind::Global | LabelKind::Port
                    ) {
                        self.label_name.clone_from(&text);
                    }
                    let tool = Tool::Label {
                        name: text,
                        kind: *kind,
                    };
                    if let Some(editor) = self.editor_mut() {
                        editor.set_tool(tool);
                    }
                }
            }
        });
    }

    pub(crate) fn status(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some(cursor) = self.here.cursor {
                let millimeters = |value: i64| value as f64 / 1e6;
                ui.monospace(format!(
                    "x {:8.2} mm  y {:8.2} mm",
                    millimeters(cursor.x),
                    millimeters(cursor.y)
                ));
                ui.separator();
            }
            let measured = self
                .here
                .ruler
                .as_ref()
                .and_then(|ruler| ruler.result(&self.texts));
            ui.label(measured.as_ref().unwrap_or(&self.here.message));
        });
    }
}

/// Whether two tools are the same, whatever they are used for.
fn is_same_tool(a: &Tool, b: &Tool) -> bool {
    match (a, b) {
        (Tool::Label { kind: a, .. }, Tool::Label { kind: b, .. }) => a == b,
        // The units of a part follow its first one.
        (Tool::Place { .. }, Tool::Unit { .. }) => true,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

impl NovaApp {
    /// A button of the row above a drawing, with the keys that do the same.
    pub(crate) fn action_button(
        &self,
        ui: &mut egui::Ui,
        actions: &mut Vec<Action>,
        name: &str,
        action: Action,
    ) {
        let button = ui.button(name);
        if on_hover(button, &self.keys_of(ui.ctx(), &action)).clicked() {
            actions.push(action);
        }
    }

    /// One line of a menu, with the keys that do the same.
    fn entry(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>, name: &str, action: Action) {
        let mut button = Button::new(name);
        let keys = self.keys_of(ui.ctx(), &action);
        if !keys.is_empty() {
            button = button.shortcut_text(keys);
        }
        if ui.add(button).clicked() {
            actions.push(action);
        }
    }

    /// The keys that ask for an action, as they are shown. Empty if there are
    /// none.
    fn keys_of(&self, ctx: &egui::Context, action: &Action) -> String {
        let deed = Deed::of(action);
        deed.map_or(String::new(), |deed| self.settings.keys.text(ctx, deed))
    }
}

/// Shows keys while the pointer is on something, if there are any.
pub(crate) fn on_hover(response: Response, keys: &str) -> Response {
    match keys {
        "" => response,
        keys => response.on_hover_text(keys),
    }
}
