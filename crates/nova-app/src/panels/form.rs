//! Values that are typed in the panel on the right, one in each row.

use std::fmt::Debug;
use std::hash::Hash;

use eframe::egui::{self, ComboBox, Grid};
use nova_core::units::{format_deg, format_mm, parse_deg, parse_length, parse_mm};
use nova_core::{Align, Contour, Point, Text};

use super::{Edited, text_field};
use crate::language::Texts;

/// Where a text can be beside its position, in the order they are listed.
const ALIGNS: [Align; 3] = [Align::Left, Align::Middle, Align::Right];

/// How many corners of a polygon are listed.
const MOST_CORNERS: usize = 32;

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Text { text: String, hint: String },
    Choice { names: Vec<String>, chosen: usize },
    Flag(bool),
}

/// Named values, as they are typed. What puts them there reads them again in
/// the same order.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Rows(Vec<(String, Value)>);

impl Rows {
    pub(crate) fn text(&mut self, title: &str, text: impl Into<String>) {
        self.hinted(title, text, "");
    }

    /// A text with what holds if it is empty.
    pub(crate) fn hinted(&mut self, title: &str, text: impl Into<String>, hint: &str) {
        let value = Value::Text {
            text: text.into(),
            hint: hint.to_string(),
        };
        self.0.push((title.to_string(), value));
    }

    pub(crate) fn length(&mut self, title: &str, length: i64) {
        self.text(title, format_mm(length));
    }

    pub(crate) fn point(&mut self, x: &str, y: &str, point: Point) {
        self.length(x, point.x);
        self.length(y, point.y);
    }

    /// An angle in millidegrees.
    pub(crate) fn angle(&mut self, title: &str, angle: u32) {
        self.text(title, format_deg(angle));
    }

    /// One of a few.
    pub(crate) fn choice<'n, T: PartialEq>(
        &mut self,
        title: &str,
        value: &T,
        choices: &[T],
        name: impl Fn(&T) -> &'n str,
    ) {
        let names = choices.iter().map(|choice| name(choice).to_string());
        let value = Value::Choice {
            names: names.collect(),
            chosen: (choices.iter().position(|choice| choice == value)).unwrap_or_default(),
        };
        self.0.push((title.to_string(), value));
    }

    pub(crate) fn flag(&mut self, title: &str, flag: bool) {
        self.0.push((title.to_string(), Value::Flag(flag)));
    }

    /// The first corners of a line.
    pub(crate) fn corners(&mut self, contour: &Contour) {
        for (index, corner) in contour.corners.iter().take(MOST_CORNERS).enumerate() {
            let number = index + 1;
            self.point(&format!("X{number}"), &format!("Y{number}"), corner.at);
        }
    }

    /// Everything about a text.
    pub(crate) fn written(&mut self, text: &Text, texts: &Texts) {
        let words = &texts.values;
        self.text(&words.text, &*text.text);
        self.point("X", "Y", text.at);
        self.length(&words.size, text.size);
        self.choice(&words.align, &text.align, &ALIGNS, |align| match align {
            Align::Left => &words.left,
            Align::Middle => &words.middle,
            Align::Right => &words.right,
        });
        self.angle(&words.turn, text.turn);
    }

    /// Shows them. `of` is what they are of, so that one thing never takes
    /// what was typed for another.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, of: impl Hash + Debug + Copy) -> Edited {
        // One grid for each set of values, as it keeps the widths of its
        // columns.
        let titles: Vec<&String> = self.0.iter().map(|(title, _)| title).collect();
        let grid = Grid::new(("values", &titles)).num_columns(2);
        grid.show(ui, |ui| {
            let mut edited = Edited::default();
            for (title, value) in &mut self.0 {
                edited.add(match value {
                    Value::Text { text, hint } => text_field(ui, of, title, text, hint),
                    Value::Choice { names, chosen } => choose(ui, title, names, chosen),
                    Value::Flag(flag) => {
                        let title = ui.label(title.as_str()).id;
                        let changed = ui.checkbox(flag, "").labelled_by(title).changed();
                        ui.end_row();
                        Edited::at_once(changed)
                    }
                });
            }
            edited
        })
        .inner
    }

    /// Reads them from the first one on.
    pub(crate) fn read<'r>(&'r self, texts: &'r Texts) -> Reader<'r> {
        Reader {
            rows: self.0.iter(),
            texts,
        }
    }
}

