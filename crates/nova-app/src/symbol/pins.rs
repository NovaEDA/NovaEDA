//! The popup with all pins of a symbol in a table.

use eframe::egui::{self, ComboBox, Event, Key, Popup, ScrollArea, TextEdit, Vec2};
use nova_core::{Direction, PinKind, next_pin_number};
use nova_schematic::{PinLine, SymbolEditor, read_pin_lines};

use super::fields::DIRECTIONS;
use crate::app::{Dialog, NovaApp, Page};
use crate::details::{PIN_KINDS, type_name};
use crate::language::{SymbolTexts, Texts};
use crate::popup::popup;

/// The widths of the columns: the number, the name, the type and the side.
const WIDTHS: [f32; 4] = [64.0, 190.0, 130.0, 90.0];

/// The pins as far as they were typed.
#[derive(Debug)]
pub(crate) struct PinTable {
    lines: Vec<PinLine>,
    /// The numbers of the pins of other units, which no line can have.
    beside: Vec<String>,
    /// Whether the last one was just added, and is to be named.
    is_new: bool,
    /// Why the symbol cannot have them.
    pub error: Option<String>,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
pub(crate) enum Typed {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// The symbol is to have these pins.
    So,
}

impl PinTable {
    fn new(editor: &SymbolEditor) -> Self {
        PinTable {
            lines: editor.pin_lines(),
            beside: (editor.pins_beside().map(|pin| pin.number.clone())).collect(),
            is_new: false,
            error: None,
        }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Typed {
        self.take_pasted(ctx);
        // A list that is open takes the keys itself, and is closed by them.
        let has_list = Popup::is_any_open(ctx);
        let words = &texts.symbol;
        let shown = popup(ctx, "pins", |ui| {
            let room = ui.ctx().content_rect().size() - Vec2::splat(80.0);
            ui.set_width(room.x.min(600.0));
            ui.heading(&words.all_pins);
            ui.weak(&words.paste);
            ui.add_space(4.0);
            self.table(ui, texts, room.y.min(560.0) - 150.0);
            if ui.button(&words.new_pin).clicked() {
                self.add();
            }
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
        let (so, cancel) = shown.inner;
        let has_key = |key| !has_list && ctx.input(|i| i.key_pressed(key));
        if cancel || has_key(Key::Escape) {
            Typed::Nothing
        } else if so || has_key(Key::Enter) {
            Typed::So
        } else {
            Typed::Open
        }
    }

    fn table(&mut self, ui: &mut egui::Ui, texts: &Texts, height: f32) {
        let words = &texts.symbol;
        let titles = &texts.details;
        let row = ui.spacing().interact_size.y;
        let size = |column: usize| Vec2::new(WIDTHS[column], row);
        let titles = [&titles.number, &titles.name, &titles.kind, &words.side];
        let titles = ui.horizontal(|ui| {
            let mut column = 0;
            titles.map(|title| {
                let layout = egui::Layout::left_to_right(egui::Align::Center);
                let title = |ui: &mut egui::Ui| {
                    ui.set_min_size(size(column));
                    ui.weak(title).id
                };
                let title = ui.allocate_ui_with_layout(size(column), layout, title);
                column += 1;
                title.inner
            })
        });
        let [number, name, kind, side] = titles.inner;
        let mut removed = None;
        let is_new = std::mem::take(&mut self.is_new);
        let mut area = ScrollArea::vertical()
            .id_salt("pin table")
            .auto_shrink([false, true])
            .max_height(height);
        if is_new {
            let line = row + ui.spacing().item_spacing.y;
            area = area.vertical_scroll_offset(line * self.lines.len() as f32);
        }
        let count = self.lines.len();
        area.show_rows(ui, row, count, |ui, rows| {
            for index in rows {
                let line = &mut self.lines[index];
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        let field =
                            TextEdit::singleline(&mut line.number).margin(Vec2::new(4., 2.));
                        ui.add_sized(size(0), field).labelled_by(number);
                        let text = line.name.get_or_insert_default();
                        let field = TextEdit::singleline(text).margin(Vec2::new(4., 2.));
                        let field = ui.add_sized(size(1), field).labelled_by(name);
                        if is_new && index + 1 == count {
                            field.request_focus();
                        }
                        let kinds = |kind: PinKind| type_name(kind, &texts.pin_types);
                        choose(ui, kind, WIDTHS[2], &mut line.kind, &PIN_KINDS, kinds);
                        let sides = |toward| side_name(toward, words);
                        choose(ui, side, WIDTHS[3], &mut line.toward, &DIRECTIONS, sides);
                        if ui.button(&words.remove).clicked() {
                            removed = Some(index);
                        }
                    });
                });
            }
        });
        if let Some(index) = removed {
            self.lines.remove(index);
        }
    }

    /// One more pin like the last one.
    fn add(&mut self) {
        let last = self.lines.last();
        let numbers = self.lines.iter().map(|line| &*line.number);
        let numbers = numbers.chain(self.beside.iter().map(String::as_str));
        self.lines.push(PinLine {
            number: next_pin_number(numbers),
            name: None,
            kind: last.map_or(PinKind::Passive, |line| line.kind),
            toward: last.map_or(Direction::Right, |line| line.toward),
        });
        self.is_new = true;
    }

    /// Takes over the lines of a table that is pasted. One line without tabs
    /// is left to the field that is being typed in.
    fn take_pasted(&mut self, ctx: &egui::Context) {
        let is_typing = ctx.text_edit_focused();
        let mut pasted = Vec::new();
        ctx.input_mut(|input| {
            input.events.retain(|event| match event {
                Event::Paste(text) if !is_typing || text.trim_end().contains(['\n', '\t']) => {
                    pasted.extend(read_pin_lines(text));
                    false
                }
                _ => true,
            });
        });
        for line in pasted {
            let known = self.lines.iter_mut();
            match known.into_iter().find(|known| known.number == line.number) {
                Some(known) => *known = line,
                None => self.lines.push(line),
            }
        }
    }
}

fn choose<'t, T: Copy + PartialEq>(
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

/// The side of the symbol on which a pin is that goes this way.
fn side_name(toward: Direction, words: &SymbolTexts) -> &str {
    match toward {
        Direction::Right => &words.left,
        Direction::Left => &words.right,
        Direction::Down => &words.top,
        Direction::Up => &words.bottom,
    }
}

impl NovaApp {
    /// Shows all pins of the open symbol in a table.
    pub(super) fn ask_for_pins(&mut self) {
        if let Some(editor) = self.symbol_editor() {
            self.here.dialog = Some(Dialog::Pins(PinTable::new(editor)));
        }
    }

    /// Gives the open symbol the pins of the table.
    pub(crate) fn set_pins(&mut self, table: &PinTable) -> Result<(), String> {
        let Some(Page::Symbol(page)) = &mut self.here.page else {
            return Ok(());
        };
        let given = |name: &String| (!name.trim().is_empty()).then(|| name.trim().to_string());
        let lines: Vec<PinLine> = (table.lines.iter())
            .map(|line| PinLine {
                number: line.number.trim().to_string(),
                name: line.name.as_ref().and_then(given),
                ..line.clone()
            })
            .collect();
        (page.editor.set_pins(&lines)).map_err(|error| error.to_string())
    }
}
