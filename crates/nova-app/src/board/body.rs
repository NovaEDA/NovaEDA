//! The popup for the board as a solid body, for programs that design housings.

use std::path::Path;
use std::time::SystemTime;

use eframe::egui::{self, Key};
use nova_core::left_out_parts;
use nova_layout::{StepOptions, board_step};
use nova_parser::parser::solid::step_solids;
use nova_parser::utils::fs::write_replacing;

use super::fabricate::shown;
use crate::app::{Dialog, NovaApp, is_design_file};
use crate::document::Document;
use crate::language::Texts;
use crate::popup::popup;

/// How asking went on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shaped {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// The file is to be written.
    So,
}

/// Asks how the board is written.
pub(crate) fn ask(ctx: &egui::Context, texts: &Texts, options: &mut StepOptions) -> Shaped {
    let words = &texts.body;
    let shown = popup(ctx, "body", |ui| {
        ui.set_width(420.0);
        ui.heading(&words.title);
        ui.add_space(4.0);
        ui.label(&words.about);
        ui.add_space(4.0);
        ui.checkbox(&mut options.is_centered, &words.centered);
        ui.checkbox(&mut options.with_boxes, &words.boxes);
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button(&texts.buttons.save_as).clicked() {
                Shaped::So
            } else if ui.button(&texts.buttons.cancel).clicked() {
                Shaped::Nothing
            } else {
                Shaped::Open
            }
        })
        .inner
    });
    match shown.inner {
        Shaped::Open if ctx.input(|i| i.key_pressed(Key::Escape)) => Shaped::Nothing,
        asked => asked,
    }
}

/// Writes the board into a file and returns what there is to say about it.
fn write(document: &Document, options: StepOptions, file: &Path) -> Result<Vec<String>, String> {
    let project = &*shown(&document.editor);
    let left_out = left_out_parts(project);
    let solids = step_solids(project, &left_out, |name| document.footprint_folder(name));
    let model_of = |name: &str| solids.numbers.get(name).copied();
    let now = SystemTime::now();
    let made = board_step(project, &left_out, options, now, &solids.files, model_of)?;
    write_replacing(file, made.text).map_err(|error| error.to_string())?;
    Ok([solids.problems, made.notes].concat())
}

impl NovaApp {
    /// Asks how the board is written as a solid body.
    pub(crate) fn ask_for_body(&mut self) {
        self.commit_fields();
        if self.document.is_some() {
            self.here.dialog = Some(Dialog::Body(StepOptions::default()));
        }
    }

    /// Does what was answered to the popup.
    pub(crate) fn write_body(&mut self, options: StepOptions, answer: Shaped) {
        let Some(document) = self.document.as_ref().filter(|_| answer == Shaped::So) else {
            return;
        };
        let dialog = rfd::FileDialog::new()
            .set_title(&self.texts.body.title)
            .set_directory(document.folder())
            .set_file_name(format!("{}.step", document.name()));
        let file = dialog.save_file();
        self.here.dialog = Some(Dialog::Body(options));
        if let Some(file) = file {
            self.export_body(&file);
        }
    }

    /// Writes the board with its parts as a solid body. If the popup for that
    /// is open, it is as chosen there, and it closes. What is not in the file
    /// is told in another popup.
    pub fn export_body(&mut self, file: &Path) {
        let options = match self.here.dialog.take() {
            Some(Dialog::Body(options)) => options,
            _ => StepOptions::default(),
        };
        let shown = file.display().to_string();
        if is_design_file(file) {
            self.report(self.texts.files.over_design.replace("{file}", &shown));
            return;
        }
        let Some(document) = &self.document else {
            return;
        };
        match write(document, options, file) {
            Ok(notes) => {
                self.here.message = self.texts.files.wrote.replace("{file}", &shown);
                if !notes.is_empty() {
                    self.here.dialog = Some(Dialog::Left(notes.join("\n")));
                }
            }
            Err(error) => self.report(format!("{shown}: {error}")),
        }
    }
}
