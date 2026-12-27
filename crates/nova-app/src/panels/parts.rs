//! The popup with what is written about all parts, in a table.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use eframe::egui::{self, Event, Id as WidgetId, Key, Label, TextEdit, Vec2};
use nova_core::reference::natural_cmp;
use nova_core::{Id, MAKER, PART_NUMBER, is_field_name};
use nova_schematic::{Editor, PartTexts};

use super::table::Table;
use super::variants::call;
use crate::app::{Action, Dialog, NovaApp};
use crate::language::Texts;
use crate::popup::popup;

/// How wide the columns for the references, the value, the footprint and all
/// others are.
const WIDTHS: [f32; 4] = [130.0, 110.0, 170.0, 150.0];

/// What a column shows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Column {
    References,
    Value,
    Footprint,
    /// What is known by this name.
    Field(String),
}

impl Column {
    fn text<'t>(&self, part: &'t Part) -> &'t str {
        match self {
            Column::References => &part.references,
            Column::Value => &part.texts.value,
            Column::Footprint => &part.texts.footprint,
            Column::Field(name) => part.texts.fields.get(name).map_or("", String::as_str),
        }
    }
}

#[derive(Debug)]
struct Part {
    id: Id,
    references: String,
    lib: Option<String>,
    texts: PartTexts,
    /// The texts as they were when the popup opened.
    before: PartTexts,
}

impl Part {
    fn write(&mut self, column: &Column, text: &str) {
        match column {
            // They are not changed here.
            Column::References => {}
            Column::Value => self.texts.value = text.to_string(),
            Column::Footprint => self.texts.footprint = text.to_string(),
            Column::Field(name) if text.is_empty() => {
                self.texts.fields.remove(name);
            }
            Column::Field(name) => {
                (self.texts.fields).insert(name.clone(), text.to_string());
            }
        }
    }
}

/// Parts that are written about at once.
#[derive(Debug, Default)]
struct Line {
    /// Their places in the list of all parts.
    parts: Vec<usize>,
    references: String,
}

/// What is written about the parts, as far as it was typed.
#[derive(Debug)]
pub(crate) struct PartTable {
    parts: Vec<Part>,
    columns: Vec<Column>,
    /// The lines as they were laid out. While something is typed they stay.
    lines: Vec<Line>,
    /// The places of the lines that the filter leaves.
    shown: Vec<usize>,
    /// Whether parts that are alike share a line.
    are_together: bool,
    filter: String,
    /// What a new column is to be called.
    column: String,
    /// The line in sight and the column where something is typed.
    at: Option<(usize, usize)>,
    /// Where to go on typing.
    next: Option<(usize, usize)>,
    /// The variant that it is written for.
    variant: Option<String>,
    /// Why the parts cannot be like this.
    pub error: Option<String>,
}

/// How changing them went on.
#[derive(Debug, PartialEq)]
pub(crate) enum Written {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// The parts are to be like this.
    So,
}

impl PartTable {
    fn new(editor: &Editor) -> Self {
        let mut references = editor.part_references();
        let symbols = &editor.project().schematic.symbols;
        let parts = editor.part_texts().into_iter().map(|(id, texts)| Part {
            id,
            references: references.remove(&id).unwrap_or_default().join(" "),
            lib: symbols.get(&id).and_then(|symbol| symbol.lib.clone()),
            before: texts.clone(),
            texts,
        });
        let mut parts: Vec<Part> = parts.collect();
        parts.sort_by(|a, b| natural_cmp(&a.references, &b.references));
        let others = parts.iter().flat_map(|part| part.texts.fields.keys());
        let others: BTreeSet<&str> = others.map(String::as_str).collect();
        let others = others
            .iter()
            .filter(|name| ![MAKER, PART_NUMBER].contains(name));
        let fields = [MAKER, PART_NUMBER].iter().chain(others);
        let mut columns = vec![Column::References, Column::Value, Column::Footprint];
        columns.extend(fields.map(|name| Column::Field(name.to_string())));
        let mut table = PartTable {
            parts,
            columns,
            lines: Vec::new(),
            shown: Vec::new(),
            are_together: true,
            filter: String::new(),
            column: String::new(),
            at: None,
            next: None,
            variant: editor.variant().map(str::to_string),
            error: None,
        };
        table.lay_out();
        table
    }

