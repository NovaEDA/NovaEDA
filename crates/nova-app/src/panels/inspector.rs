//! The panel on the right: what is selected, what the rules check found and
//! what was done.

use std::fmt::Debug;
use std::hash::Hash;
use std::sync::Arc;

use eframe::egui::{
    self, Align, Button, Key, Popup, RichText, Role, ScrollArea, Sense, Shape, Vec2, WidgetInfo,
};
use nova_core::{FIRST_SHEET, Id, Ink, LabelKind, Schematic, Sketch, review_erc, whole};
use nova_parser::parser::sch_parser::serialize_sch;
use nova_schematic::Editor;

use super::blocks::{read_block, rows_of_block};
use super::form::Rows;
use crate::app::{Action, Fields, NovaApp};
use crate::footprint::{read_sketch, rows_of_ink, shape_name};
use crate::language::Properties;

/// The pins of the net that is shown apart from the others.
#[derive(Debug)]
pub(crate) struct NetPins {
    /// The state of the design, and the name of the net.
    of: (u64, String),
    /// What each is called, and the symbol or the unit in the whole design.
    pins: Vec<(String, Id)>,
}

impl NovaApp {
    pub(super) fn inspector(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.heading(&self.texts.properties.title);
            self.properties(ui, actions);
            ui.separator();
            self.net_list(ui, actions);
            self.pick_boxes(ui);
            self.findings_list(ui, actions);
            self.history_list(ui, actions);
        });
    }

    fn properties(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let texts = Arc::clone(&self.texts);
        let texts = &texts.properties;
        let Some(editor) = self.editor() else {
            return;
        };
        let revision = editor.revision();
        let mut selected = editor.selection().iter();
        let (first, more) = (selected.next().copied(), selected.next().is_some());
        let Some(id) = first.filter(|_| !more) else {
            self.properties_of_many(ui, actions);
            return;
        };
        if self.fields.of.is_some_and(|(of, _)| of != id) {
            self.commit_fields();
            self.fields.of = None;
        }
        if !self.fields.drawn.is_of(Some(id)) {
            self.commit_drawn();
        }
        if self.drawn_values(ui, id) {
            self.fitted_box(ui, actions);
            self.block_pins(ui, id, actions);
            return;
        }
        if self.fields.of != Some((id, revision)) {
            self.read_fields(id);
        }
        let Some(editor) = self.editor() else {
            return;
        };
        let schematic = editor.page();
        let part = editor.part(id);
        let lib = part.and_then(|part| part.lib.clone());
        let is_symbol = part.is_some();
        let is_label = schematic.labels.contains_key(&id);
        let wire = schematic.wires.get(&id).copied();
        let bus = schematic.buses.get(&id).copied();

        let mut edited = Edited::default();
        egui::Grid::new("properties").num_columns(2).show(ui, |ui| {
            let fields = &mut self.fields;
            if is_symbol {
                for (name, text) in [
                    (&texts.reference, &mut fields.reference),
                    (&texts.value, &mut fields.value),
                    (&texts.footprint, &mut fields.footprint),
                ] {
                    edited.add(text_field(ui, id, name, text, ""));
                }
            } else if is_label {
                label_rows(ui, id, texts, fields, &mut edited);
            }
        });
        if let Some(line) = wire.or(bus) {
            let length = (line.to.x.abs_diff(line.from.x) as f64)
                .hypot(line.to.y.abs_diff(line.from.y) as f64);
            let length = format!("{:.2}", length / 1e6);
            let title = match bus {
                Some(_) => &self.texts.bus.title,
                None => &texts.wire,
            };
            ui.label(title.replace("{length}", &length));
            if bus.is_some() {
                self.bus_nets(ui, id);
            }
        } else if !is_symbol && !is_label {
            ui.label(&texts.no_connect);
        }
        self.fields.typed |= edited.typed;
        if edited.given_up {
            // Read the object again instead.
            self.fields.typed = false;
            self.fields.of = None;
        } else if edited.done {
            self.commit_fields();
        }
        self.fitted_box(ui, actions);
        self.footprint_button(ui, actions);
        if let Some(lib) = lib {
            ui.weak(&lib);
            for target in self.datasheets(&lib) {
                if ui
                    .button(&texts.open_data_sheet)
                    .on_hover_text(&target)
                    .clicked()
                {
                    actions.push(Action::OpenLink(lib.clone(), target));
                }
            }
        }
        self.unit_list(ui, id, actions);
    }

    /// What is shown if not exactly one thing is selected.
    fn properties_of_many(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let is_other = |editor: &Editor, ids: &[Id]| {
            let is_there = |id: &Id| editor.selection().contains(id);
            !ids.iter().all(is_there)
        };
        let typed = self.fields.many.as_ref();
        if self.fields.typed || typed.is_some_and(|(ids, _)| is_other(editor, ids)) {
            self.commit_fields();
        }
        let group = self.selected_group();
        if group.is_none() || !self.fields.drawn.is_of(group) {
            self.commit_drawn();
        }
        let count = self.editor().map_or(0, |e| e.selection().len());
        let texts = &self.texts.properties;
        ui.weak(match count {
            0 => texts.nothing.clone(),
            count => texts.many.replace("{count}", &count.to_string()),
        });
        self.group_name(ui, group);
        self.value_of_many(ui);
        self.fitted_box(ui, actions);
        self.footprint_button(ui, actions);
    }

    /// The name of the group that is selected, if one is.
    fn group_name(&mut self, ui: &mut egui::Ui, group: Option<Id>) {
        let (Some(document), Some(id)) = (&self.document, group) else {
            return;
        };
        let editor = &document.editor;
        let read = || {
            let mut rows = Rows::default();
            let group = editor.page().groups.get(&id);
            let name = group.map_or("", |group| &group.name);
            rows.text(&self.texts.group.title, name);
            rows
        };
        if (self.fields.drawn).show(ui, editor.revision(), Some(id), read) {
            self.commit_drawn();
        }
    }

    /// The values of a text, a figure or a block. Returns `false` if this is
    /// none.
    fn drawn_values(&mut self, ui: &mut egui::Ui, id: Id) -> bool {
        let Some(document) = &self.document else {
            return false;
        };
        let editor = &document.editor;
        let (sketch, block) = (
            editor.page().sketches.get(&id),
            editor.page().blocks.get(&id),
        );
        if let Some(sketch) = sketch {
            ui.label(shape_name(&sketch.ink.shape, &self.texts));
        }
        let read = || {
            let mut rows = Rows::default();
            if let Some(sketch) = sketch {
                rows_of_ink(&mut rows, &sketch.ink, &self.texts);
            }
            block.map_or(rows, |block| rows_of_block(block, &self.texts))
        };
        if sketch.is_none() && block.is_none() {
            return false;
        }
        if (self.fields.drawn).show(ui, editor.revision(), Some(id), read) {
            self.commit_drawn();
        }
        true
    }

    /// Puts what was typed about a text, a figure or a block into the design.
    pub(crate) fn commit_drawn(&mut self) {
        let Some(document) = &mut self.document else {
            return;
        };
        let editor = &mut document.editor;
        let Some((Some(id), rows)) = self.fields.drawn.take(editor.revision()) else {
            return;
        };
        let schematic = &editor.project().schematic;
        if schematic.groups.contains_key(&id) {
            let name = rows.read(&self.texts).text().to_string();
            if let Err(error) = editor.rename_group(id, &name) {
                self.here.message = error.to_string();
            }
            return;
        }
        if schematic.blocks.contains_key(&id) {
            let typed = read_block(&mut rows.read(&self.texts));
            let done = typed.and_then(|(name, size)| {
                (editor.set_block(id, &name, size)).map_err(|error| error.to_string())
            });
            if let Err(error) = done {
                self.here.message = error;
            }
            return;
        }
        let Some(sketch) = schematic.sketches.get(&id) else {
            return;
        };
        let ink = read_sketch(&mut rows.read(&self.texts), sketch.ink.clone());
        let done = ink.and_then(|ink| {
            check(id, &ink)?;
            (editor.set_sketch(id, ink)).map_err(|error| error.to_string())
        });
        if let Err(error) = done {
            self.here.message = error;
        }
    }

    /// The value of the selected symbols, to give all of them the same one.
    fn value_of_many(&mut self, ui: &mut egui::Ui) {
        let texts = Arc::clone(&self.texts);
        let Some(editor) = self.editor() else {
            return;
        };
        let selected = editor.selection().iter();
        let selected = selected.filter_map(|id| Some((*id, &editor.part(*id)?.value)));
        let (ids, values): (Vec<Id>, Vec<&String>) = selected.unzip();
        let Some(first) = values.first().filter(|_| ids.len() > 1) else {
            return;
        };
        let is_same = values.iter().all(|value| value == first);
        let common = if is_same { first.as_str() } else { "" };
        let typed = (self.fields.many.as_ref()).map(|(_, value)| value.clone());
        let mut text = typed.unwrap_or_else(|| common.to_string());
        let hint = if is_same {
            ""
        } else {
            &texts.properties.different
        };
        let grid = egui::Grid::new("properties of many").num_columns(2);
        let edited = grid.show(ui, |ui| {
            let of = ("many", ids.first().copied());
            text_field(ui, of, &texts.properties.value, &mut text, hint)
        });
        let edited = edited.inner;
        if edited.typed {
            self.fields.many = Some((ids, text));
        }
        if edited.given_up {
            self.fields.many = None;
        } else if edited.done {
            self.commit_fields();
        }
    }

    /// A button to choose the footprint of the selected parts, if any is.
    fn footprint_button(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let has_parts = self.editor().is_some_and(|editor| {
            (editor.selection().iter()).any(|id| editor.symbol_of(*id).is_some())
        });
        if has_parts && ui.button(&self.texts.footprint.pick).clicked() {
            actions.push(Action::PickFootprint);
        }
    }

    fn read_fields(&mut self, id: Id) {
        let Some(editor) = self.editor() else {
            return;
        };
        let revision = editor.revision();
        let schematic = editor.page();
        let symbol = editor.part(id).cloned();
        let label = schematic.labels.get(&id).cloned();
        let fields = &mut self.fields;
        fields.of = Some((id, revision));
        fields.typed = false;
        if let Some(symbol) = symbol {
            fields.reference = symbol.reference;
            fields.value = symbol.value;
            fields.footprint = symbol.footprint.unwrap_or_default();
        }
        if let Some(label) = label {
            fields.name = label.name;
            fields.kind = label.kind;
        }
    }

    /// The pins that the highlighted net joins. A click on one shows it.
    fn net_list(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let Some(net) = editor.highlight().map(|shown| shown.net()) else {
            return;
        };
        let of = (editor.revision(), net.name.clone());
        if self.net_pins.as_ref().is_none_or(|known| known.of != of) {
            // Named only once, as this goes through the whole design.
            let whole = whole(&editor.project().schematic);
            let symbols = &whole.schematic.symbols;
            let pins = net.pins.iter().map(|pin| {
                let symbol = symbols.get(&pin.symbol);
                let reference = symbol.map_or("", |symbol| &symbol.reference);
                let name = format!("{reference}.{}", pin.number);
                (name, editor.shown_by(&whole, pin))
            });
            let pins = pins.collect();
            drop(whole);
            self.net_pins = Some(NetPins { of, pins });
        }
        let (Some(NetPins { of, pins }), Some(editor)) = (&self.net_pins, self.editor()) else {
            return;
        };
        let texts = &self.texts.net;
        let title = texts.title.replace("{name}", &of.1);
        let rules = &editor.project().board.rules;
        let class = rules.class_of(&of.1).map(|class| class.name.as_str());
        let class = texts
            .class
            .replace("{class}", class.unwrap_or(&texts.no_class));
        egui::CollapsingHeader::new(title)
            .id_salt("net")
            .default_open(true)
            .show(ui, |ui| {
                if ui.button(class).clicked() {
                    actions.push(Action::AskClass(Some(of.1.clone())));
                }
                if pins.is_empty() {
                    ui.weak(&texts.no_pins);
                }
                ScrollArea::vertical()
                    .id_salt("net-pins")
                    .max_height(200.0)
                    .show_rows(ui, 18.0, pins.len(), |ui, rows| {
                        for (name, symbol) in &pins[rows] {
                            if ui.add(Button::new(name).frame(false)).clicked() {
                                actions.push(Action::Show(vec![*symbol]));
                            }
                        }
                    });
            });
    }

    /// What is wrong, once that was asked for. A click on a line goes there.
    fn findings_list(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let (Some(document), Some(findings)) = (&self.document, &mut self.findings) else {
            return;
        };
        // Once checked, the list follows the design.
        let project = document.editor.project();
        findings.follow(document.editor.revision(), || review_erc(project));
        findings.show(ui, project, &self.texts, actions);
    }

    pub(crate) fn history_list(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::CollapsingHeader::new(&self.texts.history.title)
            .id_salt("history")
            .default_open(true)
            .show(ui, |ui| self.history_steps(ui, false, actions));
    }

    /// A small button with an arrow, called `name`, that opens the history.
    pub(super) fn history_popup(&self, ui: &mut egui::Ui, name: &str, actions: &mut Vec<Action>) {
        let arrow = arrow_button(ui, name);
        let is_opening = arrow.clicked();
        Popup::menu(&arrow).show(|ui| {
            ui.set_min_width(180.0);
            ui.weak(&self.texts.history.title);
            ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| self.history_steps(ui, is_opening, actions));
        });
    }

    /// Every step in the order it was taken, the undone ones last. A click on
    /// one goes there. With `reveal` the present one is scrolled to.
    fn history_steps(&self, ui: &mut egui::Ui, reveal: bool, actions: &mut Vec<Action>) {
        let (names, position) = self.steps();
        let names = [&*self.texts.history.opened].into_iter().chain(names);
        for (step, name) in names.enumerate() {
            let text = match step > position {
                true => RichText::new(name).weak(),
                false => RichText::new(name),
            };
            let line = ui.selectable_label(step == position, text);
            if line.clicked() {
                actions.push(Action::GoTo(step));
            }
            if reveal && step == position {
                line.scroll_to_me(Some(Align::Center));
            }
        }
    }
}

