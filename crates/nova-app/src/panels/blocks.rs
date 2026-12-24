//! What the panel and the menus say about blocks and buses, and the popup
//! that asks what a new block is to show.

use eframe::egui::{self, Key, ScrollArea, Vec2};
use nova_core::{Block, Id, Sheet, Size};
use nova_schematic::PinStep;

use super::form::{Reader, Rows};
use super::inspector::turned_arrow;
use crate::app::{Action, NovaApp};
use crate::language::Texts;

/// What a new block is to show, as far as it was chosen.
#[derive(Debug)]
pub(crate) struct NewBlock {
    /// The sheets that are there to choose from.
    sheets: Vec<Sheet>,
    rows: Option<Rows>,
    /// Why there can be no such block.
    pub error: Option<String>,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
pub(crate) enum BlockAsked {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// It is to be drawn.
    So,
}

impl NewBlock {
    pub(crate) fn new(sheets: Vec<Sheet>) -> Self {
        NewBlock {
            sheets,
            rows: None,
            error: None,
        }
    }

    /// What there is to choose from: 0 for a new sheet, or the number of one
    /// that is there.
    fn choices(&self) -> Vec<usize> {
        (0..=self.sheets.len()).collect()
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> BlockAsked {
        let words = &texts.block;
        let (choices, sheets) = (self.choices(), &self.sheets);
        let rows = self.rows.get_or_insert_with(|| {
            let mut rows = Rows::default();
            rows.choice(&words.sheet, &0, &choices, |choice| match choice {
                0 => &words.new_sheet,
                number => sheets[number - 1].title(),
            });
            rows.text(&texts.properties.name, "");
            rows
        });
        let modal = egui::Modal::new(egui::Id::unique("new block"));
        let shown = modal.show(ctx, |ui| {
            ui.set_width(300.0);
            ui.heading(words.new.trim_end_matches('…'));
            ui.add_space(4.0);
            rows.show(ui, "new block");
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                let is_so = ui.button(&words.draw).clicked();
                (is_so, ui.button(&texts.buttons.cancel).clicked())
            })
            .inner
        });
        let pressed = |key| ctx.input(|input| input.key_pressed(key));
        let (is_so, cancel) = shown.inner;
        if cancel || pressed(Key::Escape) {
            BlockAsked::Nothing
        } else if is_so || pressed(Key::Enter) {
            BlockAsked::So
        } else {
            BlockAsked::Open
        }
    }

    /// The sheet that is to be shown, unless it is a new one, and the name.
    pub(crate) fn read(&self, texts: &Texts) -> (Option<Sheet>, String) {
        let Some(rows) = &self.rows else {
            return (None, String::new());
        };
        let mut form = rows.read(texts);
        let number = form.choice(&self.choices()).checked_sub(1);
        let sheet = number.and_then(|number| self.sheets.get(number));
        (sheet.cloned(), form.text().to_string())
    }
}

/// The values of a block that can be typed.
pub(super) fn rows_of_block(block: &Block, texts: &Texts) -> Rows {
    let mut rows = Rows::default();
    rows.text(&texts.properties.name, block.name.clone());
    rows.length(&texts.footprint.width, block.size.width);
    rows.length(&texts.footprint.height, block.size.height);
    rows
}

/// The name and the size of a block as they were typed.
pub(super) fn read_block(form: &mut Reader) -> Result<(String, Size), String> {
    let name = form.text().to_string();
    let (width, height) = (form.size()?, form.size()?);
    Ok((name, Size { width, height }))
}

