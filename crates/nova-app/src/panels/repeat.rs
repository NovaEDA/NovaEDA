//! The popup that asks how often to repeat what is selected, or where to put
//! the selected parts.

use eframe::egui::{self, Key};
use nova_core::{Array, Point};

use super::Rows;
use crate::language::Texts;
use crate::popup::popup;

/// What there is to choose, and what is there to begin with.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Offer {
    pub columns: usize,
    pub rows: usize,
    pub pitch: Point,
    /// What can be put around a point begins with this one.
    pub center: Option<Point>,
    /// How many parts are selected. Several can be put there themselves.
    pub parts: usize,
    /// Whether nothing but parts is selected.
    pub is_all_parts: bool,
}

/// How often and how far apart, as far as it was typed.
#[derive(Debug)]
pub(crate) struct Repeat {
    offer: Offer,
    /// Whether the parts themselves are put there, and not copies.
    is_moved: bool,
    is_circle: bool,
    /// The values of the columns and rows, and those of the circle.
    typed: Option<[Rows; 2]>,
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

/// What was typed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wanted {
    pub array: Array,
    /// Whether the selected parts are put there themselves.
    pub is_moved: bool,
}

impl Repeat {
    pub(crate) fn new(offer: Offer) -> Self {
        Repeat {
            offer,
            is_moved: offer.parts > 1 && offer.is_all_parts,
            is_circle: false,
            typed: None,
            error: None,
        }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Repeated {
        let words = &texts.repeat;
        let offer = self.offer;
        let typed =
            (self.typed).get_or_insert_with(|| [grid(&offer, texts), circle(&offer, texts)]);
        let shown = popup(ctx, "repeat", |ui| {
            ui.set_width(300.0);
            ui.heading(&words.title);
            ui.add_space(4.0);
            if offer.parts > 1 {
                ui.radio_value(&mut self.is_moved, true, &words.arrange);
                ui.radio_value(&mut self.is_moved, false, &words.copy);
                ui.separator();
            }
            if offer.center.is_some() {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.is_circle, false, &words.grid);
                    ui.radio_value(&mut self.is_circle, true, &words.circle);
                });
            }
            typed[usize::from(self.is_circle)].show(ui, "repeat");
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                let so = match self.is_moved {
                    true => &words.put,
                    false => &words.title,
                };
                let so = ui.button(so).clicked();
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

    pub(crate) fn read(&self, texts: &Texts) -> Result<Wanted, String> {
        let fresh;
        let typed = match &self.typed {
            Some(typed) => typed,
            None => {
                fresh = [grid(&self.offer, texts), circle(&self.offer, texts)];
                &fresh
            }
        };
        let mut form = typed[usize::from(self.is_circle)].read(texts);
        let count = |text: &str| {
            let found = text.parse().ok().filter(|count| *count > 0);
            found.ok_or_else(|| texts.repeat.no_count.replace("{text}", text))
        };
        let array = match self.is_circle {
            false => Array::Grid {
                columns: count(form.text())?,
                rows: count(form.text())?,
                pitch: form.point()?,
            },
            true => Array::Circle {
                count: count(form.text())?,
                center: form.point()?,
                step: form.angle_if_given()?,
                turns: form.flag(),
            },
        };
        Ok(Wanted {
            array,
            is_moved: self.is_moved,
        })
    }
}

fn grid(offer: &Offer, texts: &Texts) -> Rows {
    let words = &texts.repeat;
    let mut rows = Rows::default();
    rows.text(&words.columns, offer.columns.to_string());
    rows.text(&words.rows, offer.rows.to_string());
    rows.point(&words.column_pitch, &words.row_pitch, offer.pitch);
    rows
}

fn circle(offer: &Offer, texts: &Texts) -> Rows {
    let words = &texts.repeat;
    let mut rows = Rows::default();
    rows.text(&words.count, offer.parts.max(4).to_string());
    let center = offer.center.unwrap_or_default();
    rows.point(&words.center_x, &words.center_y, center);
    rows.hinted(&words.angle, "", &words.all_around);
    rows.flag(&words.turns, true);
    rows
}
