//! The popup for the paper of the sheets and what is in their title block.

use std::sync::Arc;

use eframe::egui::{self, ComboBox, Grid, Key};
use nova_core::{Frame, Heading, Id, Size};
use nova_schematic::Editor;

use super::Rows;
use crate::app::{Dialog, NovaApp};
use crate::language::{HeadingTexts, Texts};
use crate::popup::popup;

/// The paper that is chosen.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Paper {
    None,
    /// Which one of [`Frame::PAPERS`] it is.
    Known(usize),
    /// Paper of the size that is typed.
    Own,
}

impl Paper {
    fn name<'t>(&self, words: &'t HeadingTexts) -> &'t str {
        match self {
            Paper::None => &words.no_paper,
            Paper::Known(number) => Frame::PAPERS[*number].0,
            Paper::Own => &words.own_size,
        }
    }
}

/// The paper and the title block, as they are typed.
#[derive(Debug)]
pub(crate) struct Papering {
    /// The sheet that was shown.
    sheet: Id,
    paper: Paper,
    is_upright: bool,
    /// The width and the height.
    own: Rows,
    /// Whether it is for all sheets, if there are several.
    is_for_all: Option<bool>,
    heading: Rows,
    error: Option<String>,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
enum Answer {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// It is to be like this.
    So,
}

impl Papering {
    fn new(editor: &Editor, texts: &Texts) -> Self {
        let words = &texts.heading;
        let project = editor.project();
        let sheets = &project.schematic.sheets;
        let sizes = sheets
            .iter()
            .map(|sheet| sheet.frame.map(|frame| frame.size));
        let shown = project.schematic.sheet(editor.sheet());
        let size = shown.and_then(|sheet| sheet.frame).map(|frame| frame.size);
        let turned = |size: Size| Size {
            width: size.height,
            height: size.width,
        };
        let known = size.and_then(|size| {
            let mut papers = Frame::PAPERS.iter();
            papers.position(|(_, known)| *known == size || *known == turned(size))
        });
        let mut own = Rows::default();
        let Size { width, height } = size.unwrap_or(Frame::PAPERS[1].1);
        own.length(&words.width, width);
        own.length(&words.height, height);

        let mut rows = Rows::default();
        let heading = &project.schematic.heading;
        rows.hinted(&words.title, &heading.title, &project.name);
        rows.text(&words.company, &heading.company);
        rows.text(&words.revision, &heading.revision);
        rows.text(&words.date, &heading.date);
        rows.lines(&words.notes, heading.notes.join("\n"), &words.each_line);
        Papering {
            sheet: editor.sheet(),
            paper: match (size, known) {
                (None, _) => Paper::None,
                (_, Some(number)) => Paper::Known(number),
                _ => Paper::Own,
            },
            is_upright: known.is_some() && height > width,
            own,
            is_for_all: (sheets.len() > 1).then(|| sizes.clone().all(|other| other == size)),
            heading: rows,
            error: None,
        }
    }

    fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Answer {
        let words = &texts.heading;
        let shown = popup(ctx, "heading", |ui| {
            ui.set_width(380.0);
            ui.heading(words.ask.trim_end_matches('…'));
            ui.add_space(4.0);
            self.choose_paper(ui, words);
            ui.separator();
            self.heading.show(ui, "heading");
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                let so = ui.button(&texts.buttons.ok).clicked();
                (so, ui.button(&texts.buttons.cancel).clicked())
            })
            .inner
        });
        // The key that ends other popups begins a line of the notes.
        match shown.inner {
            (true, _) => Answer::So,
            (_, true) => Answer::Nothing,
            _ if ctx.input(|input| input.key_pressed(Key::Escape)) => Answer::Nothing,
            _ => Answer::Open,
        }
    }

    fn choose_paper(&mut self, ui: &mut egui::Ui, words: &HeadingTexts) {
        Grid::new("paper").num_columns(2).show(ui, |ui| {
            let title = ui.label(&words.paper).id;
            let known = (0..Frame::PAPERS.len()).map(Paper::Known);
            ComboBox::from_id_salt("paper")
                // So that all of them are seen at once.
                .height(400.0)
                .selected_text(self.paper.name(words))
                .show_ui(ui, |ui| {
                    for paper in std::iter::once(Paper::None)
                        .chain(known)
                        .chain([Paper::Own])
                    {
                        ui.selectable_value(&mut self.paper, paper, paper.name(words));
                    }
                })
                .response
                .labelled_by(title);
            ui.end_row();
        });
        match self.paper {
            Paper::Known(_) => {
                ui.checkbox(&mut self.is_upright, &words.upright);
            }
            Paper::Own => {
                self.own.show(ui, "own size");
            }
            Paper::None => {}
        }
        if let Some(is_for_all) = &mut self.is_for_all {
            ui.checkbox(is_for_all, &words.for_all);
        }
    }

    fn size(&self, texts: &Texts) -> Result<Option<Size>, String> {
        Ok(match self.paper {
            Paper::None => None,
            Paper::Known(number) => {
                let Size { width, height } = Frame::PAPERS[number].1;
                Some(match self.is_upright {
                    true => Size {
                        width: height,
                        height: width,
                    },
                    false => Size { width, height },
                })
            }
            Paper::Own => {
                let mut form = self.own.read(texts);
                let (width, height) = (form.size()?, form.size()?);
                Some(Size { width, height })
            }
        })
    }

    fn heading(&self, texts: &Texts) -> Heading {
        let mut form = self.heading.read(texts);
        let mut text = || form.text().trim().to_string();
        Heading {
            title: text(),
            company: text(),
            revision: text(),
            date: text(),
            notes: form.lines(),
        }
    }
}

impl NovaApp {
    /// Asks for the paper of the sheets and what is in their title block.
    pub(crate) fn ask_for_paper(&mut self) {
        self.commit_fields();
        if let Some(document) = &self.document {
            let papering = Papering::new(&document.editor, &self.texts);
            self.here.dialog = Some(Dialog::Heading(Box::new(papering)));
        }
    }

    /// Shows the popup that asks for it, and does what was chosen.
    pub(super) fn heading_dialog(&mut self, ctx: &egui::Context, mut papering: Box<Papering>) {
        let texts = Arc::clone(&self.texts);
        match papering.show(ctx, &texts) {
            Answer::Open => {}
            Answer::Nothing => return,
            Answer::So => match self.set_paper(&papering, &texts) {
                Ok(()) => return,
                Err(error) => papering.error = Some(error),
            },
        }
        self.here.dialog = Some(Dialog::Heading(papering));
    }

    fn set_paper(&mut self, papering: &Papering, texts: &Texts) -> Result<(), String> {
        let (size, heading) = (papering.size(texts)?, papering.heading(texts));
        let Some(editor) = self.editor_mut() else {
            return Ok(());
        };
        let sheets = editor
            .project()
            .schematic
            .sheets
            .iter()
            .map(|sheet| sheet.id);
        let ids: Vec<Id> = match papering.is_for_all {
            Some(true) => sheets.collect(),
            _ => vec![papering.sheet],
        };
        (editor.set_paper(&ids, size, heading)).map_err(|error| error.to_string())
    }
}
