//! The menus, buttons and panels around the sheet.

use eframe::egui::{self, Button, Key, KeyboardShortcut, Modifiers, RichText, ScrollArea};
use nova_core::{Id, LabelKind};
use nova_schematic::Tool;

use crate::app::{Action, Dialog, Export, NovaApp};
use crate::chooser::Chosen;
use crate::details::Answer;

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

    fn inspector(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.heading("Properties");
            self.properties(ui, actions);
            ui.separator();
            self.findings_list(ui, actions);
            self.history_list(ui, actions);
        });
    }

    fn properties(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let revision = editor.revision();
        let mut selected = editor.selection().iter();
        let (first, more) = (selected.next().copied(), selected.next().is_some());
        let Some(id) = first.filter(|_| !more) else {
            self.commit_fields();
            let count = self.editor().map_or(0, |e| e.selection().len());
            ui.weak(match count {
                0 => "Nothing is selected".to_string(),
                count => format!("{count} objects selected"),
            });
            return;
        };
        if self.fields.of.is_some_and(|(of, _)| of != id) {
            self.commit_fields();
        }
        if self.fields.of != Some((id, revision)) {
            self.read_fields(id);
        }
        let Some(editor) = self.editor() else {
            return;
        };
        let schematic = &editor.project().schematic;
        let symbol = schematic.symbols.get(&id);
        let lib = symbol.and_then(|symbol| symbol.lib.clone());
        let is_symbol = symbol.is_some();
        let is_label = schematic.labels.contains_key(&id);
        let wire = schematic.wires.get(&id).copied();

        let mut edited = Edited::default();
        egui::Grid::new("properties").num_columns(2).show(ui, |ui| {
            let fields = &mut self.fields;
            if is_symbol {
                edited.add(text_field(ui, id, "Reference", &mut fields.reference));
                edited.add(text_field(ui, id, "Value", &mut fields.value));
                edited.add(text_field(ui, id, "Footprint", &mut fields.footprint));
            } else if is_label {
                edited.add(text_field(ui, id, "Name", &mut fields.name));
                ui.label("Kind");
                ui.horizontal(|ui| {
                    for (kind, name) in [
                        (LabelKind::Signal, "Signal"),
                        (LabelKind::Power, "Power"),
                        (LabelKind::Ground, "Ground"),
                    ] {
                        if ui.radio_value(&mut fields.kind, kind, name).changed() {
                            edited.typed = true;
                            edited.done = true;
                        }
                    }
                });
                ui.end_row();
            }
        });
        if let Some(wire) = wire {
            let length = (wire.to.x.abs_diff(wire.from.x) as f64)
                .hypot(wire.to.y.abs_diff(wire.from.y) as f64);
            ui.label(format!("Wire, {:.2} mm", length / 1e6));
        } else if !is_symbol && !is_label {
            ui.label("No-connect mark");
        }
        self.fields.typed |= edited.typed;
        if edited.given_up {
            // Read the object again instead.
            self.fields.typed = false;
            self.fields.of = None;
        } else if edited.done {
            self.commit_fields();
        }
        if let Some(lib) = lib {
            ui.weak(&lib);
            for target in self.datasheets(&lib) {
                if ui
                    .button("Open data sheet")
                    .on_hover_text(&target)
                    .clicked()
                {
                    actions.push(Action::OpenLink(lib.clone(), target));
                }
            }
        }
    }

    fn read_fields(&mut self, id: Id) {
        let Some(editor) = self.editor() else {
            return;
        };
        let revision = editor.revision();
        let schematic = &editor.project().schematic;
        let symbol = schematic.symbols.get(&id).cloned();
        let label = schematic.labels.get(&id).cloned();
        let fields = &mut self.fields;
        fields.of = Some((id, revision));
        fields.typed = false;
        if let Some(symbol) = symbol {
            fields.reference = symbol.reference;
            fields.value = symbol.value;
            fields.footprint = symbol.footprint.unwrap_or_default();
        }
        if let Some(label) = label {
            fields.name = label.name;
            fields.kind = label.kind;
        }
    }

    fn findings_list(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some((revision, _)) = self.findings else {
            return;
        };
        // Once checked, the list follows the design.
        if let Some(editor) = self.editor()
            && editor.revision() != revision
        {
            self.findings = Some((editor.revision(), nova_core::erc(editor.project())));
        }
        let Some((_, findings)) = &self.findings else {
            return;
        };
        let title = format!("Problems ({})", findings.len());
        egui::CollapsingHeader::new(title)
            .id_salt("problems")
            .default_open(true)
            .show(ui, |ui| {
                if findings.is_empty() {
                    ui.weak("No problems found");
                }
                ScrollArea::vertical()
                    .id_salt("problem-list")
                    .max_height(240.0)
                    .show_rows(ui, 18.0, findings.len(), |ui, rows| {
                        for finding in &findings[rows] {
                            let text = Button::new(&finding.message).frame(false).truncate();
                            if ui.add(text).on_hover_text(&finding.message).clicked() {
                                actions.push(Action::Show(finding.ids.clone()));
                            }
                        }
                    });
            });
    }

    fn history_list(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let history = editor.history();
        let position = history.position();
        // Every step in the order it was taken, the undone ones last.
        let mut names: Vec<&str> = history.undo_names().collect();
        names.reverse();
        names.extend(history.redo_names());
        egui::CollapsingHeader::new("History")
            .default_open(true)
            .show(ui, |ui| {
                if ui.selectable_label(position == 0, "Opened").clicked() {
                    actions.push(Action::GoTo(0));
                }
                for (index, name) in names.iter().enumerate() {
                    let step = index + 1;
                    let text = match step > position {
                        true => RichText::new(*name).weak(),
                        false => RichText::new(*name),
                    };
                    if ui.selectable_label(step == position, text).clicked() {
                        actions.push(Action::GoTo(step));
                    }
                }
            });
    }

    pub(crate) fn dialogs(&mut self, ctx: &egui::Context) {
        // Taken out, and put back if it stays open.
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        match dialog {
            Dialog::Error(error) => {
                if !is_read(ctx, None, &error) {
                    self.dialog = Some(Dialog::Error(error));
                }
            }
            Dialog::Notes(notes) => {
                if !is_read(ctx, Some("Not everything could be taken over"), &notes) {
                    self.dialog = Some(Dialog::Notes(notes));
                }
            }
            Dialog::Unsaved(action) => self.ask_to_save(ctx, action),
            Dialog::Symbol(mut details) => {
                let done = match details.show(ctx) {
                    Answer::Open => Ok(false),
                    Answer::Cancel => Ok(true),
                    Answer::OpenLink(target) => {
                        let lib = details.lib.as_deref().unwrap_or_default();
                        self.open_link(lib, &target, ctx).map(|()| false)
                    }
                    Answer::Change => self.editor_mut().map_or(Ok(true), |editor| {
                        let footprint = Some(details.footprint.clone());
                        editor
                            .set_properties(
                                details.id,
                                &details.reference,
                                &details.value,
                                footprint,
                            )
                            .map(|()| true)
                            .map_err(|error| error.to_string())
                    }),
                };
                match done {
                    Ok(true) => return,
                    Ok(false) => {}
                    Err(error) => details.error = Some(error),
                }
                self.dialog = Some(Dialog::Symbol(details));
            }
            Dialog::Choose(mut chooser) => {
                let Some(document) = &self.document else {
                    return;
                };
                let libraries = &document.editor.project().libraries;
                match chooser.show(ctx, &self.catalog, libraries) {
                    Chosen::Open => self.dialog = Some(Dialog::Choose(chooser)),
                    Chosen::Nothing => {}
                    Chosen::Symbol(lib) => {
                        self.last_symbol = Some(lib.clone());
                        let tool = Tool::Place {
                            lib,
                            turn: 0,
                            flip: false,
                        };
                        self.perform(Action::Tool(tool), ctx);
                    }
                }
            }
        }
    }

    fn ask_to_save(&mut self, ctx: &egui::Context, action: Action) {
        let name = self.document.as_ref().map_or("", |d| d.name());
        let question = format!("Save the changes to {name}?");
        let shown = egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
            ui.label(question);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let save = ui.button("Save").clicked();
                let discard = ui.button("Discard").clicked();
                let cancel = ui.button("Cancel").clicked();
                (save, discard, cancel)
            })
            .inner
        });
        let (save, discard, cancel) = shown.inner;
        if discard || (save && self.save()) {
            self.perform(action, ctx);
        } else if !save && !cancel && !shown.should_close() {
            self.dialog = Some(Dialog::Unsaved(action));
        }
    }
}

