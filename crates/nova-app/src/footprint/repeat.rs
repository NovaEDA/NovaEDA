//! The popup that asks how often to repeat what is selected.

use eframe::egui::{self, Key};
use nova_core::Point;

use crate::language::Texts;
use crate::panels::Rows;

/// How often and how far apart, as far as it was typed.
#[derive(Debug, Default)]
pub(crate) struct Repeat {
    rows: Option<Rows>,
    /// Why it cannot be done.
    pub error: Option<String>,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
pub(crate) enum Repeated {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// It is to be done as it was typed.
    So,
}

impl Repeat {
    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Repeated {
        let words = &texts.footprint;
        let rows = self.rows.get_or_insert_with(|| {
            let mut rows = Rows::default();
            rows.text(&words.columns, "2");
            rows.text(&words.rows, "1");
            rows.length(&words.column_pitch, 1_270_000);
            rows.length(&words.row_pitch, 1_270_000);
            rows
        });
        let modal = egui::Modal::new(egui::Id::unique("repeat"));
        let shown = modal.show(ctx, |ui| {
            ui.set_width(280.0);
            ui.heading(&words.repeat);
            ui.add_space(4.0);
            rows.show(ui, "repeat");
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                let so = ui.button(&words.repeat).clicked();
                (so, ui.button(&texts.buttons.cancel).clicked())
            })
            .inner
        });
        let (so, cancel) = shown.inner;
        if cancel || ctx.input(|i| i.key_pressed(Key::Escape)) {
            Repeated::Nothing
        } else if so || ctx.input(|i| i.key_pressed(Key::Enter)) {
            Repeated::So
        } else {
            Repeated::Open
        }
    }

    /// The numbers of columns and rows, and how far each is from the next.
    pub(super) fn read(&self, texts: &Texts) -> Result<(usize, usize, Point), String> {
        let Some(rows) = &self.rows else {
            return Ok((1, 1, Point::default()));
        };
        let mut form = rows.read(texts);
        let mut count = || {
            let text = form.text().to_string();
            let found = text.parse().ok().filter(|count| *count > 0);
            found.ok_or_else(|| texts.footprint.no_count.replace("{text}", &text))
        };
        let (columns, rows) = (count()?, count()?);
        Ok((columns, rows, form.point()?))
    }
}
