//! The popup that asks where a symbol goes, or what a footprint is called.

use eframe::egui::{self, Grid, Key, Popup, ScrollArea, TextEdit};
use nova_core::{Entry, SymbolLibrary};

use crate::language::Texts;

use super::arrow_button;

/// Where a symbol or a footprint is to go, as far as it was typed.
#[derive(Debug)]
pub(crate) struct Target {
    /// Whether it is a footprint, which only has a name.
    pub is_footprint: bool,
    pub library: String,
    pub group: String,
    pub name: String,
    /// Whether the one that is open goes there, and not a new one.
    pub is_move: bool,
    /// Why it cannot go there.
    pub error: Option<String>,
    /// Whether to put the cursor into the name when it is there.
    focus: bool,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
pub(crate) enum Targeted {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// It is to go there.
    There,
}

impl Target {
    /// Asks about a symbol, or with `is_move` about the one that is open.
    pub(crate) fn of_symbol(library: String, group: String, name: String, is_move: bool) -> Self {
        Target {
            is_footprint: false,
            library,
            group,
            name,
            is_move,
            error: None,
            focus: true,
        }
    }

    /// Asks about a footprint, or with `is_move` about the one that is open.
    pub(crate) fn of_footprint(name: String, is_move: bool) -> Self {
        Target {
            is_footprint: true,
            ..Target::of_symbol(String::new(), String::new(), name, is_move)
        }
    }

    /// `libraries` are those that a symbol can be saved in.
    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        texts: &Texts,
        libraries: &[&SymbolLibrary],
    ) -> Targeted {
        let names: Vec<String> = libraries.iter().map(|known| known.name.clone()).collect();
        let known = libraries.iter().find(|known| known.name == self.library);
        let groups = known.map_or(Vec::new(), |known| groups(&known.entries));
        let title = match (self.is_footprint, self.is_move) {
            (false, true) => &texts.symbol.save_as,
            (false, false) => &texts.symbol.new,
            (true, true) => &texts.footprint.save_as,
            (true, false) => &texts.footprint.new,
        };
        let button = match self.is_move {
            true => &texts.buttons.save,
            false => &texts.buttons.create,
        };
        let cancel = &texts.buttons.cancel;
        // Escape closes an open list first.
        let is_picking = Popup::is_any_open(ctx);
        let modal = egui::Modal::new(egui::Id::unique("target"));
        let shown = modal.show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading(title);
            ui.add_space(4.0);
            let texts = &texts.symbol;
            Grid::new("target").num_columns(2).show(ui, |ui| {
                if !self.is_footprint {
                    field(ui, &texts.library, &mut self.library, |ui, text| {
                        pick(ui, &texts.libraries, &names, text);
                    });
                    field(ui, &texts.group, &mut self.group, |ui, text| {
                        pick(ui, &texts.groups, &groups, text);
                    });
                }
                let name = field(ui, &texts.name, &mut self.name, |_, _| {});
                if std::mem::take(&mut self.focus) {
                    name.request_focus();
                }
            });
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                let there = ui.button(button).clicked();
                (there, ui.button(cancel).clicked())
            })
            .inner
        });
        // A click beside the popup does not close it: that would lose what
        // was typed.
        let (enter, escape) =
            ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        let (there, cancel) = shown.inner;
        if cancel || (escape && !is_picking) {
            Targeted::Nothing
        } else if there || (enter && !is_picking) {
            Targeted::There
        } else {
            Targeted::Open
        }
    }
}

/// The paths of the groups, each after the one it is in.
fn groups(entries: &[Entry]) -> Vec<String> {
    let mut found = Vec::new();
    for entry in entries {
        if let Entry::Group(group) = entry {
            let name = &group.info.name;
            found.push(name.clone());
            let inner = groups(&group.entries).into_iter();
            found.extend(inner.map(|path| format!("{name}/{path}")));
        }
    }
    found
}

/// A named text, with what `beside` puts right of it.
fn field(
    ui: &mut egui::Ui,
    title: &str,
    text: &mut String,
    beside: impl FnOnce(&mut egui::Ui, &mut String),
) -> egui::Response {
    let title = ui.label(title);
    let field = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 1.0;
        let field = ui.add(TextEdit::singleline(text).desired_width(240.0));
        beside(ui, text);
        field.labelled_by(title.id)
    });
    ui.end_row();
    field.inner
}

/// An arrow that opens a list of what `text` can be.
fn pick(ui: &mut egui::Ui, name: &str, choices: &[String], text: &mut String) {
    let arrow = arrow_button(ui, name);
    Popup::menu(&arrow).show(|ui| {
        ui.set_min_width(180.0);
        ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
            for choice in choices {
                if ui.selectable_label(choice == text, choice).clicked() {
                    text.clone_from(choice);
                }
            }
        });
    });
}
