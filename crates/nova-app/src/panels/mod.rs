//! The menus, buttons and panels around the sheet.

mod dialogs;
mod inspector;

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
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                entry(ui, actions, "New…", "Ctrl+N", Action::New);
                entry(ui, actions, "Open…", "Ctrl+O", Action::Open);
                entry(ui, actions, "Import…", "", Action::Import);
                ui.menu_button("Open recent", |ui| {
                    for path in self.recent.paths() {
                        if ui.button(path.display().to_string()).clicked() {
                            actions.push(Action::OpenPath(path.clone()));
                        }
                    }
                });
                if open {
                    ui.separator();
                    entry(ui, actions, "Save", "Ctrl+S", Action::Save);
                    let export = Action::Export;
                    entry(ui, actions, "Export SVG…", "", export(Export::Svg));
                    entry(ui, actions, "Export PDF…", "", export(Export::Pdf));
                    entry(ui, actions, "Export netlist…", "", export(Export::Netlist));
                    ui.separator();
                    entry(ui, actions, "Close project", "", Action::CloseProject);
                }
                entry(ui, actions, "Quit", "Ctrl+Q", Action::Quit);
            });
            if !open {
                return;
            }
            let history = self.editor().map(|editor| editor.history());
            let undo = history.and_then(|history| history.undo_names().next());
            let redo = history.and_then(|history| history.redo_names().next());
            ui.menu_button("Edit", |ui| {
                let named = |verb: &str, step: Option<&str>| match step {
                    Some(step) => format!("{verb} {step}"),
                    None => verb.to_string(),
                };
                entry(ui, actions, &named("Undo", undo), "Ctrl+Z", Action::Undo);
                let again = named("Redo", redo);
                entry(ui, actions, &again, "Ctrl+Shift+Z", Action::Redo);
                ui.separator();
                entry(ui, actions, "Cut", "Ctrl+X", Action::Cut);
                entry(ui, actions, "Copy", "Ctrl+C", Action::Copy);
                entry(ui, actions, "Paste", "Ctrl+V", Action::Paste);
                entry(ui, actions, "Duplicate", "Ctrl+D", Action::Duplicate);
                entry(ui, actions, "Delete", "Del", Action::Delete);
                entry(ui, actions, "Select all", "Ctrl+A", Action::SelectAll);
                ui.separator();
                entry(ui, actions, "Rotate", "R", Action::Rotate);
                entry(ui, actions, "Flip", "F", Action::Flip);
            });
            ui.menu_button("View", |ui| {
                entry(ui, actions, "Zoom in", "Ctrl++", Action::ZoomIn);
                entry(ui, actions, "Zoom out", "Ctrl+-", Action::ZoomOut);
                entry(ui, actions, "Zoom to fit", "Home", Action::ZoomToFit);
            });
            ui.menu_button("Design", |ui| {
                entry(ui, actions, "Number symbols", "", Action::Annotate);
                entry(ui, actions, "Check rules", "", Action::Check);
            });
        });
    }

    fn welcome(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() / 4.0);
            ui.heading("Nova");
            ui.add_space(12.0);
            if ui.button("New project…").clicked() {
                actions.push(Action::New);
            }
            if ui.button("Open project…").clicked() {
                actions.push(Action::Open);
            }
            if ui.button("Import design…").clicked() {
                actions.push(Action::Import);
            }
            if !self.recent.paths().is_empty() {
                ui.add_space(24.0);
                ui.label("Recent projects");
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
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            for (name, key, choice) in [
                ("Select", "Esc", Tool::Select),
                ("Symbol", "P", place),
                ("Wire", "W", Tool::Wire { from: None }),
                ("Label", "L", label(LabelKind::Signal)),
                ("Power", "", label(LabelKind::Power)),
                ("Ground", "", label(LabelKind::Ground)),
                ("No connect", "Q", Tool::NoConnect),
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
        let tool = editor.tool().clone();
        let history = editor.history();
        let can = (
            history.undo_names().next().is_some(),
            history.redo_names().next().is_some(),
        );
        ui.horizontal_wrapped(|ui| {
            for (name, key, enabled, action) in [
                ("Undo", "Ctrl+Z", can.0, Action::Undo),
                ("Redo", "Ctrl+Shift+Z", can.1, Action::Redo),
                ("Rotate", "R", true, Action::Rotate),
                ("Flip", "F", true, Action::Flip),
                ("Number", "", true, Action::Annotate),
                ("Check", "", true, Action::Check),
                ("Fit", "Home", true, Action::ZoomToFit),
            ] {
                let mut button = ui.add_enabled(enabled, Button::new(name));
                if !key.is_empty() {
                    button = button.on_hover_text(shortcut_text(ui.ctx(), key));
                }
                if button.clicked() {
                    actions.push(action);
                }
            }
            if let Tool::Label { name, kind } = &tool {
                ui.separator();
                let title = ui.label("Net name");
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