    /// Puts the parts into lines, and shows those that the filter leaves.
    fn lay_out(&mut self) {
        self.lines.clear();
        let mut line_of = HashMap::new();
        for (index, part) in self.parts.iter().enumerate() {
            let alike = (&part.texts.value, &part.texts.footprint, &part.lib);
            let own = (!self.are_together).then_some(index);
            let line = *line_of.entry((own, alike)).or_insert_with(|| {
                self.lines.push(Line::default());
                self.lines.len() - 1
            });
            let line = &mut self.lines[line];
            if !line.parts.is_empty() {
                line.references.push(' ');
            }
            line.references.push_str(&part.references);
            line.parts.push(index);
        }
        self.look_for();
    }

    /// Shows the lines that have what is looked for.
    fn look_for(&mut self) {
        let wanted = self.filter.trim().to_lowercase();
        let has_it = |line: &Line| {
            let mut parts = line.parts.iter().map(|part| &self.parts[*part]);
            parts.any(|part| {
                let mut texts = self.columns.iter().map(|column| column.text(part));
                texts.any(|text| text.to_lowercase().contains(&wanted))
            })
        };
        let lines = self.lines.iter().enumerate();
        let lines = lines.filter(|(_, line)| wanted.is_empty() || has_it(line));
        self.shown = lines.map(|(index, _)| index).collect();
        self.at = None;
    }

    /// What all parts of a line have in a column, or `None` if they do not have
    /// the same.
    fn text(&self, line: usize, column: usize) -> Option<&str> {
        let column = &self.columns[column];
        let parts = self.lines[self.shown[line]].parts.iter();
        let mut texts = parts.map(|part| column.text(&self.parts[*part]));
        let first = texts.next()?;
        texts.all(|text| text == first).then_some(first)
    }

    fn write(&mut self, line: usize, column: usize, text: &str) {
        for part in &self.lines[self.shown[line]].parts {
            self.parts[*part].write(&self.columns[column], text);
        }
    }

