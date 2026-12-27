//! The popup that asks how to number the parts by where they are.

use eframe::egui::{self, Button, Key, ScrollArea};
use nova_core::{Id, Project, Renumbering, Sweep};
use nova_layout::BoardEditor;

use crate::app::{Dialog, NovaApp};
use crate::language::Texts;
use crate::panels::Rows;
use crate::popup::popup;

/// How far parts of one row can be off to begin with, `1mm`.
const TOGETHER: i64 = 1_000_000;

/// How to number, as far as it was chosen.
#[derive(Debug)]
pub(crate) struct Numbering {
    sweep: Sweep,
    /// How many parts are selected.
    selected: usize,
    is_selected_only: bool,
    typed: Option<Rows>,
    /// What parts get, and what that was found for.
    names: Vec<(Id, String)>,
    asked: Option<(Renumbering, bool)>,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
enum Numbered {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// It is to be done.
    So,
}

impl Numbering {
    fn new(selected: usize) -> Self {
        Numbering {
            sweep: Sweep::Rows,
            selected,
            is_selected_only: selected > 1,
            typed: None,
            names: Vec::new(),
            asked: None,
        }
    }

    fn show(
        &mut self,
        ctx: &egui::Context,
        texts: &Texts,
        project: &Project,
        editor: &BoardEditor,
    ) -> Numbered {
        let words = &texts.numbering;
        let shown = popup(ctx, "numbering", |ui| {
            ui.set_width(340.0);
            ui.heading(&words.title);
            ui.weak(&words.symbols_too);
            ui.add_space(4.0);
            ui.radio_value(&mut self.sweep, Sweep::Rows, &words.rows);
            ui.radio_value(&mut self.sweep, Sweep::Columns, &words.columns);
            if self.selected > 0 {
                let count = self.selected.to_string();
                let only = words.only.replace("{count}", &count);
                ui.checkbox(&mut self.is_selected_only, only);
            }
            let typed = self.typed.get_or_insert_with(|| rows(texts));
            typed.show(ui, "numbering");
            ui.separator();
            let is_possible = match self.look(texts, project, editor) {
                Ok(()) => {
                    self.lines(ui, texts, project);
                    !self.names.is_empty()
                }
                Err(error) => {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                    false
                }
            };
            ui.separator();
            ui.horizontal(|ui| {
                let so = ui.add_enabled(is_possible, Button::new(&words.number));
                let is_so = so.clicked()
                    || (is_possible && ctx.input(|input| input.key_pressed(Key::Enter)));
                (is_so, ui.button(&texts.buttons.cancel).clicked())
            })
            .inner
        });
        let (is_so, is_cancelled) = shown.inner;
        if is_cancelled || ctx.input(|input| input.key_pressed(Key::Escape)) {
            Numbered::Nothing
        } else if is_so {
            Numbered::So
        } else {
            Numbered::Open
        }
    }

    /// Finds what the parts get, if something else is asked for than before.
    fn look(
        &mut self,
        texts: &Texts,
        project: &Project,
        editor: &BoardEditor,
    ) -> Result<(), String> {
        let Some(typed) = &self.typed else {
            return Ok(());
        };
        let mut form = typed.read(texts);
        let number = |text: &str| {
            let found = text.parse().ok().filter(|number| *number > 0);
            found.ok_or_else(|| texts.repeat.no_count.replace("{text}", text))
        };
        let how = Renumbering {
            sweep: self.sweep,
            front: number(form.text())?,
            back: form.given().map(|text| number(&text)).transpose()?,
            together: form.gap()?,
        };
        let asked = Some((how, self.is_selected_only));
        if self.asked != asked {
            self.names = editor.renumbered(project, &how, self.is_selected_only);
            self.asked = asked;
        }
        Ok(())
    }

    /// Which parts get another reference.
    fn lines(&self, ui: &mut egui::Ui, texts: &Texts, project: &Project) {
        let words = &texts.numbering;
        match self.names.len() {
            0 => ui.label(&words.nothing),
            1 => ui.strong(&words.one),
            count => ui.strong(words.many.replace("{count}", &count.to_string())),
        };
        let height = ui.text_style_height(&egui::TextStyle::Body);
        ScrollArea::vertical()
            .max_height(200.0)
            .auto_shrink([false, true])
            .show_rows(ui, height, self.names.len(), |ui, rows| {
                for (id, new) in &self.names[rows] {
                    let old = project.board.parts.get(id);
                    let old = old.map_or("", |part| &part.reference);
                    ui.label(words.becomes.replace("{old}", old).replace("{new}", new));
                }
            });
    }
}

fn rows(texts: &Texts) -> Rows {
    let words = &texts.numbering;
    let mut rows = Rows::default();
    rows.text(&words.front, "1");
    rows.hinted(&words.back, "", &words.goes_on);
    rows.length(&words.together, TOGETHER);
    rows
}

impl NovaApp {
    /// Asks how to number the parts by where they are.
    pub(super) fn ask_to_number(&mut self) {
        let (Some(document), Some(page)) = (&self.document, &self.board) else {
            return;
        };
        let parts = &document.editor.project().board.parts;
        let selected = page.editor.selection().iter();
        let selected = selected.filter(|item| item.id().is_some_and(|id| parts.contains_key(&id)));
        let numbering = Numbering::new(selected.count());
        self.here.dialog = Some(Dialog::Numbering(Box::new(numbering)));
    }

    /// Goes on with asking, and numbers the parts if that is wanted.
    pub(crate) fn numbering_dialog(&mut self, ctx: &egui::Context, mut asking: Box<Numbering>) {
        let texts = std::sync::Arc::clone(&self.texts);
        let (Some(document), Some(page)) = (&self.document, &self.board) else {
            return;
        };
        match asking.show(ctx, &texts, document.editor.project(), &page.editor) {
            Numbered::Open => self.here.dialog = Some(Dialog::Numbering(asking)),
            Numbered::Nothing => {}
            Numbered::So => {
                self.change_board(|board, project| board.rename_parts(project, &asking.names));
            }
        }
    }
}
