//! The menus, buttons and panels around the sheet.

mod blocks;
mod context;
mod dialogs;
mod form;
mod inspector;
mod page;
mod repeat;
mod settings;
mod sheets;
mod target;
mod variants;

pub(crate) use blocks::{BlockAsked, NewBlock};
pub(crate) use context::menu_point;
pub(crate) use form::{Reader, Rows, Values, choose_grid, read_length};
pub(crate) use inspector::{Edited, NetPins, arrow_button, text_field};
pub(crate) use page::{ToolButton, numbered_list};
pub(crate) use repeat::{Repeat, Repeated};
pub(crate) use settings::{Changed, Changing, Part};
pub(crate) use sheets::{Named, Naming};
pub(crate) use target::{Target, Targeted};
pub(crate) use variants::{Listed, Listing, call, is_fitted};

use std::rc::Rc;

use eframe::egui::{self, Button, Response};
use nova_core::{Arrangement, LabelKind, Sheet};
use nova_schematic::Tool;

use crate::app::{Action, Export, NovaApp, Page};
use crate::keys::{Deed, SHEET_PENS};

impl NovaApp {
    pub(crate) fn panels(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui, actions));
        if self.plots.is_some() {
            return self.plot_panels(ui, actions);
        }
        if self.scene.is_some() {
            return self.scene_panels(ui, actions);
        }
        if self.is_simulating() {
            return self.simulation_panels(ui, actions);
        }
        if self.document.is_none() {
            egui::CentralPanel::default().show(ui, |ui| self.welcome(ui, actions));
            return;
        }
        if let (Some(document), Some(page)) = (&self.document, &mut self.board)
            && (page.is_in_front() || self.is_split)
        {
            page.follow(&document.editor);
        }
        match &self.page {
            Some(_) => return self.page_panels(ui, actions),
            None if self.board_page().is_some() => return self.board_panels(ui, actions),
            None => {}
        }
        egui::Panel::top("actions").show(ui, |ui| self.actions(ui, actions));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        egui::Panel::bottom("sheets").show(ui, |ui| self.sheet_tabs(ui, actions));
        egui::Panel::left("tools")
            .default_size(104.0)
            .resizable(false)
            .show(ui, |ui| self.tools(ui, actions));
        egui::Panel::right("inspector")
            .default_size(260.0)
            .resizable(true)
            .show(ui, |ui| self.inspector(ui, actions));
        egui::CentralPanel::no_frame().show(ui, |ui| self.drawings(ui, actions));
    }

    /// The sheet or the board, or both of them with a line above the one that
    /// is worked on.
    pub(crate) fn drawings(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let is_on_board = self.board_page().is_some();
        if !self.is_split {
            return match is_on_board {
                true => self.board_canvas(ui, actions),
                false => self.canvas(ui, actions),
            };
        }
        let whole = ui.available_rect_before_wrap();
        let (mut left, mut right) = whole.split_left_right_at_fraction(0.5);
        left.max.x -= 1.0;
        right.min.x += 1.0;
        let mut show = |area, is_board| {
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
            match is_board {
                true => self.board_canvas(&mut ui, actions),
                false => self.canvas(&mut ui, actions),
            }
            if is_board == is_on_board {
                let line = egui::Stroke::new(2.0, ui.visuals().selection.bg_fill);
                ui.painter().hline(area.x_range(), area.top() + 1.0, line);
            }
        };
        show(left, false);
        show(right, true);
    }

    fn menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        // What is behind files that are looked at is out of reach.
        let on_plots = self.plots.is_some();
        let on_scene = self.scene.is_some();
        let on_simulation = self.is_simulating() && !on_plots && !on_scene;
        let is_there = self.document.is_some() && !on_plots && !on_scene;
        let open = is_there && !on_simulation;
        // The sheet is out of sight while something is drawn in its place.
        let on_board = self.board_page().is_some();
        let on_sheet = self.page.is_none() && !on_board;
        let texts = &self.texts.menu;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(&texts.file, |ui| {
                self.entry(ui, actions, &texts.new, Action::New);
                self.entry(ui, actions, &texts.open, Action::Open);
                self.entry(ui, actions, &texts.import, Action::Import);
                ui.menu_button(&texts.recent, |ui| {
                    for path in self.recent.paths() {
                        if ui.button(path.display().to_string()).clicked() {
                            actions.push(Action::OpenPath(path.clone()));
                        }
                    }
                });
                if is_there {
                    ui.separator();
                    self.entry(ui, actions, &texts.save, Action::Save);
                }
                if let Some(page) = self.page.as_ref().filter(|_| open) {
                    let (save_as, close) = match page {
                        Page::Symbol(_) => (&texts.save_symbol_as, &texts.close_symbol),
                        Page::Footprint(_) => (&texts.save_footprint_as, &texts.close_footprint),
                    };
                    self.entry(ui, actions, save_as, Action::SaveAs);
                    self.entry(ui, actions, close, Action::ClosePage);
                }
                if open && on_sheet {
                    let export = Action::Export;
                    self.entry(ui, actions, &texts.export_svg, export(Export::Svg));
                    self.entry(ui, actions, &texts.export_pdf, export(Export::Pdf));
                    let netlist = &texts.export_netlist;
                    self.entry(ui, actions, netlist, export(Export::Netlist));
                }
                if open && self.page.is_none() {
                    self.entry(ui, actions, &self.texts.fab.ask, Action::Fabricate);
                }
                ui.separator();
                let plots = &self.texts.plots;
                self.entry(ui, actions, &plots.open, Action::OpenPlots);
                self.entry(ui, actions, &plots.open_folder, Action::OpenPlotFolder);
                if on_plots {
                    self.entry(ui, actions, &plots.close, Action::ClosePage);
                }
                if on_scene {
                    let close = &self.texts.scene.close;
                    self.entry(ui, actions, close, Action::ClosePage);
                }
                if on_simulation {
                    let words = &self.texts.simulation;
                    self.entry(ui, actions, &words.save, Action::SaveWaves);
                    self.entry(ui, actions, &words.close, Action::ClosePage);
                }
                ui.separator();
                let settings = &self.texts.settings;
                self.entry(ui, actions, &settings.ask, Action::Settings);
                self.entry(ui, actions, &settings.ask_keys, Action::ListKeys);
                ui.separator();
                if is_there {
                    self.entry(ui, actions, &texts.close, Action::CloseProject);
                }
                self.entry(ui, actions, &texts.quit, Action::Quit);
            });
            let zoom = |ui: &mut egui::Ui, actions: &mut Vec<Action>| {
                self.entry(ui, actions, &texts.zoom_in, Action::ZoomIn);
                self.entry(ui, actions, &texts.zoom_out, Action::ZoomOut);
                self.entry(ui, actions, &texts.zoom_to_fit, Action::ZoomToFit);
            };
            if on_plots || on_scene || on_simulation {
                ui.menu_button(&texts.view, |ui| zoom(ui, actions));
            }
            if !open {
                return;
            }
            let (steps, position) = self.steps();
            let undo = position.checked_sub(1).map(|last| steps[last]);
            let redo = steps.get(position);
            ui.menu_button(&texts.edit, |ui| {
                let undo = match undo {
                    Some(step) => &texts.undo_step.replace("{step}", step),
                    None => &texts.undo,
                };
                self.entry(ui, actions, undo, Action::Undo);
                let redo = match redo {
                    Some(step) => &texts.redo_step.replace("{step}", step),
                    None => &texts.redo,
                };
                self.entry(ui, actions, redo, Action::Redo);
                ui.separator();
                if on_sheet {
                    self.entry(ui, actions, &texts.cut, Action::Cut);
                    self.entry(ui, actions, &texts.copy, Action::Copy);
                    self.entry(ui, actions, &texts.paste, Action::Paste);
                }
                if !on_board {
                    self.entry(ui, actions, &texts.duplicate, Action::Duplicate);
                }
                self.entry(ui, actions, &texts.delete, Action::Delete);
                self.entry(ui, actions, &texts.select_all, Action::SelectAll);
                if on_sheet || on_board {
                    self.entry(ui, actions, &self.texts.find.ask, Action::Find);
                }
                ui.separator();
                self.entry(ui, actions, &texts.rotate, Action::Rotate);
                self.entry(ui, actions, &texts.flip, Action::Flip);
                self.arrange_menu(ui, actions);
                if on_board {
                    let lock = &self.texts.board.lock;
                    self.entry(ui, actions, lock, Action::Lock);
                }
                ui.separator();
                let measure = &self.texts.ruler.measure;
                self.entry(ui, actions, measure, Action::Measure);
            });
            ui.menu_button(&texts.view, |ui| {
                zoom(ui, actions);
                if on_sheet || on_board {
                    ui.separator();
                    let name = self.other_side();
                    self.entry(ui, actions, name, Action::ToggleBoard);
                    let split = match self.is_split {
                        true => &self.texts.board.show_one,
                        false => &self.texts.board.show_both,
                    };
                    self.entry(ui, actions, split, Action::ToggleSplit);
                    let scene = &self.texts.scene.title;
                    self.entry(ui, actions, scene, Action::ToggleScene);
                    let update = &self.texts.update.ask;
                    self.entry(ui, actions, update, Action::UpdateBoard);
                }
            });
            if on_board {
                ui.menu_button(&texts.design, |ui| {
                    self.entry(ui, actions, &texts.check, Action::Check);
                    let lengths = &self.texts.lengths.title;
                    self.entry(ui, actions, lengths, Action::ListLengths);
                    self.entry(ui, actions, &self.texts.setup.ask, Action::SetUpBoard);
                    let variants = &self.texts.variants.ask;
                    self.entry(ui, actions, variants, Action::ListVariants);
                    let simulation = &self.texts.simulation.title;
                    self.entry(ui, actions, simulation, Action::ToggleSimulation);
                });
            }
            if !on_sheet {
                return;
            }
            let selected = self.selected_lib();
            ui.menu_button(&texts.design, |ui| {
                self.entry(ui, actions, &texts.number, Action::Annotate);
                self.entry(ui, actions, &texts.check, Action::Check);
                let variants = &self.texts.variants.ask;
                self.entry(ui, actions, variants, Action::ListVariants);
                let simulation = &self.texts.simulation.title;
                self.entry(ui, actions, simulation, Action::ToggleSimulation);
                ui.separator();
                self.entry(ui, actions, &self.texts.sheet.new, Action::NewSheet);
                let beside = Action::SheetBeside;
                self.entry(ui, actions, &self.texts.sheet.next, beside(false));
                self.entry(ui, actions, &self.texts.sheet.before, beside(true));
                ui.separator();
                let block = &self.texts.block;
                self.entry(ui, actions, &block.new, Action::NewBlock);
                self.entry(ui, actions, &block.go_in, Action::GoIn);
                self.entry(ui, actions, &block.go_out, Action::GoOut);
                ui.separator();
                self.entry(ui, actions, &texts.new_symbol, Action::NewSymbol);
                ui.add_enabled_ui(selected.is_some(), |ui| {
                    let action = Action::EditSymbol(selected.unwrap_or_default());
                    self.entry(ui, actions, &texts.edit_symbol, action);
                });
                ui.separator();
                self.entry(ui, actions, &texts.new_footprint, Action::NewFootprint);
                let action = Action::GenerateFootprint;
                self.entry(ui, actions, &texts.generate_footprint, action);
                let action = Action::ChooseFootprint;
                self.entry(ui, actions, &texts.edit_footprint, action);
            });
        });
    }

    /// The ways to line up what is selected.
    pub(crate) fn arrange_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let texts = &self.texts.arrange;
        ui.menu_button(&texts.title, |ui| {
            for how in Arrangement::ALL {
                if how == Arrangement::Top || how == Arrangement::Across {
                    ui.separator();
                }
                let name = match how {
                    Arrangement::Left => &texts.left,
                    Arrangement::Center => &texts.center,
                    Arrangement::Right => &texts.right,
                    Arrangement::Top => &texts.top,
                    Arrangement::Middle => &texts.middle,
                    Arrangement::Bottom => &texts.bottom,
                    Arrangement::Across => &texts.across,
                    Arrangement::Down => &texts.down,
                };
                let is_enough = self.selected_count() >= how.least();
                ui.add_enabled_ui(is_enough, |ui| {
                    self.entry(ui, actions, name, Action::Arrange(how));
                });
            }
        });
    }

    /// How many things are selected of what is worked on.
    fn selected_count(&self) -> usize {
        match (&self.page, self.board_page()) {
            (Some(page), _) => page.selected_count(),
            (None, Some(board)) => board.editor().selection().len(),
            (None, None) => self.editor().map_or(0, |editor| editor.selection().len()),
        }
    }

    /// The button that takes the ruler in hand, in a column of tools.
    pub(crate) fn measure_button(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let button = Button::selectable(self.is_measuring(), &self.texts.ruler.measure);
        let keys = self.keys_of(ui.ctx(), &Action::Measure);
        if on_hover(ui.add(button), &keys).clicked() {
            actions.push(Action::Measure);
        }
    }

    /// The library symbol of the only part that is selected.
    fn selected_lib(&self) -> Option<String> {
        let editor = self.editor()?;
        let mut selected = editor.selection().iter();
        let (Some(only), None) = (selected.next(), selected.next()) else {
            return None;
        };
        editor.page().symbols.get(only)?.lib.clone()
    }

    /// The names of the steps of what is being edited, in the order they were
    /// taken, and how many of them are in effect.
    fn steps(&self) -> (Vec<&str>, usize) {
        if let Some(page) = &self.page {
            page.steps()
        } else if let Some(editor) = self.editor() {
            let history = editor.history();
            let mut names: Vec<&str> = history.undo_names().collect();
            names.reverse();
            names.extend(history.redo_names());
            (names, history.position())
        } else {
            (Vec::new(), 0)
        }
    }

    /// Undo and redo, each with an arrow close to it, which opens the history.
    pub(crate) fn undo_buttons(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let texts = &self.texts.actions;
        let (steps, position) = self.steps();
        let (undo, redo) = (position > 0, position < steps.len());
        for (name, history, enabled, action) in [
            (&texts.undo, &texts.undo_history, undo, Action::Undo),
            (&texts.redo, &texts.redo_history, redo, Action::Redo),
        ] {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                let button = ui.add_enabled(enabled, Button::new(name));
                let keys = self.keys_of(ui.ctx(), &action);
                if on_hover(button, &keys).clicked() {
                    actions.push(action);
                }
                self.history_popup(ui, history, actions);
            });
        }
    }

    fn welcome(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let texts = &self.texts.welcome;
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() / 4.0);
            ui.heading("Nova");
            ui.add_space(12.0);
            if ui.button(&texts.new).clicked() {
                actions.push(Action::New);
            }
            if ui.button(&texts.open).clicked() {
                actions.push(Action::Open);
            }
            if ui.button(&texts.import).clicked() {
                actions.push(Action::Import);
            }
            if !self.recent.paths().is_empty() {
                ui.add_space(24.0);
                ui.label(&texts.recent);
                for path in self.recent.paths() {
                    if ui.link(path.display().to_string()).clicked() {
                        actions.push(Action::OpenPath(path.clone()));
                    }
                }
            }
        });
    }

    /// What the pointer does on the sheet, one button below the other.
    fn tools(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(tool) = self.editor().map(|editor| editor.tool()) else {
            return;
        };
        let label = |kind| Tool::Label {
            name: String::new(),
            kind,
        };
        let place = Tool::Place {
            lib: String::new(),
            turn: 0,
            flip: false,
        };
        let block = Tool::Block {
            name: String::new(),
            sheet: Sheet::new("", ""),
            from: None,
        };
        let texts = &self.texts.tools;
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            for (name, deed, choice) in [
                (&texts.select, Deed::Cancel, Tool::Select),
                (&texts.symbol, Deed::Symbol, place),
                (&texts.wire, Deed::Wire, Tool::Wire { from: None }),
                (&texts.label, Deed::Label, label(LabelKind::Signal)),
                (
                    &texts.global_label,
                    Deed::GlobalLabel,
                    label(LabelKind::Global),
                ),
                (&texts.power, Deed::Power, label(LabelKind::Power)),
                (&texts.ground, Deed::Ground, label(LabelKind::Ground)),
                (&texts.port, Deed::Port, label(LabelKind::Port)),
                (&texts.no_connect, Deed::NoConnect, Tool::NoConnect),
                (&texts.bus, Deed::Bus, Tool::Bus { from: None }),
                (&texts.block, Deed::Block, block),
                (&texts.highlight, Deed::Highlight, Tool::Highlight),
            ] {
                let is_present = !self.is_measuring() && is_same_tool(&choice, tool);
                let button = ui.selectable_label(is_present, name);
                let keys = self.settings.keys.text(ui.ctx(), deed);
                if on_hover(button, &keys).clicked() {
                    actions.push(match choice {
                        // Which symbol or sheet is asked first.
                        Tool::Place { .. } => Action::ChooseSymbol,
                        Tool::Block { .. } => Action::NewBlock,
                        choice => Action::Tool(choice),
                    });
                }
            }
            self.measure_button(ui, actions);
            ui.separator();
            for (deed, kind) in SHEET_PENS {
                let is_present = matches!(tool, Tool::Draw(pen) if pen.kind() == kind);
                let is_present = is_present && !self.is_measuring();
                let button = ui.selectable_label(is_present, self.texts.shapes.of(kind));
                let keys = self.settings.keys.text(ui.ctx(), deed);
                if on_hover(button, &keys).clicked() {
                    actions.push(Action::Draw(kind));
                }
            }
        });
    }

    /// What can be done with the design and the selection.
    fn actions(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let texts = Rc::clone(&self.texts);
        let texts = &texts.actions;
        let tool = editor.tool().clone();
        ui.horizontal_wrapped(|ui| {
            self.board_button(ui, actions);
            ui.separator();
            self.undo_buttons(ui, actions);
            for (name, action) in [
                (&texts.rotate, Action::Rotate),
                (&texts.flip, Action::Flip),
                (&texts.number, Action::Annotate),
                (&texts.check, Action::Check),
                (&texts.fit, Action::ZoomToFit),
            ] {
                self.action_button(ui, actions, name, action);
            }
            self.choose_variant(ui, actions);
            if let Tool::Label { name, kind } = &tool {
                ui.separator();
                let title = ui.label(&texts.net_name);
                let mut text = name.clone();
                let field = ui
                    .add(egui::TextEdit::singleline(&mut text).desired_width(100.0))
                    .labelled_by(title.id);
                if std::mem::take(&mut self.focus_label) {
                    field.request_focus();
                }
                if field.changed() {
                    if matches!(
                        kind,
                        LabelKind::Signal | LabelKind::Global | LabelKind::Port
                    ) {
                        self.label_name.clone_from(&text);
                    }
                    let tool = Tool::Label {
                        name: text,
                        kind: *kind,
                    };
                    if let Some(editor) = self.editor_mut() {
                        editor.set_tool(tool);
                    }
                }
            }
        });
    }

    pub(crate) fn status(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some(cursor) = self.cursor {
                let millimeters = |value: i64| value as f64 / 1e6;
                ui.monospace(format!(
                    "x {:8.2} mm  y {:8.2} mm",
                    millimeters(cursor.x),
                    millimeters(cursor.y)
                ));
                ui.separator();
            }
            let measured = self
                .ruler
                .as_ref()
                .and_then(|ruler| ruler.result(&self.texts));
            ui.label(measured.as_ref().unwrap_or(&self.message));
        });
    }
}