/// What a file cannot hold is said now, and not when the sheet is saved.
fn check(id: Id, ink: &Ink) -> Result<(), String> {
    let mut schematic = Schematic::default();
    let sketch = Sketch {
        sheet: FIRST_SHEET,
        ink: ink.clone(),
    };
    schematic.sketches.insert(id, sketch);
    match serialize_sch(&schematic) {
        Ok(_) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// A small button with an arrow down, called `name`.
pub(crate) fn arrow_button(ui: &mut egui::Ui, name: &str) -> egui::Response {
    turned_arrow(ui, name, Vec2::DOWN)
}

/// A small button with an arrow that points one `way`, called `name`.
pub(super) fn turned_arrow(ui: &mut egui::Ui, name: &str, way: Vec2) -> egui::Response {
    let size = Vec2::new(16.0, ui.spacing().interact_size.y);
    let arrow = ui.add(Button::new("").min_size(size).sense(Sense::click()));
    arrow.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    // Drawn, as not every font has arrows.
    let (middle, color) = (
        arrow.rect.center(),
        ui.style().interact(&arrow).fg_stroke.color,
    );
    let corners = [(-3.5, -2.0), (3.5, -2.0), (0.0, 2.5)];
    let corners = corners.map(|(side, ahead)| middle + side * way.rot90() + ahead * way);
    let triangle = Shape::convex_polygon(corners.to_vec(), color, egui::Stroke::NONE);
    ui.painter().add(triangle);
    arrow.on_hover_text(name)
}

/// What happened to the fields of the properties panel.
#[derive(Debug, Default)]
pub(crate) struct Edited {
    /// Something was typed.
    pub typed: bool,
    /// A field was left.
    pub done: bool,
    /// It was left with Escape, which gives the text up.
    pub given_up: bool,
}

impl Edited {
    /// Of something that is not typed but chosen.
    pub(crate) fn at_once(changed: bool) -> Self {
        Edited {
            typed: changed,
            done: changed,
            given_up: false,
        }
    }

    pub(crate) fn add(&mut self, other: Edited) {
        self.typed |= other.typed;
        self.done |= other.done;
        self.given_up |= other.given_up;
    }
}

/// One named text of the properties of the object `of`. `hint` is shown while
/// it is empty.
pub(crate) fn text_field(
    ui: &mut egui::Ui,
    of: impl Hash + Debug,
    title: &str,
    text: &mut String,
    hint: &str,
) -> Edited {
    let title = ui.label(title);
    // Its own for each object, so that one never takes another's text.
    let field = egui::TextEdit::singleline(text).id_salt((of, title.id));
    let field = field.hint_text(hint).desired_width(f32::INFINITY);
    let field = ui.add(field).labelled_by(title.id);
    ui.end_row();
    let done = field.lost_focus();
    Edited {
        typed: field.changed(),
        done,
        given_up: done && ui.input(|i| i.key_pressed(Key::Escape)),
    }
}

/// The rows for the name and the kind of a label.
fn label_rows(
    ui: &mut egui::Ui,
    id: Id,
    texts: &Properties,
    fields: &mut Fields,
    edited: &mut Edited,
) {
    edited.add(text_field(ui, id, &texts.name, &mut fields.name, ""));
    ui.label(&texts.kind);
    let rows: [&[(LabelKind, &String)]; 3] = [
        &[
            (LabelKind::Signal, &texts.signal),
            (LabelKind::Global, &texts.global),
        ],
        &[
            (LabelKind::Power, &texts.power),
            (LabelKind::Ground, &texts.ground),
        ],
        &[(LabelKind::Port, &texts.port)],
    ];
    ui.vertical(|ui| {
        for row in rows {
            ui.horizontal(|ui| {
                for (kind, name) in row {
                    if ui.radio_value(&mut fields.kind, *kind, *name).changed() {
                        edited.typed = true;
                        edited.done = true;
                    }
                }
            });
        }
    });
    ui.end_row();
}
