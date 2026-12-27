//! Values that are typed in the panel on the right, one in each row.

use std::fmt::Debug;
use std::hash::Hash;

use eframe::egui::{self, ComboBox, Grid, Key, KeyboardShortcut, Modifiers, ScrollArea};
use nova_core::units::{format_deg, format_mm, parse_deg, parse_length, parse_mm};
use nova_core::{Align, Contour, Point, Text};

use super::{Edited, text_field};
use crate::language::Texts;

/// Where a text can be beside its position, in the order they are listed.
const ALIGNS: [Align; 3] = [Align::Left, Align::Middle, Align::Right];

/// The grids there are to choose from, in nanometers.
const GRIDS: [i64; 10] = [
    2_540_000, 1_270_000, 1_000_000, 500_000, 250_000, 100_000, 50_000, 25_000, 10_000, 1_000,
];

/// How many corners of a polygon are listed.
const MOST_CORNERS: usize = 32;

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Text {
        text: String,
        hint: String,
    },
    /// A text that can have several lines.
    Written {
        text: String,
        /// How a line is begun.
        hint: String,
    },
    /// Several texts, one in each line.
    Lines {
        text: String,
        hint: String,
    },
    Choice {
        names: Vec<String>,
        chosen: usize,
    },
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

    /// Any number of texts, one in each line.
    pub(crate) fn lines(&mut self, title: &str, text: String, hint: &str) {
        let hint = hint.to_string();
        self.0
            .push((title.to_string(), Value::Lines { text, hint }));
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
        let written = Value::Written {
            text: text.text.clone(),
            hint: words.new_line.clone(),
        };
        self.0.push((words.text.clone(), written));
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
                    Value::Written { text, hint } => text_area(ui, of, title, text, hint),
                    Value::Lines { text, hint } => text_lines(ui, of, title, text, hint),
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

/// A named text that can have several lines. The key that leaves any other
/// field leaves this one too; `hint` says which one begins a line.
fn text_area(
    ui: &mut egui::Ui,
    of: impl Hash + Debug,
    title: &str,
    text: &mut String,
    hint: &str,
) -> Edited {
    let title = ui.label(title).id;
    let field = egui::TextEdit::multiline(text)
        .id_salt((of, title))
        .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
        .desired_rows(1)
        .desired_width(f32::INFINITY);
    let field = ui.add(field).labelled_by(title).on_hover_text(hint);
    ui.end_row();
    let is_pressed = |key| ui.input(|input| input.key_pressed(key) && !input.modifiers.shift);
    let is_entered = field.has_focus() && is_pressed(Key::Enter);
    if is_entered {
        field.surrender_focus();
    }
    let done = is_entered || field.lost_focus();
    Edited {
        typed: field.changed(),
        done,
        given_up: done && is_pressed(Key::Escape),
    }
}

/// Several named texts, one below the other.
fn text_lines(
    ui: &mut egui::Ui,
    of: impl Hash + Debug,
    title: &str,
    text: &mut String,
    hint: &str,
) -> Edited {
    let title = ui.label(title).id;
    let field = egui::TextEdit::multiline(text).id_salt((of, title));
    let field = field.hint_text(hint).desired_width(f32::INFINITY);
    let area = ScrollArea::vertical().id_salt(title).max_height(140.0);
    let field = area.show(ui, |ui| ui.add(field).labelled_by(title)).inner;
    ui.end_row();
    Edited {
        typed: field.changed(),
        done: field.lost_focus(),
        given_up: false,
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

/// A list to choose one of. `title` is the label that says what it is.
pub(crate) fn pick<'t, T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    title: egui::Id,
    width: f32,
    value: &mut T,
    choices: &[T],
    name: impl Fn(T) -> &'t str,
) {
    ComboBox::from_id_salt(title)
        .width(width)
        .selected_text(name(*value))
        .show_ui(ui, |ui| {
            for choice in choices {
                ui.selectable_value(value, *choice, name(*choice));
            }
        })
        .response
        .labelled_by(title);
}

/// A list of grids. Returns the one that was chosen.
pub(crate) fn choose_grid(ui: &mut egui::Ui, title: &str, present: i64) -> Option<i64> {
    // With a space before the unit, for reading.
    let name = |grid: i64| format_mm(grid).replace("mm", " mm");
    let title = ui.label(title).id;
    let mut chosen = None;
    ComboBox::from_id_salt("grid")
        .width(76.0)
        .selected_text(name(present))
        .show_ui(ui, |ui| {
            for grid in GRIDS {
                if ui.selectable_label(grid == present, name(grid)).clicked() {
                    chosen = Some(grid);
                }
            }
        })
        .response
        .labelled_by(title);
    chosen
}

/// The values of a thing that is drawn, or of the whole drawing, while they
/// are edited.
#[derive(Debug)]
pub(crate) struct Values<I> {
    /// The state of the drawing they were read from, and the thing.
    of: Option<(u64, Option<I>)>,
    rows: Rows,
    /// Whether something was typed that is not yet in the drawing.
    typed: bool,
}

impl<I> Default for Values<I> {
    fn default() -> Self {
        Values {
            of: None,
            rows: Rows::default(),
            typed: false,
        }
    }
}

impl<I: Copy + PartialEq + Hash + Debug> Values<I> {
    /// Whether they are of this thing, or with `None` of the whole.
    pub(crate) fn is_of(&self, thing: Option<I>) -> bool {
        self.of.is_some_and(|(_, of)| of == thing)
    }

    /// Shows the values of a thing of the drawing in this state. `read` gives
    /// them, unless they are here already. Returns whether what was typed is
    /// to be put into the drawing now.
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        revision: u64,
        thing: Option<I>,
        read: impl FnOnce() -> Rows,
    ) -> bool {
        let of = Some((revision, thing));
        if self.of != of {
            self.of = of;
            self.typed = false;
            self.rows = read();
        }
        let edited = self.rows.show(ui, thing);
        self.typed |= edited.typed;
        if edited.given_up {
            self.of = None;
            self.typed = false;
        }
        edited.done && !edited.given_up
    }

    /// What was typed and what it is of, unless nothing was. After this they
    /// are read again, even if the drawing cannot be changed like that.
    pub(crate) fn take(&mut self, revision: u64) -> Option<(Option<I>, &Rows)> {
        if !std::mem::take(&mut self.typed) {
            return None;
        }
        let (of, thing) = self.of.take()?;
        (of == revision).then_some((thing, &self.rows))
    }
}

/// Reads a length, which is in millimeters if it has no unit.
pub(crate) fn read_length(text: &str, texts: &Texts) -> Result<i64, String> {
    let found = parse_length(text).or_else(|| parse_mm(&format!("{text}mm")));
    found.ok_or_else(|| texts.values.no_length.replace("{text}", text))
}

fn read_angle(text: &str, texts: &Texts) -> Result<u32, String> {
    let found = parse_deg(text).or_else(|| parse_deg(&format!("{text}deg")));
    found.ok_or_else(|| texts.values.no_angle.replace("{text}", text))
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
            Some((_, Value::Text { text, .. } | Value::Written { text, .. })) => text.trim(),
            _ => "",
        }
    }

    /// The text, if there is any.
    pub(crate) fn given(&mut self) -> Option<String> {
        let text = self.text();
        (!text.is_empty()).then(|| text.to_string())
    }

    /// The texts of the lines that are not empty.
    pub(crate) fn lines(&mut self) -> Vec<String> {
        let text = match self.rows.next() {
            Some((_, Value::Lines { text, .. })) => text,
            _ => "",
        };
        let lines = text.lines().map(str::trim);
        let lines = lines.filter(|line| !line.is_empty());
        lines.map(String::from).collect()
    }

    /// A length, which is in millimeters if it has no unit.
    pub(crate) fn length(&mut self) -> Result<i64, String> {
        let texts = self.texts;
        read_length(self.text(), texts)
    }

    /// A length of more than nothing.
    pub(crate) fn size(&mut self) -> Result<i64, String> {
        let length = self.length()?;
        self.is_more(length)
    }

    /// The same, or none if nothing is typed.
    pub(crate) fn size_if_given(&mut self) -> Result<Option<i64>, String> {
        let Some(text) = self.given() else {
            return Ok(None);
        };
        self.is_more(read_length(&text, self.texts)?).map(Some)
    }

    /// The length, if it is more than nothing.
    pub(crate) fn is_more(&self, length: i64) -> Result<i64, String> {
        match length > 0 {
            true => Ok(length),
            false => Err(self.texts.values.no_size.clone()),
        }
    }

    /// A length that can be nothing.
    pub(crate) fn gap(&mut self) -> Result<i64, String> {
        match self.length()? {
            length if length >= 0 => Ok(length),
            _ => Err(self.texts.values.no_gap.clone()),
        }
    }

    /// The same, or none if nothing is typed.
    pub(crate) fn gap_if_given(&mut self) -> Result<Option<i64>, String> {
        let Some(text) = self.given() else {
            return Ok(None);
        };
        match read_length(&text, self.texts)? {
            length if length >= 0 => Ok(Some(length)),
            _ => Err(self.texts.values.no_gap.clone()),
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
        read_angle(&text, self.texts)
    }

    /// The same, or none if nothing is typed.
    pub(crate) fn angle_if_given(&mut self) -> Result<Option<u32>, String> {
        let text = self.given();
        text.map(|text| read_angle(&text, self.texts)).transpose()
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
