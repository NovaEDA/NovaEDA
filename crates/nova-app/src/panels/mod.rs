//! The menus, buttons and panels around the sheet.

mod dialogs;
mod inspector;

use std::rc::Rc;

use eframe::egui::{self, Button, Key, KeyboardShortcut, Modifiers};
use nova_core::LabelKind;
use nova_schematic::Tool;

use crate::app::{Action, Export, NovaApp};

impl NovaApp {
    pub(crate) fn panels(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui, actions));
        if self.document.is_none() {
            egui::CentralPanel::default().show(ui, |ui| self.welcome(ui, actions));
            return;
        }
        egui::Panel::top("actions").show(ui, |ui| self.actions(ui, actions));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        egui::Panel::left("tools")
            .default_size(104.0)
            .resizable(false)
            .show(ui, |ui| self.tools(ui, actions));
        egui::Panel::right("inspector")
            .default_size(260.0)
            .resizable(true)
            .show(ui, |ui| self.inspector(ui, actions));
        egui::CentralPanel::no_frame().show(ui, |ui| self.canvas(ui));
    }

    fn menu(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let open = self.document.is_some();
        let texts = &self.texts.menu;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(&texts.file, |ui| {
                entry(ui, actions, &texts.new, "Ctrl+N", Action::New);
                entry(ui, actions, &texts.open, "Ctrl+O", Action::Open);
                entry(ui, actions, &texts.import, "", Action::Import);
                ui.menu_button(&texts.recent, |ui| {
                    for path in self.recent.paths() {
                        if ui.button(path.display().to_string()).clicked() {
                            actions.push(Action::OpenPath(path.clone()));
                        }
                    }
                });
                if open {
                    ui.separator();
                    entry(ui, actions, &texts.save, "Ctrl+S", Action::Save);
                    let export = Action::Export;
                    entry(ui, actions, &texts.export_svg, "", export(Export::Svg));
                    entry(ui, actions, &texts.export_pdf, "", export(Export::Pdf));
                    entry(
                        ui,
                        actions,
                        &texts.export_netlist,
                        "",
                        export(Export::Netlist),
                    );
                    ui.separator();
                    entry(ui, actions, &texts.close, "", Action::CloseProject);
                }
                entry(ui, actions, &texts.quit, "Ctrl+Q", Action::Quit);
            });
            if !open {
                return;
            }
            let history = self.editor().map(|editor| editor.history());
            let undo = history.and_then(|history| history.undo_names().next());
            let redo = history.and_then(|history| history.redo_names().next());
            ui.menu_button(&texts.edit, |ui| {
                let undo = match undo {
                    Some(step) => &texts.undo_step.replace("{step}", step),
                    None => &texts.undo,
                };
                entry(ui, actions, undo, "Ctrl+Z", Action::Undo);
                let redo = match redo {
                    Some(step) => &texts.redo_step.replace("{step}", step),
                    None => &texts.redo,
                };
                entry(ui, actions, redo, "Ctrl+Shift+Z", Action::Redo);
                ui.separator();
                entry(ui, actions, &texts.cut, "Ctrl+X", Action::Cut);
                entry(ui, actions, &texts.copy, "Ctrl+C", Action::Copy);
                entry(ui, actions, &texts.paste, "Ctrl+V", Action::Paste);
                entry(ui, actions, &texts.duplicate, "Ctrl+D", Action::Duplicate);
                entry(ui, actions, &texts.delete, "Del", Action::Delete);
                entry(ui, actions, &texts.select_all, "Ctrl+A", Action::SelectAll);
                ui.separator();
                entry(ui, actions, &texts.rotate, "R", Action::Rotate);
                entry(ui, actions, &texts.flip, "F", Action::Flip);
            });
            ui.menu_button(&texts.view, |ui| {
                entry(ui, actions, &texts.zoom_in, "Ctrl++", Action::ZoomIn);
                entry(ui, actions, &texts.zoom_out, "Ctrl+-", Action::ZoomOut);
                entry(ui, actions, &texts.zoom_to_fit, "Home", Action::ZoomToFit);
            });
            ui.menu_button(&texts.design, |ui| {
                entry(ui, actions, &texts.number, "", Action::Annotate);
                entry(ui, actions, &texts.check, "", Action::Check);
            });
        });
    }

    fn welcome(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let texts = &self.texts.welcome;
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() / 4.0);
            ui.heading("Nova");
            ui.add_space(12.0);
            if ui.button(&texts.new).clicked() {
                actions.push(Action::New);
            }
            if ui.button(&texts.open).clicked() {
                actions.push(Action::Open);
            }
            if ui.button(&texts.import).clicked() {
                actions.push(Action::Import);
            }
            if !self.recent.paths().is_empty() {
                ui.add_space(24.0);
                ui.label(&texts.recent);
                for path in self.recent.paths() {
                    if ui.link(path.display().to_string()).clicked() {
                        actions.push(Action::OpenPath(path.clone()));
                    }
                }
            }
        });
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
        let texts = &self.texts.tools;
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            for (name, key, choice) in [
                (&texts.select, "Esc", Tool::Select),
                (&texts.symbol, "P", place),
                (&texts.wire, "W", Tool::Wire { from: None }),
                (&texts.label, "L", label(LabelKind::Signal)),
                (&texts.power, "", label(LabelKind::Power)),
                (&texts.ground, "", label(LabelKind::Ground)),
                (&texts.no_connect, "Q", Tool::NoConnect),
                (&texts.highlight, "`", Tool::Highlight),
            ] {
                let mut button = ui.selectable_label(is_same_tool(&choice, tool), name);
                if !key.is_empty() {
                    button = button.on_hover_text(key);
                }
                if button.clicked() {
                    actions.push(match choice {
                        // Which symbol is asked first.
                        Tool::Place { .. } => Action::ChooseSymbol,
                        choice => Action::Tool(choice),
                    });
                }
            }
        });
    }

    /// What can be done with the design and the selection.
    fn actions(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let texts = Rc::clone(&self.texts);
        let texts = &texts.actions;
        let tool = editor.tool().clone();
        let history = editor.history();
        let can = (
            history.undo_names().next().is_some(),
            history.redo_names().next().is_some(),
        );
        let mut steps = Vec::new();
        ui.horizontal_wrapped(|ui| {
            let mut button = |ui: &mut egui::Ui, name: &str, key: &str, enabled, action| {
                let mut button = ui.add_enabled(enabled, Button::new(name));
                if !key.is_empty() {
                    button = button.on_hover_text(shortcut_text(ui.ctx(), key));
                }
                if button.clicked() {
                    actions.push(action);
                }
            };
            // Each with an arrow close to it, which opens the history.
            for (name, history, key, enabled, action) in [
                (
                    &texts.undo,
                    &texts.undo_history,
                    "Ctrl+Z",
                    can.0,
                    Action::Undo,
                ),
                (
                    &texts.redo,
                    &texts.redo_history,
                    "Ctrl+Shift+Z",
                    can.1,
                    Action::Redo,
                ),
            ] {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    button(ui, name, key, enabled, action);
                    self.history_popup(ui, history, &mut steps);
                });
            }
            for (name, key, action) in [
                (&texts.rotate, "R", Action::Rotate),
                (&texts.flip, "F", Action::Flip),
                (&texts.number, "", Action::Annotate),
                (&texts.check, "", Action::Check),
                (&texts.fit, "Home", Action::ZoomToFit),
            ] {
                button(ui, name, key, true, action);
            }
            actions.append(&mut steps);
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
                    if *kind == LabelKind::Signal {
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

    fn status(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some(cursor) = self.cursor {
                let millimeters = |value: i64| value as f64 / 1e6;
                ui.monospace(format!(
                    "x {:8.2} mm  y {:8.2} mm",
                    millimeters(cursor.x),
                    millimeters(cursor.y)
                ));
                ui.separator();
            }
            ui.label(&self.message);
        });
    }
}

