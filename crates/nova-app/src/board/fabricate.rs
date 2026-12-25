//! The popup for the files that a factory makes the board from.

use std::borrow::Cow;
use std::path::Path;
use std::time::SystemTime;

use eframe::egui::{self, Button, Key, ScrollArea};
use nova_core::Project;
use nova_layout::Level;
use nova_layout::fab::{Content, Fabrication, Sheet, pack, pack_tar};
use nova_parser::utils::fs::write_replacing;
use nova_schematic::Editor;

use super::fields::layer_name;
use crate::app::{Dialog, NovaApp, is_design_file};
use crate::language::Texts;

/// How high the list of the files can get.
const HIGHEST: f32 = 420.0;

/// How the board is told to the factory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    /// In a file for each layer and each kind of holes, and in lists.
    Gerber,
    /// In one file, in the format IPC-2581.
    Ipc2581,
    /// In a packed folder, in the format ODB++.
    Odb,
}

/// Which files are to be made.
#[derive(Debug)]
pub(crate) struct Fabricating {
    format: Format,
    /// The files that there can be, if there is more than one.
    contents: Vec<(Content, bool)>,
    /// How high the list of them is. The popup keeps its size without it, so
    /// that nothing moves away under the mouse.
    height: f32,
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
    /// The one file with everything is to be written.
    Whole,
}

impl Fabricating {
    fn new(editor: &Editor) -> Self {
        let project = &*shown(editor);
        let fab = Fabrication::new(project);
        let faults = nova_layout::drc(project);
        let errors = faults.iter().filter(|fault| fault.level() == Level::Error);
        let contents = fab.contents().into_iter();
        Fabricating {
            format: Format::Gerber,
            contents: contents.map(|content| (content, true)).collect(),
            height: 0.0,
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
            ui.horizontal(|ui| {
                for (format, name) in [
                    (Format::Gerber, &words.gerber),
                    (Format::Ipc2581, &words.ipc2581),
                    (Format::Odb, &words.odb),
                ] {
                    ui.radio_value(&mut self.format, format, name);
                }
            });
            ui.add_space(4.0);
            let about = match self.format {
                Format::Gerber => None,
                Format::Ipc2581 => Some(&words.whole_ipc2581),
                Format::Odb => Some(&words.whole_odb),
            };
            match about {
                None => self.choose(ui, texts),
                Some(about) => {
                    ui.vertical(|ui| {
                        ui.set_min_height(self.height);
                        ui.label(about);
                        ui.weak(&words.whole_about);
                    });
                }
            }
            ui.separator();
            let is_any = self.contents.iter().any(|(_, is_wanted)| *is_wanted);
            let answers = match self.format {
                Format::Gerber => vec![
                    (&words.pack, Fabricated::Pack, is_any),
                    (&words.folder, Fabricated::Folder, is_any),
                    (&words.preview, Fabricated::Preview, is_any),
                ],
                Format::Ipc2581 | Format::Odb => {
                    vec![(&texts.buttons.save_as, Fabricated::Whole, true)]
                }
            };
            ui.horizontal(|ui| {
                let mut asked = Fabricated::Open;
                for (name, answer, is_possible) in answers {
                    if ui.add_enabled(is_possible, Button::new(name)).clicked() {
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

    /// Shows which files there can be, to choose from them.
    fn choose(&mut self, ui: &mut egui::Ui, texts: &Texts) {
        let list = ScrollArea::vertical().max_height(HIGHEST).show(ui, |ui| {
            for (content, is_wanted) in &mut self.contents {
                ui.checkbox(is_wanted, content_name(*content, texts));
            }
        });
        self.height = list.content_size.y.min(HIGHEST);
    }

    /// The names and the content of the files that are wanted.
    fn files(&self, project: &Project) -> Vec<(String, String)> {
        let is_wanted = |content| self.contents.contains(&(content, true));
        Fabrication::new(project).files(&project.name, is_wanted)
    }
}

/// The file that has all of the board in it, if the format has one.
fn whole(project: &Project, format: Format) -> Option<Vec<u8>> {
    let (fab, now) = (Fabrication::new(project), SystemTime::now());
    match format {
        Format::Gerber => None,
        Format::Ipc2581 => Some(fab.ipc2581(&project.name, now).into_bytes()),
        Format::Odb => Some(pack_tar(&fab.odb(&project.name, now), now)),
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
            Fabricated::Whole => {
                let end = match asking.format {
                    Format::Gerber | Format::Ipc2581 => "xml",
                    Format::Odb => "tgz",
                };
                let name = format!("{}.{end}", document.name());
                dialog.set_file_name(name).save_file()
            }
        };
        self.dialog = Some(Dialog::Fabrication(asking));
        if let Some(target) = target {
            self.export_fabrication(&target, answer != Fabricated::Folder);
        }
    }

    /// Writes the files for the factory into a folder, or all into one packed
    /// file. If the popup for that is open, those are written that are chosen
    /// in it, in the format that is, and it closes.
    pub fn export_fabrication(&mut self, target: &Path, is_packed: bool) {
        let asking = self.dialog.take();
        let Some(editor) = self.editor() else {
            return;
        };
        let project = shown(editor);
        let asking = match &asking {
            Some(Dialog::Fabrication(asking)) => Some(asking),
            _ => None,
        };
        let shown = target.display().to_string();
        if is_packed && is_design_file(target) {
            let refusal = self.texts.files.over_design.replace("{file}", &shown);
            self.report(format!("{shown}: {refusal}"));
            return;
        }
        if let Some(whole) = asking.and_then(|asking| whole(&project, asking.format)) {
            match write_replacing(target, whole) {
                Ok(()) => self.message = self.texts.files.wrote.replace("{file}", &shown),
                Err(error) => self.report(format!("{shown}: {error}")),
            }
            return;
        }
        let files = match asking {
            Some(asking) => asking.files(&project),
            None => Fabrication::new(&project).files(&project.name, |_| true),
        };
        let written = match is_packed {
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
