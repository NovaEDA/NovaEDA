//! The buttons and panels around the symbol that is being drawn.

use std::rc::Rc;

use eframe::egui::{self, Button, ComboBox, Grid, ScrollArea};
use nova_core::reference::natural_cmp;
use nova_core::{Direction, Pin, Shape, SymbolInfo};
use nova_schematic::SymbolTool;

use crate::app::{Action, NovaApp};
use crate::details::{PIN_KINDS, type_name};
use crate::language::Texts;
use crate::panels::{Edited, shortcut_text, text_field};

use super::SymbolPage;
use super::fields::{Form, PinForm, SymbolForm, data_sheet};

const DIRECTIONS: [Direction; 4] = [
    Direction::Right,
    Direction::Left,
    Direction::Up,
    Direction::Down,
];

impl NovaApp {
    pub(crate) fn symbol_panels(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::Panel::top("actions").show(ui, |ui| self.symbol_actions(ui, actions));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        egui::Panel::left("tools")
            .default_size(104.0)
            .resizable(false)
            .show(ui, |ui| self.symbol_tools(ui, actions));
        egui::Panel::right("inspector")
            .default_size(280.0)
            .resizable(true)
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    self.symbol_values(ui);
                    ui.separator();
                    self.pin_list(ui, actions);
                    self.history_list(ui, actions);
                });
            });
        egui::CentralPanel::no_frame().show(ui, |ui| self.symbol_canvas(ui));
    }

    fn symbol_tools(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.symbol_editor() else {
            return;
        };
        let texts = &self.texts.symbol;
        let toward = Direction::Right;
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            for (name, key, tool) in [
                (&self.texts.tools.select, "Esc", SymbolTool::Select),
                (&texts.line, "L", SymbolTool::Line { from: None }),
                (&texts.r#box, "B", SymbolTool::Box { from: None }),
                (&texts.pin, "P", SymbolTool::Pin { toward }),
            ] {
                let same = std::mem::discriminant(&tool) == std::mem::discriminant(editor.tool());
                let button = ui.selectable_label(same, name).on_hover_text(key);
                if button.clicked() {
                    actions.push(Action::SymbolTool(tool));
                }
            }
        });
    }

    fn symbol_actions(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(page) = &self.symbol else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            self.undo_buttons(ui, actions);
            let (texts, symbol) = (&self.texts.actions, &self.texts.symbol);
            let mut button = |ui: &mut egui::Ui, name: &str, key: &str, action| {
                let mut button = ui.button(name);
                if !key.is_empty() {
                    button = button.on_hover_text(shortcut_text(ui.ctx(), key));
                }
                if button.clicked() {
                    actions.push(action);
                }
            };
            button(ui, &texts.rotate, "R", Action::Rotate);
            button(ui, &texts.flip, "F", Action::Flip);
            button(ui, &texts.fit, "Home", Action::ZoomToFit);
            ui.separator();
            button(ui, &self.texts.buttons.save, "Ctrl+S", Action::Save);
            button(ui, &symbol.save_as_button, "", Action::SaveSymbolAs);
            button(ui, &self.texts.buttons.close, "", Action::CloseSymbol);
            ui.separator();
            ui.strong(page.lib());
        });
    }

    /// The values of the selected shape, or of the symbol if none is.
    fn symbol_values(&mut self, ui: &mut egui::Ui) {
        let selection = self.symbol_editor().map(|editor| editor.selection());
        let selected: Vec<usize> = selection.into_iter().flatten().copied().take(2).collect();
        let shape = match selected[..] {
            [] => None,
            [shape] => Some(shape),
            _ => {
                self.commit_symbol();
                let count = self.symbol_editor().map_or(0, |e| e.selection().len());
                let many = &self.texts.symbol.many;
                ui.heading(&self.texts.properties.title);
                ui.weak(many.replace("{count}", &count.to_string()));
                return;
            }
        };
        if (self.symbol.as_ref()).is_some_and(|page| !page.fields.is_of(shape)) {
            self.commit_symbol();
        }
        let texts = Rc::clone(&self.texts);
        let Some(SymbolPage { editor, fields, .. }) = &mut self.symbol else {
            return;
        };
        fields.follow(editor, shape);
        let is_box = shape.is_some_and(|at| matches!(editor.shapes()[at], Shape::Box { .. }));
        let title = match &fields.form {
            Form::Symbol(_) => &texts.symbol.properties,
            Form::Pin(_) => &texts.symbol.pin,
            Form::Ends(_) if is_box => &texts.symbol.r#box,
            Form::Ends(_) => &texts.symbol.line,
        };
        ui.heading(title);
        // One for each form, as a grid keeps the widths of its columns.
        let edited = Grid::new(("symbol values", title))
            .num_columns(2)
            .show(ui, |ui| match &mut fields.form {
                Form::Symbol(form) => symbol_form(ui, form, editor.inherited(), &texts),
                Form::Pin(form) => pin_form(ui, form, shape, &texts),
                Form::Ends(ends) => {
                    let mut edited = Edited::default();
                    for (name, text) in ["X1", "Y1", "X2", "Y2"].into_iter().zip(ends) {
                        edited.add(text_field(ui, shape, name, text, ""));
                    }
                    edited
                }
            });
        let edited = edited.inner;
        fields.typed |= edited.typed;
        if edited.given_up {
            fields.forget();
        } else if edited.done {
            self.commit_symbol();
        }
        let is_shared = self.symbol_editor().is_some_and(|editor| {
            editor.symbol().shapes.is_empty() && !editor.inherited().shapes.is_empty()
        });
        if is_shared && shape.is_none() {
            ui.weak(&texts.symbol.shared);
        }
    }

    /// Puts what was typed in the panel into the symbol. Returns whether that
    /// was possible, and says why if it was not.
    pub(crate) fn commit_symbol(&mut self) -> bool {
        let Some(SymbolPage { editor, fields, .. }) = &mut self.symbol else {
            return true;
        };
        match fields.commit(editor, &self.texts) {
            Ok(()) => true,
            Err(error) => {
                self.message = error;
                false
            }
        }
    }

    /// Every pin by its number. A click on one selects it.
    fn pin_list(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.symbol_editor() else {
            return;
        };
        let mut pins: Vec<(usize, &Pin)> = (editor.shapes().iter().enumerate())
            .filter_map(|(index, shape)| match shape {
                Shape::Pin(pin) => Some((index, pin)),
                _ => None,
            })
            .collect();
        pins.sort_by(|(_, a), (_, b)| natural_cmp(&a.number, &b.number));
        let title = &self.texts.details.pins;
        let title = title.replace("{count}", &pins.len().to_string());
        egui::CollapsingHeader::new(title)
            .id_salt("symbol pins")
            .default_open(true)
            .show(ui, |ui| {
                if pins.is_empty() {
                    ui.weak(&self.texts.symbol.no_pins);
                }
                ScrollArea::vertical()
                    .id_salt("pin-list")
                    .max_height(240.0)
                    .show_rows(ui, 18.0, pins.len(), |ui, rows| {
                        for (index, pin) in &pins[rows] {
                            let kind = type_name(pin.kind, &self.texts.pin_types);
                            let name = match &pin.name {
                                Some(name) => format!("{}  {name}  {kind}", pin.number),
                                None => format!("{}  {kind}", pin.number),
                            };
                            let selected = editor.selection().contains(index);
                            let line = Button::selectable(selected, name).truncate();
                            if ui.add(line).clicked() {
                                actions.push(Action::SelectShape(*index));
                            }
                        }
                    });
            });
    }
}

