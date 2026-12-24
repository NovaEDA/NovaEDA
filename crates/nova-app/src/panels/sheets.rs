//! The row of tabs below the sheet, one for each sheet, and the popup that
//! asks what a sheet is called.

use std::rc::Rc;

use eframe::egui::{self, Button, Key, Role, ScrollArea, TextEdit, WidgetInfo};
use nova_core::{FIRST_SHEET, Id};

use crate::app::{Action, NovaApp};
use crate::language::Texts;

/// What a sheet is to be called, as far as it was typed.
#[derive(Debug)]
pub(crate) struct Naming {
    /// The sheet, or none for a new one.
    pub sheet: Option<Id>,
    pub name: String,
    /// Why it cannot be called that.
    pub error: Option<String>,
    /// Whether to put the cursor into the name when it is there.
    focus: bool,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
pub(crate) enum Named {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// It is to be called that.
    So,
}

impl Naming {
    pub(crate) fn new(sheet: Option<Id>, name: String) -> Self {
        Naming {
            sheet,
            name,
            error: None,
            focus: true,
        }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Named {
        let (title, button) = match self.sheet {
            Some(_) => (&texts.sheet.rename, &texts.buttons.ok),
            None => (&texts.sheet.new, &texts.buttons.create),
        };
        let modal = egui::Modal::new(egui::Id::unique("sheet name"));
        let shown = modal.show(ctx, |ui| {
            ui.set_width(300.0);
            ui.heading(title.trim_end_matches('…'));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let title = ui.label(&texts.symbol.name).id;
                let field = TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY);
                let field = ui.add(field).labelled_by(title);
                if std::mem::take(&mut self.focus) {
                    field.request_focus();
                }
            });
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                let is_so = ui.button(button).clicked();
                (is_so, ui.button(&texts.buttons.cancel).clicked())
            })
            .inner
        });
        let (enter, escape) =
            ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        let (is_so, cancel) = shown.inner;
        if cancel || escape {
            Named::Nothing
        } else if is_so || enter {
            Named::So
        } else {
            Named::Open
        }
    }
}

impl NovaApp {
    /// A tab for each sheet, and a button that adds one.
    pub(crate) fn sheet_tabs(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let texts = Rc::clone(&self.texts);
        let texts = &texts.sheet;
        let (sheets, shown) = self.sheets();
        ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                for (place, sheet) in sheets.iter().enumerate() {
                    let is_shown = sheet.id == shown;
                    let tab = ui.add(Button::selectable(is_shown, sheet.title()));
                    if tab.double_clicked() {
                        actions.push(Action::RenameSheet(sheet.id));
                    } else if tab.clicked() && !is_shown {
                        actions.push(Action::ShowSheet(sheet.id));
                    }
                    tab.context_menu(|ui| {
                        let rename = Action::RenameSheet(sheet.id);
                        self.entry(ui, actions, &texts.rename, rename);
                        // The first one stays where it is, as the project
                        // begins with it.
                        let is_first = sheet.id == FIRST_SHEET;
                        let mut entry = |ui: &mut egui::Ui, is_possible, name, action| {
                            ui.add_enabled_ui(is_possible, |ui| {
                                self.entry(ui, actions, name, action);
                            });
                        };
                        let to = |place| Action::MoveSheet(sheet.id, place);
                        let left = place.saturating_sub(1);
                        entry(ui, place > 1, &texts.move_left, to(left));
                        let is_last = place + 1 == sheets.len();
                        let right = &texts.move_right;
                        entry(ui, !is_first && !is_last, right, to(place + 1));
                        ui.separator();
                        let delete = Action::DeleteSheet(sheet.id);
                        entry(ui, !is_first, &texts.delete, delete);
                    });
                }
                let add = ui.button("+");
                let name = texts.new.trim_end_matches('…');
                add.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
                if add.on_hover_text(name).clicked() {
                    actions.push(Action::NewSheet);
                }
            });
        });
    }
}