/// Whether two tools are the same, whatever they are used for.
fn is_same_tool(a: &Tool, b: &Tool) -> bool {
    match (a, b) {
        (Tool::Label { kind: a, .. }, Tool::Label { kind: b, .. }) => a == b,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

/// One line of a menu. The keys are shown as this system writes them.
fn entry(ui: &mut egui::Ui, actions: &mut Vec<Action>, name: &str, keys: &str, action: Action) {
    let mut button = Button::new(name);
    if !keys.is_empty() {
        button = button.shortcut_text(shortcut_text(ui.ctx(), keys));
    }
    if ui.add(button).clicked() {
        actions.push(action);
    }
}

/// `Ctrl+S` as `⌘S` on a Mac.
fn shortcut_text(ctx: &egui::Context, keys: &str) -> String {
    let Some(rest) = keys.strip_prefix("Ctrl+") else {
        return keys.to_string();
    };
    let (shift, key) = match rest.strip_prefix("Shift+") {
        Some(key) => (true, key),
        None => (false, rest),
    };
    let key = match key {
        "+" => Some(Key::Plus),
        "-" => Some(Key::Minus),
        other => Key::from_name(other),
    };
    let Some(key) = key else {
        return keys.to_string();
    };
    let modifiers = Modifiers {
        shift,
        ..Modifiers::COMMAND
    };
    ctx.format_shortcut(&KeyboardShortcut::new(modifiers, key))
}