    fn is_changed(&self) -> bool {
        self.parts.iter().any(|part| part.texts != part.before)
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Written {
        self.take_pasted(ctx);
        let words = &texts.parts;
        let shown = popup(ctx, "parts", |ui| {
            let room = ui.ctx().content_rect().size() - Vec2::splat(80.0);
            ui.set_width(room.x.min(1100.0));
            ui.heading(words.ask.trim_end_matches('…'));
            if let Some(variant) = &self.variant {
                ui.label(texts.variants.shown.replace("{name}", variant));
            }
            ui.weak(&words.about);
            ui.add_space(4.0);
            self.choices(ui, texts);
            ui.separator();
            self.table(ui, texts, room.y - 220.0);
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                let is_so = ui.button(&texts.buttons.ok).clicked();
                (is_so, ui.button(&texts.buttons.cancel).clicked())
            })
            .inner
        });
        let (is_so, cancel) = shown.inner;
        // Much can have been typed, which one key is not to throw away.
        let escapes = ctx.input(|input| input.key_pressed(Key::Escape));
        if is_so {
            Written::So
        } else if cancel || (escapes && !self.is_changed()) {
            Written::Nothing
        } else {
            Written::Open
        }
    }

    /// What decides which lines and columns there are.
    fn choices(&mut self, ui: &mut egui::Ui, texts: &Texts) {
        let words = &texts.parts;
        ui.horizontal(|ui| {
            let title = ui.label(&words.filter).id;
            let field = TextEdit::singleline(&mut self.filter).desired_width(180.0);
            if ui.add(field).labelled_by(title).changed() {
                self.look_for();
            }
            let together = ui.checkbox(&mut self.are_together, &words.together);
            if together.on_hover_text(&words.alike).changed() {
                self.lay_out();
            }
            ui.separator();
            let title = ui.label(&words.new_column).id;
            let field = TextEdit::singleline(&mut self.column).desired_width(140.0);
            let field = ui.add(field).labelled_by(title);
            let enter = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            if ui.button(&words.add).clicked() || enter {
                self.add_column(texts);
            }
        });
    }

    fn add_column(&mut self, texts: &Texts) {
        let name = self.column.trim().to_string();
        let column = Column::Field(name.clone());
        self.error = None;
        if !is_field_name(&name) {
            self.error = Some(texts.parts.bad_name.replace("{name}", &name));
            return;
        }
        let known = self.columns.iter().position(|own| *own == column);
        let place = known.unwrap_or_else(|| {
            self.columns.push(column);
            self.columns.len() - 1
        });
        self.next = Some((0, place));
        self.column.clear();
    }

    fn table(&mut self, ui: &mut egui::Ui, texts: &Texts, height: f32) {
        let names = &texts.properties;
        let columns = self.columns.iter().map(|column| match column {
            Column::References => (texts.parts.references.clone(), WIDTHS[0]),
            Column::Value => (names.value.clone(), WIDTHS[1]),
            Column::Footprint => (names.footprint.clone(), WIDTHS[2]),
            Column::Field(name) => (name.clone(), WIDTHS[3]),
        });
        let columns: Vec<_> = columns.collect();
        if self.shown.is_empty() {
            ui.weak(&texts.parts.none);
            return;
        }
        let table = Table {
            name: "table of parts",
            columns: &columns,
            lines: self.shown.len(),
            height,
        };
        self.at = None;
        table.show(ui, |ui, line, column| {
            if self.columns[column] == Column::References {
                let references = &self.lines[self.shown[line]].references;
                let label = ui.add(Label::new(references).truncate());
                label.on_hover_text(references);
                return;
            }
            self.cell(ui, texts, (line, column), &columns[column].0);
        });
    }

    fn cell(&mut self, ui: &mut egui::Ui, texts: &Texts, at: (usize, usize), title: &str) {
        let (line, column) = at;
        let known = self.text(line, column);
        let mut text = known.unwrap_or_default().to_string();
        let hint = match known {
            Some(_) => "",
            None => &texts.properties.different,
        };
        // It belongs to the parts and not to the line, which can be another one
        // after the next look at the filter.
        let first = self.lines[self.shown[line]].parts[0];
        let id = WidgetId::unique(("part text", ui.ctx().viewport_id(), first, title));
        let field = TextEdit::singleline(&mut text).id(id).hint_text(hint);
        let field = ui.add_sized(ui.available_size(), field);
        call(&field, &format!("{title} {}", line + 1));
        if field.changed() {
            self.write(line, column, &text);
        }
        if self.next == Some(at) {
            self.next = None;
            field.request_focus();
            field.scroll_to_me(None);
        }
        if field.has_focus() {
            self.at = Some(at);
        }
        let enter = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        if enter && line + 1 < self.shown.len() {
            self.next = Some((line + 1, column));
            let below = Vec2::new(0.0, field.rect.height() + ui.spacing().item_spacing.y);
            let animation = egui::style::ScrollAnimation::none();
            ui.scroll_to_rect_animation(field.rect.translate(below), None, animation);
            ui.ctx().request_repaint();
        }
    }

    /// Puts the cells of a table that is pasted into those from where something
    /// is typed. A single text is left to the field.
    fn take_pasted(&mut self, ctx: &egui::Context) {
        let Some((line, column)) = self.at else {
            return;
        };
        let mut pasted = None;
        ctx.input_mut(|input| {
            input.events.retain(|event| match event {
                Event::Paste(text) if text.trim_end().contains(['\n', '\t']) => {
                    pasted = Some(text.clone());
                    false
                }
                _ => true,
            });
        });
        let Some(pasted) = pasted else {
            return;
        };
        for (line, cells) in (line..self.shown.len()).zip(pasted.trim_end().lines()) {
            for (column, text) in (column..self.columns.len()).zip(cells.split('\t')) {
                self.write(line, column, text.trim());
            }
        }
    }
}

impl NovaApp {
    /// Does what is about the lists of parts. Returns whether it was that.
    pub(crate) fn perform_on_parts(&mut self, action: &Action) -> bool {
        match action {
            Action::ListParts => {
                self.commit_fields();
                if let Some(editor) = self.editor() {
                    let table = PartTable::new(editor);
                    self.here.dialog = Some(Dialog::Parts(Box::new(table)));
                }
            }
            Action::ListBom => self.ask_for_bom(),
            _ => return false,
        }
        true
    }

    /// Asks what is written about the parts, and writes it.
    pub(super) fn parts_dialog(&mut self, ctx: &egui::Context, mut table: Box<PartTable>) {
        let texts = Arc::clone(&self.texts);
        match table.show(ctx, &texts) {
            Written::Open => {}
            Written::Nothing => return,
            Written::So => match self.write_parts(&table) {
                Ok(()) => return,
                Err(error) => table.error = Some(error),
            },
        }
        self.here.dialog = Some(Dialog::Parts(table));
    }

    fn write_parts(&mut self, table: &PartTable) -> Result<(), String> {
        let Some(editor) = self.editor_mut() else {
            return Ok(());
        };
        // Another one can have been chosen in the other window by now.
        editor.set_variant(table.variant.as_deref());
        let changed = table.parts.iter().filter(|part| part.texts != part.before);
        let changed = changed.map(|part| (part.id, part.texts.clone()));
        (editor.set_part_texts(changed)).map_err(|error| error.to_string())
    }
}