impl NovaApp {
    /// The pins of a block, each with buttons that move it.
    pub(super) fn block_pins(&self, ui: &mut egui::Ui, id: Id, actions: &mut Vec<Action>) {
        let words = &self.texts.block;
        let Some(block) = self.editor().and_then(|e| e.page().blocks.get(&id)) else {
            return;
        };
        ui.horizontal(|ui| {
            for (name, action) in [
                (&words.go_in, Action::GoIn),
                (&words.update, Action::UpdatePins),
            ] {
                self.action_button(ui, actions, name, action);
            }
        });
        if block.pins.is_empty() {
            return;
        }
        ui.add_space(4.0);
        ui.label(&words.pins);
        let height = ui.spacing().interact_size.y;
        let list = ScrollArea::vertical().id_salt("block pins");
        let list = list.max_height(280.0);
        list.show_rows(ui, height, block.pins.len(), |ui, rows| {
            for number in rows {
                let pin = &block.pins[number];
                let is_left = pin.at.x == block.at.x;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for step in PinStep::ALL {
                        let (name, way) = match step {
                            PinStep::Back => (&words.up, Vec2::UP),
                            PinStep::On => (&words.down, Vec2::DOWN),
                            PinStep::Across if is_left => (&words.across, Vec2::RIGHT),
                            PinStep::Across => (&words.across, Vec2::LEFT),
                        };
                        let name = name.replace("{pin}", &pin.name);
                        if turned_arrow(ui, &name, way).clicked() {
                            actions.push(Action::MovePin(id, number, step));
                        }
                    }
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(&pin.name).truncate());
                });
            }
        });
    }

    /// The names of the nets of a bus.
    pub(super) fn bus_nets(&self, ui: &mut egui::Ui, bus: Id) {
        let members = self.editor().map(|editor| editor.members_of(bus));
        let members = members.unwrap_or_default();
        if members.is_empty() {
            ui.weak(&self.texts.bus.no_nets);
            return;
        }
        let list = ScrollArea::vertical().id_salt("bus nets").max_height(200.0);
        list.show(ui, |ui| ui.label(members.join(" ")));
    }

    /// What can be done with a block or a bus that is the only thing selected.
    pub(super) fn block_menu(&self, ui: &mut egui::Ui, id: Id, actions: &mut Vec<Action>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let texts = &self.texts;
        if editor.page().blocks.contains_key(&id) {
            self.entry(ui, actions, &texts.block.go_in, Action::GoIn);
            self.entry(ui, actions, &texts.block.update, Action::UpdatePins);
            ui.separator();
        } else if editor.page().buses.contains_key(&id) {
            let members = editor.members_of(id);
            ui.add_enabled_ui(!members.is_empty(), |ui| {
                ui.menu_button(&texts.bus.take_out, |ui| {
                    let list = ScrollArea::vertical().max_height(320.0);
                    list.show(ui, |ui| {
                        for name in members {
                            let action = Action::TakeOut(id, name.clone());
                            self.entry(ui, actions, &name, action);
                        }
                    });
                });
            });
            ui.separator();
        }
    }

    /// The other blocks that can be laid out as those of the only part of the
    /// board that is selected.
    pub(super) fn twins_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let (Some(board), Some(editor)) = (self.board_editor(), self.editor()) else {
            return;
        };
        let mut selected = board.selection().iter();
        let (Some(only), None) = (selected.next(), selected.next()) else {
            return;
        };
        let twins = only
            .id()
            .map(|part| nova_layout::twins(editor.project(), part));
        let twins = twins.unwrap_or_default();
        let words = &self.texts.board;
        // Those of the innermost block first, and then of those around it.
        for twins in twins.chunk_by(|a, b| a.from == b.from) {
            let block = &twins[0].title;
            if let [only] = twins {
                let name = words.copy_layout.replace("{block}", block);
                let name = name.replace("{other}", &only.to_title);
                let action = Action::CopyLayout(vec![only.clone()]);
                self.entry(ui, actions, &name, action);
                continue;
            }
            let name = words.copy_layout_to.replace("{block}", block);
            ui.menu_button(name, |ui| {
                let list = ScrollArea::vertical().max_height(320.0);
                list.show(ui, |ui| {
                    let all = Action::CopyLayout(twins.to_vec());
                    self.entry(ui, actions, &words.all_others, all);
                    for twin in twins {
                        let action = Action::CopyLayout(vec![twin.clone()]);
                        self.entry(ui, actions, &twin.to_title, action);
                    }
                });
            });
        }
        if !twins.is_empty() {
            ui.separator();
        }
    }
}
