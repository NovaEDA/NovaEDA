//! The popup for the bill of materials: its columns, what shares a line and
//! what comes out.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use eframe::egui::{self, Button, Grid, Key, Label, ScrollArea, TextEdit, Vec2};
use nova_core::{
    BUILT_IN_COLUMNS, BomColumn, BomLayout, BomLine, FOOTPRINT, MAKER, PART_NUMBER, PartBook,
    QUANTITY, REFERENCES, SYMBOL, VALUE, bom_as,
};
use nova_layout::fab::bom_csv;
use nova_parser::utils::fs::write_replacing;
use nova_schematic::Editor;

use super::inspector::turned_arrow;
use super::table::Table;
use super::variants::call;
use crate::app::{Dialog, NovaApp, is_design_file};
use crate::language::Texts;
use crate::popup::popup;

/// How wide a column of the preview is.
const WIDTH: f32 = 130.0;

/// A column that there can be.
#[derive(Debug)]
struct Row {
    column: BomColumn,
    is_shown: bool,
    /// Whether it is the same for all parts of a line.
    is_common: bool,
}

/// What the lines of the preview were worked out from.
#[derive(Debug, PartialEq)]
struct Basis {
    revision: u64,
    group_by: Vec<String>,
}

/// How the bill of materials is to be laid out.
#[derive(Debug)]
pub(crate) struct Billing {
    rows: Vec<Row>,
    /// What parts of a line had in common when the popup opened.
    before: Vec<String>,
    lines: Vec<BomLine>,
    basis: Option<Basis>,
    /// Why it cannot be like this.
    pub error: Option<String>,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
pub(crate) enum Billed {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// It is to be laid out like this.
    So,
    /// It is to be written to a file as well.
    Save,
}

impl Billing {
    fn new(editor: &Editor) -> Self {
        let layout = &editor.project().schematic.bom;
        let mut billing = Billing {
            rows: Vec::new(),
            before: layout.group_by.clone(),
            lines: Vec::new(),
            basis: None,
            error: None,
        };
        billing.take(layout, editor);
        billing
    }

    /// Shows the columns of a layout, and after them all others that there can
    /// be.
    fn take(&mut self, layout: &BomLayout, editor: &Editor) {
        let project = editor.project();
        let mut book = PartBook::new(&project.libraries);
        let mut names = BTreeSet::new();
        for symbol in project.schematic.symbols.values() {
            names.extend(
                book.fields(&symbol.in_variant(editor.variant()))
                    .into_keys(),
            );
        }
        let usual = BUILT_IN_COLUMNS.into_iter().chain([MAKER, PART_NUMBER]);
        let others = usual.map(str::to_string);
        let others = others.chain(names).chain(layout.group_by.iter().cloned());
        let shown = layout.columns.iter().cloned().map(|column| (column, true));
        let others = others.map(|name| (BomColumn::new(name), false));
        let mut known = HashSet::new();
        let all = shown.chain(others);
        let all = all.filter(|(column, _)| known.insert(column.name.clone()));
        let rows = all.map(|(column, is_shown)| Row {
            is_common: layout.group_by.contains(&column.name),
            column,
            is_shown,
        });
        self.rows = rows.collect();
    }

    fn layout(&self) -> BomLayout {
        let shown = self.rows.iter().filter(|row| row.is_shown);
        let common = self.rows.iter().filter(|row| row.is_common);
        let mut common: Vec<String> = common.map(|row| row.column.name.clone()).collect();
        // Their order means nothing, so it stays as it was.
        let place = |name: &String| self.before.iter().position(|own| own == name);
        common.sort_by_key(|name| place(name).unwrap_or(usize::MAX));
        BomLayout {
            columns: shown
                .map(|row| BomColumn {
                    name: row.column.name.clone(),
                    title: row.column.title.trim().to_string(),
                })
                .collect(),
            group_by: common,
        }
    }

    /// Works out the lines again if they can be others.
    fn work_out(&mut self, layout: &BomLayout, editor: &Editor) {
        let basis = Basis {
            revision: editor.revision(),
            group_by: layout.group_by.clone(),
        };
        if self.basis.as_ref() != Some(&basis) {
            let project = editor.project().in_variant(editor.variant());
            self.lines = bom_as(&project, &layout.group_by);
            self.basis = Some(basis);
        }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts, editor: &Editor) -> Billed {
        let layout = self.layout();
        self.work_out(&layout, editor);
        let words = &texts.bom;
        let shown = popup(ctx, "bom", |ui| {
            let room = ui.ctx().content_rect().size() - Vec2::splat(80.0);
            ui.set_width(room.x.min(960.0));
            ui.heading(&texts.fab.bom);
            if let Some(variant) = editor.variant() {
                ui.label(texts.variants.shown.replace("{name}", variant));
            }
            ui.add_space(4.0);
            let height = (room.y - 190.0) / 2.0;
            ScrollArea::vertical()
                .id_salt("columns")
                .auto_shrink([false, true])
                .max_height(height)
                .show(ui, |ui| self.columns(ui, texts));
            if ui.button(&words.usual).clicked() {
                self.take(&BomLayout::default(), editor);
            }
            ui.separator();
            let parts: usize = self.lines.iter().map(|line| line.references.len()).sum();
            let count = words.count.replace("{parts}", &parts.to_string());
            ui.label(count.replace("{lines}", &self.lines.len().to_string()));
            self.preview(ui, &layout, height);
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            let is_any = !layout.columns.is_empty();
            let mut asked = Billed::Open;
            ui.horizontal(|ui| {
                for (name, answer, is_possible) in [
                    (&texts.buttons.ok, Billed::So, is_any),
                    (&words.save, Billed::Save, is_any),
                    (&texts.buttons.cancel, Billed::Nothing, true),
                ] {
                    if ui.add_enabled(is_possible, Button::new(name)).clicked() {
                        asked = answer;
                    }
                }
            });
            asked
        });
        match shown.inner {
            Billed::Open if ctx.input(|input| input.key_pressed(Key::Escape)) => Billed::Nothing,
            asked => asked,
        }
    }