/// What happened to the fields of the properties panel.
#[derive(Debug, Default)]
struct Edited {
    /// Something was typed.
    typed: bool,
    /// A field was left.
    done: bool,
    /// It was left with Escape, which gives the text up.
    given_up: bool,
}

impl Edited {
    fn add(&mut self, other: Edited) {
        self.typed |= other.typed;
        self.done |= other.done;
        self.given_up |= other.given_up;
    }
}

/// One named text of the properties of the object `id`.
fn text_field(ui: &mut egui::Ui, id: Id, title: &str, text: &mut String) -> Edited {
    let title = ui.label(title);
    // Its own for each object, so that one never takes another's text.
    let field = egui::TextEdit::singleline(text).id_salt((id, title.id));
    let field = ui.add(field).labelled_by(title.id);
    ui.end_row();
    let done = field.lost_focus();
    Edited {
        typed: field.changed(),
        done,
        given_up: done && ui.input(|i| i.key_pressed(Key::Escape)),
    }
}

/// Whether two tools are the same, whatever they are used for.
fn is_same_tool(a: &Tool, b: &Tool) -> bool {
    match (a, b) {
        (Tool::Label { kind: a, .. }, Tool::Label { kind: b, .. }) => a == b,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

/// Shows a message. Returns whether the user closed it.
fn is_read(ctx: &egui::Context, heading: Option<&str>, message: &str) -> bool {
    let shown = egui::Modal::new(egui::Id::unique("message")).show(ctx, |ui| {
        ui.set_max_width(480.0);
        if let Some(heading) = heading {
            ui.heading(heading);
            ui.add_space(4.0);
        }
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            ui.label(message);
        });
        ui.button("Close").clicked()
    });
    shown.inner || shown.should_close()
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
