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
    /// The place of the sheet, or none for a new one.
    pub sheet: Option<Id>,
    /// Whether it is the block there that is called so.
    is_block: bool,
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
            is_block: false,
            name,
            error: None,
            focus: true,
        }
    }

    /// Asks for the name of the block that shows the sheet at a place.
    pub(crate) fn block(place: Id, name: String) -> Self {
        Naming {
            is_block: true,
            ..Naming::new(Some(place), name)
        }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Named {
        let (title, button) = match self.sheet {
            Some(_) if self.is_block => (&texts.block.rename, &texts.buttons.ok),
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
    /// A tab for each place where a sheet is, and a button that adds one.
    pub(crate) fn sheet_tabs(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let texts = Rc::clone(&self.texts);
        let texts = &texts.sheet;
        let (places, shown) = self.places();
        let (sheets, _) = self.sheets();
        // Where those that no block shows are in the list of sheets.
        let roots = places.iter().filter(|(place, _)| place.path.is_empty());
        let roots = roots.filter_map(|(place, _)| {
            let mut sheets = sheets.iter();
            sheets.position(|sheet| sheet.id == place.sheet)
        });
        let roots: Vec<usize> = roots.collect();
        ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                for (place, title) in places {
                    let (id, is_shown) = (place.id(), Some(place) == shown);
                    let mut tab = ui.add(Button::selectable(is_shown, title));
                    let is_in_block = !place.path.is_empty();
                    if let Some(sheet) = sheets.iter().find(|sheet| sheet.id == place.sheet)
                        && is_in_block
                        && sheet.title() != title
                    {
                        tab = tab.on_hover_text(sheet.title());
                    }
                    if tab.double_clicked() {
                        actions.push(Action::RenameSheet(id));
                    } else if tab.clicked() && !is_shown {
                        actions.push(Action::ShowSheet(id));
                    }
                    tab.context_menu(|ui| {
                        let rename = Action::RenameSheet(id);
                        if is_in_block {
                            let name = &self.texts.block.rename;
                            return self.entry(ui, actions, name, rename);
                        }
                        self.entry(ui, actions, &texts.rename, rename);
                        // The first one stays where it is, as the project
                        // begins with it.
                        let is_first = place.sheet == FIRST_SHEET;
                        let own = sheets.iter().position(|sheet| sheet.id == place.sheet);
                        let own = roots.iter().position(|root| Some(*root) == own);
                        let own = own.unwrap_or_default();
                        let mut entry = |ui: &mut egui::Ui, is_possible, name, action| {
                            ui.add_enabled_ui(is_possible, |ui| {
                                self.entry(ui, actions, name, action);
                            });
                        };
                        let to = |root: usize| {
                            let at = roots.get(root).copied().unwrap_or_default();
                            Action::MoveSheet(place.sheet, at)
                        };
                        let left = to(own.saturating_sub(1));
                        entry(ui, own > 1, &texts.move_left, left);
                        let is_last = own + 1 == roots.len();
                        let right = &texts.move_right;
                        entry(ui, !is_first && !is_last, right, to(own + 1));
                        ui.separator();
                        let delete = Action::DeleteSheet(place.sheet);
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
