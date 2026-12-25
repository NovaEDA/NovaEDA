//! The popup that shows what the board lacks of the schematic.

use eframe::egui::{self, Button, Key, ScrollArea};
use nova_core::Project;
use nova_layout::{BoardItem, BoardUpdate, UpdateOptions, update_board};

use crate::app::{Dialog, NovaApp};
use crate::language::Texts;

/// What is to be done, and how the user wants it.
#[derive(Debug)]
pub(crate) struct Updating {
    options: UpdateOptions,
    update: BoardUpdate,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
pub(crate) enum Updated {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// It is to be done.
    So,
}

impl Updating {
    fn new(project: &Project) -> Self {
        let options = UpdateOptions {
            removes: true,
            keeps_footprints: false,
        };
        Updating {
            options,
            update: update_board(project, options),
        }
    }

    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        texts: &Texts,
        project: &Project,
    ) -> Updated {
        let words = &texts.update;
        let modal = egui::Modal::new(egui::Id::unique("update"));
        let shown = modal.show(ctx, |ui| {
            ui.set_width(520.0);
            ui.heading(&words.title);
            ui.add_space(4.0);
            let before = self.options;
            ui.checkbox(&mut self.options.removes, &words.removes);
            ui.checkbox(&mut self.options.keeps_footprints, &words.keeps_footprints);
            if self.options != before {
                self.update = update_board(project, self.options);
            }
            ui.separator();
            self.lines(ui, words);
            ui.separator();
            ui.horizontal(|ui| {
                let update = Button::new(&words.update);
                let so = ui.add_enabled(self.is_needed(), update).clicked();
                (so, ui.button(&texts.buttons.cancel).clicked())
            })
            .inner
        });
        let (so, cancel) = shown.inner;
        if cancel || ctx.input(|i| i.key_pressed(Key::Escape)) {
            Updated::Nothing
        } else if so || (self.is_needed() && ctx.input(|i| i.key_pressed(Key::Enter))) {
            Updated::So
        } else {
            Updated::Open
        }
    }

    fn is_needed(&self) -> bool {
        self.update.step.is_some()
    }

    /// What is done, and below that what cannot be.
    fn lines(&self, ui: &mut egui::Ui, words: &crate::language::UpdateTexts) {
        let BoardUpdate {
            changes, problems, ..
        } = &self.update;
        match changes.len() {
            0 if !self.is_needed() => ui.label(&words.nothing),
            1 => ui.strong(&words.one),
            count => ui.strong(words.many.replace("{count}", &count.to_string())),
        };
        let height = ui.text_style_height(&egui::TextStyle::Body);
        let lines = changes.len() + problems.len();
        ScrollArea::vertical()
            .max_height(320.0)
            .auto_shrink([false, true])
            .show_rows(ui, height, lines, |ui, rows| {
                for row in rows {
                    match changes.get(row) {
                        Some(change) => ui.label(&change.what),
                        None => {
                            let color = ui.visuals().warn_fg_color;
                            ui.colored_label(color, &problems[row - changes.len()])
                        }
                    };
                }
            });
    }
}

impl NovaApp {
    /// Shows what the board lacks of the schematic.
    pub(super) fn ask_to_update(&mut self) {
        self.commit_fields();
        if let Some(editor) = self.editor() {
            let updating = Updating::new(editor.project());
            self.dialog = Some(Dialog::Update(Box::new(updating)));
        }
    }

    /// Brings the board up to date and shows what is new on it.
    pub(crate) fn update_board(&mut self, updating: Updating) {
        self.show_board(true);
        let BoardUpdate { step, added, .. } = updating.update;
        self.change_board(|_, _| step);
        if let Some(page) = &mut self.board
            && !added.is_empty()
        {
            page.editor.select(added.into_iter().map(BoardItem::Object));
            page.view.fit_pending = true;
        }
    }
}
