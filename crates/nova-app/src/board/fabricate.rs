//! The popup for the files that a factory makes the board from.

use std::borrow::Cow;
use std::path::Path;

use eframe::egui::{self, Button, Key, ScrollArea};
use nova_core::Project;
use nova_layout::Level;
use nova_layout::fab::{Content, Fabrication, Sheet, pack};
use nova_parser::utils::fs::write_replacing;
use nova_schematic::Editor;

use super::fields::layer_name;
use crate::app::{Dialog, NovaApp, is_design_file};
use crate::language::Texts;

/// Which files are to be made.
#[derive(Debug)]
pub(crate) struct Fabricating {
    contents: Vec<(Content, bool)>,
    /// What is missing or cannot be made as it is shown.
    notes: Vec<String>,
    /// How many errors the board has against its rules.
    errors: usize,
    /// The variant that they are for.
    variant: Option<String>,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
pub(crate) enum Fabricated {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// The files are to be looked at.
    Preview,
    /// They are to be written into one ZIP file.
    Pack,
    /// They are to be written into a folder.
    Folder,
}

impl Fabricating {
    fn new(editor: &Editor) -> Self {
        let project = &*shown(editor);
        let fab = Fabrication::new(project);
        let faults = nova_layout::drc(project);
        let errors = faults.iter().filter(|fault| fault.level() == Level::Error);
        let contents = fab.contents().into_iter();
        Fabricating {
            contents: contents.map(|content| (content, true)).collect(),
            errors: errors.count(),
            notes: fab.notes,
            variant: editor.variant().map(str::to_string),
        }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Fabricated {
        let words = &texts.fab;
        let modal = egui::Modal::new(egui::Id::unique("fabrication"));
        let shown = modal.show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(&words.title);
            if let Some(variant) = &self.variant {
                ui.label(texts.variants.shown.replace("{name}", variant));
            }
            ui.add_space(4.0);
            let warn = ui.visuals().warn_fg_color;
            match self.errors {
                0 => ui.label(&words.no_errors),
                1 => ui.colored_label(warn, &words.one_error),
                count => {
                    let errors = words.errors.replace("{count}", &count.to_string());
                    ui.colored_label(warn, errors)
                }
            };
            for note in &self.notes {
                ui.colored_label(warn, note);
            }
            ui.separator();
            ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                for (content, is_wanted) in &mut self.contents {
                    ui.checkbox(is_wanted, content_name(*content, texts));
                }
            });
            ui.separator();
            let is_any = self.contents.iter().any(|(_, is_wanted)| *is_wanted);
            ui.horizontal(|ui| {
                let mut asked = Fabricated::Open;
                for (name, answer) in [
                    (&words.pack, Fabricated::Pack),
                    (&words.folder, Fabricated::Folder),
                    (&words.preview, Fabricated::Preview),
                ] {
                    if ui.add_enabled(is_any, Button::new(name)).clicked() {
                        asked = answer;
                    }
                }
                if ui.button(&texts.buttons.cancel).clicked() {
                    asked = Fabricated::Nothing;
                }
                asked
            })
            .inner
        });
        match shown.inner {
            Fabricated::Open if ctx.input(|i| i.key_pressed(Key::Escape)) => Fabricated::Nothing,
            asked => asked,
        }
    }

    /// The names and the content of the files that are wanted.
    fn files(&self, project: &Project) -> Vec<(String, String)> {
        let is_wanted = |content| self.contents.contains(&(content, true));
        Fabrication::new(project).files(&project.name, is_wanted)
    }
}

/// The design as it is built in the variant that is shown.
fn shown(editor: &Editor) -> Cow<'_, Project> {
    editor.project().in_variant(editor.variant())
}

fn content_name(content: Content, texts: &Texts) -> String {
    match content {
        Content::Sheet(sheet) => sheet_name(sheet, texts),
        Content::Holes => texts.fab.holes.clone(),
        Content::Bom => texts.fab.bom.clone(),
        Content::Positions => texts.fab.positions.clone(),
    }
}

/// What a picture of the board is called.
pub(crate) fn sheet_name(sheet: Sheet, texts: &Texts) -> String {
    use nova_core::Side::{Bottom, Top};
    let words = &texts.fab;
    match sheet {
        Sheet::Copper(layer) => {
            let name = layer_name(layer, &texts.board);
            return words.copper.replace("{name}", &name);
        }
        Sheet::Mask(Top) => &words.mask_top,
        Sheet::Mask(Bottom) => &words.mask_bottom,
        Sheet::Paste(Top) => &words.paste_top,
        Sheet::Paste(Bottom) => &words.paste_bottom,
        Sheet::Ink(Top) => &texts.board.ink_top,
        Sheet::Ink(Bottom) => &texts.board.ink_bottom,
        Sheet::Edge => &texts.board.edge,
    }
    .clone()
}

impl NovaApp {
    /// Asks which files to make for the factory.
    pub(crate) fn ask_to_fabricate(&mut self) {
        self.commit_fields();
        if let Some(editor) = self.editor() {
            let asking = Fabricating::new(editor);
            self.dialog = Some(Dialog::Fabrication(Box::new(asking)));
        }
    }

    /// Does what was answered to the popup.
    pub(crate) fn fabricate(&mut self, asking: Box<Fabricating>, answer: Fabricated) {
        let Some(document) = &self.document else {
            return;
        };
        let words = &self.texts.fab;
        let dialog = rfd::FileDialog::new()
            .set_title(&words.title)
            .set_directory(document.folder());
        let target = match answer {
            Fabricated::Nothing => return,
            Fabricated::Preview => {
                let files = asking.files(&shown(&document.editor));
                self.show_plots(files);
                return;
            }
            Fabricated::Open => None,
            Fabricated::Pack => {
                let name = format!("{}.zip", document.name());
                dialog.set_file_name(name).save_file()
            }
            Fabricated::Folder => dialog.pick_folder(),
        };
        self.dialog = Some(Dialog::Fabrication(asking));
        if let Some(target) = target {
            self.export_fabrication(&target, answer == Fabricated::Pack);
        }
    }

    /// Writes the files for the factory into a folder, or all into one ZIP
    /// file. If the popup for that is open, those are written that are chosen
    /// in it, and it closes.
    pub fn export_fabrication(&mut self, target: &Path, is_packed: bool) {
        let asking = self.dialog.take();
        let Some(editor) = self.editor() else {
            return;
        };
        let project = shown(editor);
        let files = match &asking {
            Some(Dialog::Fabrication(asking)) => asking.files(&project),
            _ => Fabrication::new(&project).files(&project.name, |_| true),
        };
        let shown = target.display().to_string();
        let written = match is_packed {
            true if is_design_file(target) => {
                let refusal = &self.texts.files.over_design;
                Err(refusal.replace("{file}", &shown))
            }
            true => write_replacing(target, pack(&files)).map_err(|error| error.to_string()),
            false => write_all(target, &files),
        };
        match written {
            Ok(()) => {
                let count = files.len().to_string();
                let wrote = self.texts.fab.wrote.replace("{count}", &count);
                self.message = wrote.replace("{file}", &shown);
            }
            Err(error) => self.report(format!("{shown}: {error}")),
        }
    }
}

fn write_all(folder: &Path, files: &[(String, String)]) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    for (name, text) in files {
        write_replacing(&folder.join(name), text).map_err(|error| format!("{name}: {error}"))?;
    }
    Ok(())
}