fn choose(ui: &mut egui::Ui, title: &str, names: &[String], chosen: &mut usize) -> Edited {
    let title_id = ui.label(title).id;
    let before = *chosen;
    ComboBox::from_id_salt(title)
        .selected_text(names.get(*chosen).map_or("", String::as_str))
        .show_ui(ui, |ui| {
            for (index, name) in names.iter().enumerate() {
                ui.selectable_value(chosen, index, name);
            }
        })
        .response
        .labelled_by(title_id);
    ui.end_row();
    Edited::at_once(*chosen != before)
}

/// Reads [`Rows`] in the order in which they were put there.
#[derive(Debug)]
pub(crate) struct Reader<'r> {
    rows: std::slice::Iter<'r, (String, Value)>,
    texts: &'r Texts,
}

impl Reader<'_> {
    /// The text without the space around it.
    pub(crate) fn text(&mut self) -> &str {
        match self.rows.next() {
            Some((_, Value::Text { text, .. })) => text.trim(),
            _ => "",
        }
    }

    /// The text, if there is any.
    pub(crate) fn given(&mut self) -> Option<String> {
        let text = self.text();
        (!text.is_empty()).then(|| text.to_string())
    }

    /// A length, which is in millimeters if it has no unit.
    pub(crate) fn length(&mut self) -> Result<i64, String> {
        let text = self.text().to_string();
        let found = parse_length(&text).or_else(|| parse_mm(&format!("{text}mm")));
        found.ok_or_else(|| self.texts.values.no_length.replace("{text}", &text))
    }

    /// A length of more than nothing.
    pub(crate) fn size(&mut self) -> Result<i64, String> {
        match self.length()? {
            length if length > 0 => Ok(length),
            _ => Err(self.texts.values.no_size.clone()),
        }
    }

    pub(crate) fn point(&mut self) -> Result<Point, String> {
        Ok(Point {
            x: self.length()?,
            y: self.length()?,
        })
    }

    /// An angle, which is in degrees if it has no unit.
    pub(crate) fn angle(&mut self) -> Result<u32, String> {
        let text = self.text().to_string();
        let found = parse_deg(&text).or_else(|| parse_deg(&format!("{text}deg")));
        found.ok_or_else(|| self.texts.values.no_angle.replace("{text}", &text))
    }

    pub(crate) fn choice<T: Clone>(&mut self, choices: &[T]) -> T {
        let chosen = match self.rows.next() {
            Some((_, Value::Choice { chosen, .. })) => *chosen,
            _ => 0,
        };
        choices[chosen.min(choices.len() - 1)].clone()
    }

    pub(crate) fn flag(&mut self) -> bool {
        matches!(self.rows.next(), Some((_, Value::Flag(true))))
    }

    /// The line with the corners that were listed.
    pub(crate) fn corners(&mut self, contour: &Contour) -> Result<Contour, String> {
        let mut contour = contour.clone();
        for corner in contour.corners.iter_mut().take(MOST_CORNERS) {
            corner.at = self.point()?;
        }
        Ok(contour)
    }

    pub(crate) fn written(&mut self) -> Result<Text, String> {
        let text = self.text().to_string();
        if text.is_empty() {
            return Err(self.texts.values.no_text.clone());
        }
        Ok(Text {
            text,
            at: self.point()?,
            size: self.size()?,
            align: self.choice(&ALIGNS),
            turn: self.angle()?,
        })
    }
}
