//! The popup for the board as a drawing for people: a PDF document or an SVG
//! picture.

use std::path::Path;

use eframe::egui::{self, Button, ComboBox, Key, ScrollArea};
use nova_core::paper::TooLarge;
use nova_layout::fab::{Fabrication, Mirror, Overlay, Paper, Scale, on_pages};
use nova_parser::utils::fs::write_replacing;

use super::fabricate::sheet_name;
use crate::app::{Dialog, NovaApp, is_design_file};
use crate::language::Texts;
use crate::popup::popup;

/// How high the list of the layers can get.
const HIGHEST: f32 = 340.0;

/// How large the board can be on a page.
const SCALES: [Scale; 5] = [
    Scale::Times(1.0),
    Scale::Times(2.0),
    Scale::Times(5.0),
    Scale::Times(10.0),
    Scale::Fit,
];

/// What is shown of the board, and how.
#[derive(Debug)]
pub(crate) struct Printing {
    is_pdf: bool,
    /// What there is to be shown.
    overlays: Vec<(Overlay, bool)>,
    is_together: bool,
    paper: Paper,
    /// What is missing or not shown as it will be.
    notes: Vec<String>,
}

/// How asking went on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Printed {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// The file is to be written.
    So,
}

impl Printing {
    fn new(fab: &Fabrication) -> Self {
        Printing {
            is_pdf: true,
            overlays: fab.overlays(),
            is_together: false,
            paper: Paper::default(),
            notes: fab.notes.clone(),
        }
    }

    fn extension(&self) -> &'static str {
        if self.is_pdf { "pdf" } else { "svg" }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Printed {
        let words = &texts.paper;
        let shown = popup(ctx, "paper", |ui| {
            ui.set_width(420.0);
            ui.heading(&words.title);
            let warn = ui.visuals().warn_fg_color;
            for note in &self.notes {
                ui.colored_label(warn, note);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.is_pdf, true, &words.pdf);
                ui.radio_value(&mut self.is_pdf, false, &words.svg);
            });
            ui.separator();
            let list = ScrollArea::vertical().max_height(HIGHEST);
            list.auto_shrink([false, true]).show(ui, |ui| {
                for (overlay, is_wanted) in &mut self.overlays {
                    ui.checkbox(is_wanted, overlay_name(*overlay, texts));
                }
            });
            ui.separator();
            self.choose_how(ui, texts);
            ui.separator();
            let is_any = self.overlays.iter().any(|(_, is_wanted)| *is_wanted);
            ui.horizontal(|ui| {
                let save = Button::new(&texts.buttons.save_as);
                if ui.add_enabled(is_any, save).clicked() {
                    Printed::So
                } else if ui.button(&texts.buttons.cancel).clicked() {
                    Printed::Nothing
                } else {
                    Printed::Open
                }
            })
            .inner
        });
        match shown.inner {
            Printed::Open if ctx.input(|i| i.key_pressed(Key::Escape)) => Printed::Nothing,
            asked => asked,
        }
    }

    /// How the layers are put on paper. What is only about pages has no effect
    /// on a picture, and stays in its place so that nothing moves.
    fn choose_how(&mut self, ui: &mut egui::Ui, texts: &Texts) {
        let words = &texts.paper;
        ui.add_enabled_ui(self.is_pdf, |ui| {
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.is_together, false, &words.apart);
                ui.radio_value(&mut self.is_together, true, &words.together);
            });
            ui.horizontal(|ui| {
                let label = ui.label(&words.scale);
                let scale = &mut self.paper.scale;
                let list = ComboBox::from_id_salt("scale")
                    .width(220.0)
                    .selected_text(scale_name(*scale, texts))
                    .show_ui(ui, |ui| {
                        for own in SCALES {
                            ui.selectable_value(scale, own, scale_name(own, texts));
                        }
                    });
                list.response.labelled_by(label.id);
            });
        });
        ui.horizontal(|ui| {
            ui.label(&words.seen);
            let mirror = &mut self.paper.mirror;
            for (own, name) in [
                (Mirror::None, &words.from_front),
                (Mirror::Back, &words.back_from_back),
                (Mirror::All, &words.from_back),
            ] {
                ui.radio_value(mirror, own, name);
            }
        });
        ui.checkbox(&mut self.paper.is_black, &words.black);
    }

    /// What is in the file.
    fn text(&self, fab: &Fabrication, name: &str, texts: &Texts) -> Result<String, TooLarge> {
        let wanted = self.overlays.iter().filter(|(_, is_wanted)| *is_wanted);
        let wanted: Vec<Overlay> = wanted.map(|(overlay, _)| *overlay).collect();
        if !self.is_pdf {
            return Ok(fab.svg(&wanted, &self.paper));
        }
        let pages = on_pages(&wanted, self.is_together).into_iter();
        let pages: Vec<_> = pages
            .map(|page| match page.first() {
                Some(first) if !self.is_together => {
                    (format!("{name}: {}", overlay_name(*first, texts)), page)
                }
                _ => (name.to_string(), page),
            })
            .collect();
        fab.pdf(&pages, &self.paper)
    }
}

fn overlay_name(overlay: Overlay, texts: &Texts) -> String {
    match overlay {
        Overlay::Sheet(sheet) => sheet_name(sheet, texts),
        Overlay::Notes => texts.board.note.clone(),
    }
}

fn scale_name(scale: Scale, texts: &Texts) -> String {
    match scale {
        Scale::Fit => texts.paper.fit.clone(),
        Scale::Times(1.0) => texts.paper.true_size.clone(),
        Scale::Times(times) => format!("{times}:1"),
    }
}

impl NovaApp {
    /// Asks what is shown of the board on paper.
    pub(crate) fn ask_to_print(&mut self) {
        self.commit_fields();
        if let Some(editor) = self.editor() {
            let printing = Printing::new(&Fabrication::new(editor.project()));
            self.here.dialog = Some(Dialog::Paper(Box::new(printing)));
        }
    }

    /// Does what was answered to the popup.
    pub(crate) fn print_board(&mut self, printing: Box<Printing>, answer: Printed) {
        let Some(document) = self.document.as_ref().filter(|_| answer == Printed::So) else {
            return;
        };
        let name = format!("{}.{}", document.name(), printing.extension());
        let dialog = rfd::FileDialog::new()
            .set_title(&self.texts.paper.title)
            .set_directory(document.folder())
            .set_file_name(name);
        let file = dialog.save_file();
        self.here.dialog = Some(Dialog::Paper(printing));
        if let Some(file) = file {
            self.export_board(&file);
        }
    }

    /// Writes the board as a drawing for people. If the popup for that is open,
    /// it is as chosen there, and it closes. Else it is a document with a page
    /// for each layer.
    pub fn export_board(&mut self, file: &Path) {
        let asking = self.here.dialog.take();
        let shown = file.display().to_string();
        if is_design_file(file) {
            self.report(self.texts.files.over_design.replace("{file}", &shown));
            return;
        }
        let Some(document) = &self.document else {
            return;
        };
        let fab = Fabrication::new(document.editor.project());
        let printing = match asking {
            Some(Dialog::Paper(printing)) => printing,
            _ => Box::new(Printing::new(&fab)),
        };
        let written = printing
            .text(&fab, document.name(), &self.texts)
            .map_err(|error| error.to_string())
            .and_then(|text| write_replacing(file, text).map_err(|error| error.to_string()));
        match written {
            Ok(()) => self.here.message = self.texts.files.wrote.replace("{file}", &shown),
            Err(error) => self.report(format!("{shown}: {error}")),
        }
    }
}