    fn columns(&mut self, ui: &mut egui::Ui, texts: &Texts) {
        let words = &texts.bom;
        let mut swapped = None;
        let count = self.rows.len();
        let grid = Grid::new("columns of the bill").num_columns(5);
        grid.min_col_width(0.0).show(ui, |ui| {
            for title in [&words.column, &words.title, &words.common] {
                ui.weak(title);
            }
            ui.end_row();
            for (number, row) in self.rows.iter_mut().enumerate() {
                let name = column_name(&row.column.name, texts).to_string();
                ui.checkbox(&mut row.is_shown, &name);
                let field = TextEdit::singleline(&mut row.column.title);
                let size = Vec2::new(200.0, ui.spacing().interact_size.y);
                let field = ui.add_sized(size, field.hint_text(&row.column.name));
                call(&field, &format!("{} {name}", words.title));
                // Their number is what comes out of it.
                match row.column.name == QUANTITY {
                    true => ui.label(""),
                    false => {
                        let same = ui.checkbox(&mut row.is_common, "");
                        call(&same, &format!("{} {name}", words.common));
                        same
                    }
                };
                for (title, way, other) in [
                    (&texts.variants.up, Vec2::UP, number.checked_sub(1)),
                    (&texts.variants.down, Vec2::DOWN, Some(number + 1)),
                ] {
                    let title = title.replace("{name}", &name);
                    let other = other.filter(|other| *other < count);
                    let arrow =
                        ui.add_enabled_ui(other.is_some(), |ui| turned_arrow(ui, &title, way));
                    if arrow.inner.clicked() {
                        swapped = other.map(|other| (number, other));
                    }
                }
                ui.end_row();
            }
        });
        if let Some((number, other)) = swapped {
            self.rows.swap(number, other);
        }
    }

    /// Shows what comes out.
    fn preview(&self, ui: &mut egui::Ui, layout: &BomLayout, height: f32) {
        let columns = layout.columns.iter();
        let columns = columns.map(|column| (column.title().to_string(), WIDTH));
        let columns: Vec<_> = columns.collect();
        let table = Table {
            name: "bill of materials",
            columns: &columns,
            lines: self.lines.len(),
            height,
        };
        table.show(ui, |ui, line, column| {
            let text = self.lines[line].cell(&layout.columns[column].name);
            let label = ui.add(Label::new(&*text).truncate());
            label.on_hover_text(&*text);
        });
    }
}

/// What a column is called in the window.
fn column_name<'t>(name: &'t str, texts: &'t Texts) -> &'t str {
    match name {
        REFERENCES => &texts.parts.references,
        QUANTITY => &texts.bom.quantity,
        VALUE => &texts.properties.value,
        FOOTPRINT => &texts.properties.footprint,
        SYMBOL => &texts.tools.symbol,
        name => name,
    }
}

impl NovaApp {
    /// Asks how the bill of materials is laid out.
    pub(super) fn ask_for_bom(&mut self) {
        self.commit_fields();
        if let Some(editor) = self.editor() {
            let billing = Billing::new(editor);
            self.here.dialog = Some(Dialog::Bom(Box::new(billing)));
        }
    }

    pub(super) fn bom_dialog(
        &mut self,
        ctx: &egui::Context,
        texts: &Texts,
        mut billing: Box<Billing>,
    ) {
        let Some(document) = &self.document else {
            return;
        };
        let answer = billing.show(ctx, texts, &document.editor);
        let target = match answer {
            Billed::Nothing => return,
            Billed::Save => rfd::FileDialog::new()
                .set_title(&texts.fab.bom)
                .set_directory(document.folder())
                .set_file_name(format!("{}-bom.csv", document.name()))
                .save_file(),
            Billed::Open | Billed::So => None,
        };
        self.here.dialog = Some(Dialog::Bom(billing));
        if let Some(target) = target {
            self.export_bom(&target);
        } else if answer == Billed::So {
            self.lay_out_bom();
        }
    }

    /// Lays out the bill of materials as it is in the popup for that, which then
    /// closes. Returns whether that is done, or there was no such popup.
    fn lay_out_bom(&mut self) -> bool {
        let mut billing = match self.here.dialog.take() {
            Some(Dialog::Bom(billing)) => billing,
            other => {
                self.here.dialog = other;
                return true;
            }
        };
        let layout = billing.layout();
        let done = (self.editor_mut()).map_or(Ok(()), |editor| editor.set_bom(layout));
        if let Err(error) = done {
            billing.error = Some(error.to_string());
            self.here.dialog = Some(Dialog::Bom(billing));
            return false;
        }
        true
    }

    /// Writes the bill of materials of the shown variant to a file, as CSV. If
    /// the popup for it is open, the design gets the layout that is chosen
    /// there, and it closes.
    pub fn export_bom(&mut self, file: &Path) {
        let shown = file.display().to_string();
        if is_design_file(file) {
            self.report(self.texts.files.over_design.replace("{file}", &shown));
            return;
        }
        if !self.lay_out_bom() {
            return;
        }
        let Some(editor) = self.editor() else {
            return;
        };
        let table = bom_csv(&editor.project().in_variant(editor.variant()));
        match write_replacing(file, table) {
            Ok(()) => self.here.message = self.texts.files.wrote.replace("{file}", &shown),
            Err(error) => self.report(format!("{shown}: {error}")),
        }
    }
}