/// Whether two tools are the same, whatever they are used for.
fn is_same_tool(a: &Tool, b: &Tool) -> bool {
    match (a, b) {
        (Tool::Label { kind: a, .. }, Tool::Label { kind: b, .. }) => a == b,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

impl NovaApp {
    /// A button of the row above a drawing, with the keys that do the same.
    pub(crate) fn action_button(
        &self,
        ui: &mut egui::Ui,
        actions: &mut Vec<Action>,
        name: &str,
        action: Action,
    ) {
        let button = ui.button(name);
        if on_hover(button, &self.keys_of(ui.ctx(), &action)).clicked() {
            actions.push(action);
        }
    }

    /// One line of a menu, with the keys that do the same.
    fn entry(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>, name: &str, action: Action) {
        let mut button = Button::new(name);
        let keys = self.keys_of(ui.ctx(), &action);
        if !keys.is_empty() {
            button = button.shortcut_text(keys);
        }
        if ui.add(button).clicked() {
            actions.push(action);
        }
    }

    /// The keys that ask for an action, as they are shown. Empty if there are
    /// none.
    fn keys_of(&self, ctx: &egui::Context, action: &Action) -> String {
        let deed = Deed::of(action);
        deed.map_or(String::new(), |deed| self.settings.keys.text(ctx, deed))
    }
}

/// Shows keys while the pointer is on something, if there are any.
pub(crate) fn on_hover(response: Response, keys: &str) -> Response {
    match keys {
        "" => response,
        keys => response.on_hover_text(keys),
    }
}
