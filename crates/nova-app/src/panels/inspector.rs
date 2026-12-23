//! The panel on the right: what is selected, what the rules check found and
//! what was done.

use std::rc::Rc;

use eframe::egui::{self, Button, Key, RichText, ScrollArea};
use nova_core::{Id, LabelKind};

use crate::app::{Action, NovaApp};

impl NovaApp {
    pub(super) fn inspector(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.heading(&self.texts.properties.title);
            self.properties(ui, actions);
            ui.separator();
            self.findings_list(ui, actions);
            self.history_list(ui, actions);
        });
    }

    fn properties(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let texts = Rc::clone(&self.texts);
        let texts = &texts.properties;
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
                0 => texts.nothing.clone(),
                count => texts.many.replace("{count}", &count.to_string()),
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
                edited.add(text_field(ui, id, &texts.reference, &mut fields.reference));
                edited.add(text_field(ui, id, &texts.value, &mut fields.value));
                edited.add(text_field(ui, id, &texts.footprint, &mut fields.footprint));
            } else if is_label {
                edited.add(text_field(ui, id, &texts.name, &mut fields.name));
                ui.label(&texts.kind);
                ui.horizontal(|ui| {
                    for (kind, name) in [
                        (LabelKind::Signal, &texts.signal),
                        (LabelKind::Power, &texts.power),
                        (LabelKind::Ground, &texts.ground),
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
            let length = format!("{:.2}", length / 1e6);
            ui.label(texts.wire.replace("{length}", &length));
        } else if !is_symbol && !is_label {
            ui.label(&texts.no_connect);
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
                    .button(&texts.open_data_sheet)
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
        let texts = &self.texts.problems;
        let title = texts.title.replace("{count}", &findings.len().to_string());
        egui::CollapsingHeader::new(title)
            .id_salt("problems")
            .default_open(true)
            .show(ui, |ui| {
                if findings.is_empty() {
                    ui.weak(&texts.none);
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

    fn history_list(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let history = editor.history();
        let position = history.position();
        // Every step in the order it was taken, the undone ones last.
        let mut names: Vec<&str> = history.undo_names().collect();
        names.reverse();
        names.extend(history.redo_names());
        egui::CollapsingHeader::new(&self.texts.history.title)
            .id_salt("history")
            .default_open(true)
            .show(ui, |ui| {
                if ui
                    .selectable_label(position == 0, &self.texts.history.opened)
                    .clicked()
                {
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
