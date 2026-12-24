//! The windows that are in the way until answered.

use std::rc::Rc;

use eframe::egui::{self, ScrollArea};
use nova_schematic::Tool;

use crate::app::{Action, Dialog, NovaApp};
use crate::chooser::Chosen;
use crate::details::Answer;
use crate::language::Texts;

impl NovaApp {
    pub(crate) fn dialogs(&mut self, ctx: &egui::Context) {
        // Taken out, and put back if it stays open.
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let texts = Rc::clone(&self.texts);
        match dialog {
            Dialog::Error(error) => {
                if !is_read(ctx, &texts, None, &error) {
                    self.dialog = Some(Dialog::Error(error));
                }
            }
            Dialog::Notes(notes) => {
                if !is_read(ctx, &texts, Some(&texts.files.left_out), &notes) {
                    self.dialog = Some(Dialog::Notes(notes));
                }
            }
            Dialog::Unsaved(action) => self.ask_to_save(ctx, action),
            Dialog::Symbol(mut details) => {
                let done = match details.show(ctx, &texts) {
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
                match chooser.show(ctx, &texts, &self.catalog, libraries) {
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
        let question = self.texts.files.save_changes.replace("{name}", name);
        let buttons = &self.texts.buttons;
        let shown = egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
            ui.label(question);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let save = ui.button(&buttons.save).clicked();
                let discard = ui.button(&buttons.discard).clicked();
                let cancel = ui.button(&buttons.cancel).clicked();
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

/// Shows a message. Returns whether the user closed it.
fn is_read(ctx: &egui::Context, texts: &Texts, heading: Option<&str>, message: &str) -> bool {
    let shown = egui::Modal::new(egui::Id::unique("message")).show(ctx, |ui| {
        ui.set_max_width(480.0);
        if let Some(heading) = heading {
            ui.heading(heading);
            ui.add_space(4.0);
        }
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            ui.label(message);
        });
        ui.button(&texts.buttons.close).clicked()
    });
    shown.inner || shown.should_close()
}