fn symbol_form(
    ui: &mut egui::Ui,
    form: &mut SymbolForm,
    inherited: &SymbolInfo,
    texts: &Texts,
) -> Edited {
    let (words, titles) = (&texts.symbol, &texts.details);
    let footprint = inherited.footprint.as_deref().unwrap_or_default();
    // What a part is called without a prefix.
    let prefix = inherited.prefix.as_deref().unwrap_or("U");
    let tags = inherited.tags.join(", ");
    let sheet = data_sheet(inherited).map_or("", |link| &link.target);
    let mut edited = Edited::default();
    // What the symbol leaves out it takes over, which is shown as a hint.
    for (name, text, hint) in [
        (&words.prefix, &mut form.prefix, prefix),
        (&titles.description, &mut form.about, ""),
        (&texts.properties.footprint, &mut form.footprint, footprint),
        (&titles.keywords, &mut form.tags, &*tags),
        (&titles.data_sheet, &mut form.data_sheet, sheet),
        (&words.maker, &mut form.maker, ""),
        (&words.order_code, &mut form.code, ""),
    ] {
        edited.add(text_field(ui, "symbol", name, text, hint));
    }
    edited
}

fn pin_form(ui: &mut egui::Ui, form: &mut PinForm, shape: Option<usize>, texts: &Texts) -> Edited {
    let (words, titles) = (&texts.symbol, &texts.details);
    let mut edited = Edited::default();
    edited.add(text_field(ui, shape, &titles.number, &mut form.number, ""));
    edited.add(text_field(ui, shape, &titles.name, &mut form.name, ""));
    let kind = |kind| type_name(kind, &texts.pin_types);
    edited.add(choice(ui, &titles.kind, &mut form.kind, &PIN_KINDS, kind));
    let toward = |toward| match toward {
        Direction::Right => &*words.right,
        Direction::Left => &*words.left,
        Direction::Up => &*words.up,
        Direction::Down => &*words.down,
    };
    let title = &words.direction;
    edited.add(choice(ui, title, &mut form.toward, &DIRECTIONS, toward));
    for (name, text) in [
        ("X", &mut form.x),
        ("Y", &mut form.y),
        (&*words.length, &mut form.length),
    ] {
        edited.add(text_field(ui, shape, name, text, ""));
    }
    edited
}

/// One named value of a few.
fn choice<'a, T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    title: &str,
    value: &mut T,
    choices: &[T],
    name: impl Fn(T) -> &'a str,
) -> Edited {
    let title_id = ui.label(title).id;
    let before = *value;
    ComboBox::from_id_salt(title)
        .selected_text(name(*value))
        .show_ui(ui, |ui| {
            for &choice in choices {
                ui.selectable_value(value, choice, name(choice));
            }
        })
        .response
        .labelled_by(title_id);
    ui.end_row();
    let changed = *value != before;
    Edited {
        typed: changed,
        done: changed,
        given_up: false,
    }
}
