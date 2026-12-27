//! The popup for another project that is to be put into the open one.

use std::path::Path;
use std::sync::Arc;

use eframe::egui::{self, Grid, Key, ScrollArea, TextEdit};
use nova_schematic::Joining;

use super::pick;
use crate::Document;
use crate::app::{Dialog, NovaApp};
use crate::document::Piece;
use crate::language::{PieceTexts, Texts};
use crate::popup::popup;

/// How high the list of the parts that are others here can get.
const HIGHEST: f32 = 130.0;

/// How wide the name and the list to choose from are.
const WIDTH: f32 = 250.0;

/// Another project before it is put into the open one.
#[derive(Debug)]
pub(crate) struct Adding {
    piece: Piece,
    /// The parts whose names are those of other parts here.
    others: Vec<String>,
    how: Joining,
    has_board: bool,
    with_board: bool,
    error: Option<String>,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
enum Answer {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// It is to be added.
    So,
}

impl Adding {
    fn new(piece: Piece, own: &Document) -> Self {
        let has_board = !piece.project.board.parts.is_empty();
        Adding {
            others: piece.others(&own.editor.project().libraries),
            how: Joining {
                name: piece.project.name.clone(),
                as_block: true,
                ..Joining::default()
            },
            has_board,
            with_board: has_board,
            piece,
            error: None,
        }
    }

    /// How many parts and sheets there are of it.
    fn amount(&self, words: &PieceTexts) -> String {
        let schematic = &self.piece.project.schematic;
        let symbols = schematic.symbols.len().to_string();
        let sheets = schematic.sheets.len().to_string();
        (words.amount.replace("{parts}", &symbols)).replace("{sheets}", &sheets)
    }

    fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Answer {
        let words = &texts.pieces;
        let before = (self.how.clone(), self.with_board);
        let shown = popup(ctx, "piece", |ui| {
            ui.set_width(380.0);
            ui.heading(words.adding.replace("{name}", &self.piece.project.name));
            ui.weak(self.amount(words));
            ui.add_space(4.0);
            Grid::new("piece").num_columns(2).show(ui, |ui| {
                let title = ui.label(&words.name).id;
                let name = TextEdit::singleline(&mut self.how.name).desired_width(WIDTH);
                ui.add(name).labelled_by(title);
                ui.end_row();
                let title = ui.label(&words.sheets).id;
                pick(
                    ui,
                    title,
                    WIDTH,
                    &mut self.how.as_block,
                    &[true, false],
                    |one| {
                        if one {
                            &words.as_block
                        } else {
                            &words.on_sheet
                        }
                    },
                );
                ui.end_row();
            });
            ui.weak(match self.how.as_block {
                true => &words.block_hint,
                false => &words.sheet_hint,
            });
            if self.has_board {
                ui.checkbox(&mut self.with_board, &words.with_board);
            }
            if !self.others.is_empty() {
                ui.separator();
                ui.label(&words.others);
                let list = ScrollArea::vertical().max_height(HIGHEST);
                list.show(ui, |ui| {
                    for name in &self.others {
                        ui.weak(name);
                    }
                });
            }
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                let so = ui.button(&words.add).clicked();
                (so, ui.button(&texts.buttons.cancel).clicked())
            })
            .inner
        });
        if before != (self.how.clone(), self.with_board) {
            self.error = None;
        }
        let is_pressed = |key| ctx.input(|input| input.key_pressed(key));
        match shown.inner {
            (true, _) => Answer::So,
            (_, true) => Answer::Nothing,
            _ if is_pressed(Key::Escape) => Answer::Nothing,
            _ if is_pressed(Key::Enter) => Answer::So,
            _ => Answer::Open,
        }
    }
}

impl NovaApp {
    /// Reads another project and asks how it is to be put into the open one.
    pub fn add_project(&mut self, path: &Path) {
        self.commit_fields();
        let Some(document) = &self.document else {
            return;
        };
        match Piece::read(path) {
            Ok(piece) => {
                let adding = Adding::new(piece, document);
                self.here.dialog = Some(Dialog::Piece(Box::new(adding)));
            }
            Err(error) => self.report(error),
        }
    }

    /// Shows the popup that asks how another project is added, and adds it.
    pub(super) fn piece_dialog(&mut self, ctx: &egui::Context, mut adding: Box<Adding>) {
        let texts = Arc::clone(&self.texts);
        match adding.show(ctx, &texts) {
            Answer::Open => {}
            Answer::Nothing => return,
            Answer::So => match self.add_piece(&mut adding) {
                Ok(()) => return,
                Err(error) => adding.error = Some(error),
            },
        }
        self.here.dialog = Some(Dialog::Piece(adding));
    }

    fn add_piece(&mut self, adding: &mut Adding) -> Result<(), String> {
        adding.how.at = self.view.middle();
        let Some(document) = &mut self.document else {
            return Ok(());
        };
        document.join(&adding.piece, &adding.how, adding.with_board)?;
        // The list of the parts to place has those that came along.
        self.catalog = None;
        let words = &self.texts.pieces;
        let added = match adding.with_board {
            true => &words.added_with_board,
            false => &words.added,
        };
        self.here.message = added.replace("{name}", &adding.piece.project.name);
        self.bring_selected();
        Ok(())
    }

    /// Saves what is selected on the sheet as a project in a new folder.
    pub fn save_selected(&mut self, folder: &Path) {
        self.commit_fields();
        let Some(document) = &self.document else {
            return;
        };
        match document.save_selected(folder) {
            Ok(()) => {
                let folder = folder.display().to_string();
                self.here.message = self.texts.files.wrote.replace("{file}", &folder);
            }
            Err(error) => self.report(error),
        }
    }
}
