//! The menus, buttons and panels around the sheet.

mod context;
mod dialogs;
mod form;
mod inspector;
mod page;
mod repeat;
mod target;

pub(crate) use context::menu_point;
pub(crate) use form::{Reader, Rows, Values, choose_grid};
pub(crate) use inspector::{Edited, arrow_button, text_field};
pub(crate) use page::{ToolButton, numbered_list};
pub(crate) use repeat::{Repeat, Repeated};
pub(crate) use target::{Target, Targeted};

use std::rc::Rc;

use eframe::egui::{self, Button, Key, KeyboardShortcut, Modifiers};
use nova_core::{Arrangement, LabelKind};
use nova_schematic::Tool;

use crate::app::{Action, Export, NovaApp, Page};

impl NovaApp {
    pub(crate) fn panels(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui, actions));
        if self.plots.is_some() {
            return self.plot_panels(ui, actions);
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

    fn menu(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        // What is behind files that are looked at is out of reach.
        let on_plots = self.plots.is_some();
        let open = self.document.is_some() && !on_plots;
        // The sheet is out of sight while something is drawn in its place.
        let on_board = self.board_page().is_some();
        let on_sheet = self.page.is_none() && !on_board;
        let texts = &self.texts.menu;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(&texts.file, |ui| {
                entry(ui, actions, &texts.new, "Ctrl+N", Action::New);
                entry(ui, actions, &texts.open, "Ctrl+O", Action::Open);
                entry(ui, actions, &texts.import, "", Action::Import);
                ui.menu_button(&texts.recent, |ui| {
                    for path in self.recent.paths() {
                        if ui.button(path.display().to_string()).clicked() {
                            actions.push(Action::OpenPath(path.clone()));
                        }
                    }
                });
                if open {
                    ui.separator();
                    entry(ui, actions, &texts.save, "Ctrl+S", Action::Save);
                }
                if let Some(page) = self.page.as_ref().filter(|_| open) {
                    let (save_as, close) = match page {
                        Page::Symbol(_) => (&texts.save_symbol_as, &texts.close_symbol),
                        Page::Footprint(_) => (&texts.save_footprint_as, &texts.close_footprint),
                    };
                    entry(ui, actions, save_as, "", Action::SaveAs);
                    entry(ui, actions, close, "", Action::ClosePage);
                }
                if open && on_sheet {
                    let export = Action::Export;
                    entry(ui, actions, &texts.export_svg, "", export(Export::Svg));
                    entry(ui, actions, &texts.export_pdf, "", export(Export::Pdf));
                    entry(
                        ui,
                        actions,
                        &texts.export_netlist,
                        "",
                        export(Export::Netlist),
                    );
                }
                if open && self.page.is_none() {
                    entry(ui, actions, &self.texts.fab.ask, "", Action::Fabricate);
                }
                ui.separator();
                let plots = &self.texts.plots;
                entry(ui, actions, &plots.open, "", Action::OpenPlots);
                entry(ui, actions, &plots.open_folder, "", Action::OpenPlotFolder);
                if on_plots {
                    entry(ui, actions, &plots.close, "", Action::ClosePage);
                }
                ui.separator();
                if open {
                    entry(ui, actions, &texts.close, "", Action::CloseProject);
                }
                entry(ui, actions, &texts.quit, "Ctrl+Q", Action::Quit);
            });
            let zoom = |ui: &mut egui::Ui, actions: &mut Vec<Action>| {
                entry(ui, actions, &texts.zoom_in, "Ctrl++", Action::ZoomIn);
                entry(ui, actions, &texts.zoom_out, "Ctrl+-", Action::ZoomOut);
                entry(ui, actions, &texts.zoom_to_fit, "Home", Action::ZoomToFit);
            };
            if on_plots {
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
                entry(ui, actions, undo, "Ctrl+Z", Action::Undo);
                let redo = match redo {
                    Some(step) => &texts.redo_step.replace("{step}", step),
                    None => &texts.redo,
                };
                entry(ui, actions, redo, "Ctrl+Shift+Z", Action::Redo);
                ui.separator();
                if on_sheet {
                    entry(ui, actions, &texts.cut, "Ctrl+X", Action::Cut);
                    entry(ui, actions, &texts.copy, "Ctrl+C", Action::Copy);
                    entry(ui, actions, &texts.paste, "Ctrl+V", Action::Paste);
                }
                if !on_board {
                    entry(ui, actions, &texts.duplicate, "Ctrl+D", Action::Duplicate);
                }
                entry(ui, actions, &texts.delete, "Del", Action::Delete);
                entry(ui, actions, &texts.select_all, "Ctrl+A", Action::SelectAll);
                if on_sheet || on_board {
                    entry(ui, actions, &self.texts.find.ask, "Ctrl+F", Action::Find);
                }
                ui.separator();
                entry(ui, actions, &texts.rotate, "R", Action::Rotate);
                entry(ui, actions, &texts.flip, "F", Action::Flip);
                self.arrange_menu(ui, actions);
                if on_board {
                    let lock = &self.texts.board.lock;
                    entry(ui, actions, lock, "K", Action::Lock);
                }
                ui.separator();
                let measure = &self.texts.ruler.measure;
                entry(ui, actions, measure, "M", Action::Measure);
            });
            ui.menu_button(&texts.view, |ui| {
                zoom(ui, actions);
                if on_sheet || on_board {
                    ui.separator();
                    let name = self.other_side();
                    entry(ui, actions, name, "Ctrl+B", Action::ToggleBoard);
                    let split = match self.is_split {
                        true => &self.texts.board.show_one,
                        false => &self.texts.board.show_both,
                    };
                    entry(ui, actions, split, "Ctrl+Shift+B", Action::ToggleSplit);
                    let update = &self.texts.update.ask;
                    entry(ui, actions, update, "F8", Action::UpdateBoard);
                }
            });
            if on_board {
                ui.menu_button(&texts.design, |ui| {
                    entry(ui, actions, &texts.check, "", Action::Check);
                    entry(ui, actions, &self.texts.setup.ask, "", Action::SetUpBoard);
                });
            }
            if !on_sheet {
                return;
            }
            let selected = self.selected_lib();
            ui.menu_button(&texts.design, |ui| {
                entry(ui, actions, &texts.number, "", Action::Annotate);
                entry(ui, actions, &texts.check, "", Action::Check);
                ui.separator();
                entry(ui, actions, &texts.new_symbol, "", Action::NewSymbol);
                ui.add_enabled_ui(selected.is_some(), |ui| {
                    let action = Action::EditSymbol(selected.unwrap_or_default());
                    entry(ui, actions, &texts.edit_symbol, "", action);
                });
                ui.separator();
                entry(ui, actions, &texts.new_footprint, "", Action::NewFootprint);
                let action = Action::ChooseFootprint;
                entry(ui, actions, &texts.edit_footprint, "", action);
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
                    entry(ui, actions, name, "", Action::Arrange(how));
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
        if ui.add(button).on_hover_text("M").clicked() {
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
        let symbols = &editor.project().schematic.symbols;
        symbols.get(only)?.lib.clone()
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
        for (name, history, key, enabled, action) in [
            (
                &texts.undo,
                &texts.undo_history,
                "Ctrl+Z",
                undo,
                Action::Undo,
            ),
            (
                &texts.redo,
                &texts.redo_history,
                "Ctrl+Shift+Z",
                redo,
                Action::Redo,
            ),
        ] {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                let button = ui.add_enabled(enabled, Button::new(name));
                let button = button.on_hover_text(shortcut_text(ui.ctx(), key));
                if button.clicked() {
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
        let texts = &self.texts.tools;
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            for (name, key, choice) in [
                (&texts.select, "Esc", Tool::Select),
                (&texts.symbol, "P", place),
                (&texts.wire, "W", Tool::Wire { from: None }),
                (&texts.label, "L", label(LabelKind::Signal)),
                (&texts.power, "", label(LabelKind::Power)),
                (&texts.ground, "", label(LabelKind::Ground)),
                (&texts.no_connect, "Q", Tool::NoConnect),
                (&texts.highlight, "`", Tool::Highlight),
            ] {
                let is_present = !self.is_measuring() && is_same_tool(&choice, tool);
                let mut button = ui.selectable_label(is_present, name);
                if !key.is_empty() {
                    button = button.on_hover_text(key);
                }
                if button.clicked() {
                    actions.push(match choice {
                        // Which symbol is asked first.
                        Tool::Place { .. } => Action::ChooseSymbol,
                        choice => Action::Tool(choice),
                    });
                }
            }
            self.measure_button(ui, actions);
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
            for (name, key, action) in [
                (&texts.rotate, "R", Action::Rotate),
                (&texts.flip, "F", Action::Flip),
                (&texts.number, "", Action::Annotate),
                (&texts.check, "", Action::Check),
                (&texts.fit, "Home", Action::ZoomToFit),
            ] {
                action_button(ui, actions, name, key, action);
            }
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
                    if *kind == LabelKind::Signal {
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

/// A button of the row above a drawing, with the keys that do the same.
pub(crate) fn action_button(
    ui: &mut egui::Ui,
    actions: &mut Vec<Action>,
    name: &str,
    keys: &str,
    action: Action,
) {
    let mut button = ui.button(name);
    if !keys.is_empty() {
        button = button.on_hover_text(shortcut_text(ui.ctx(), keys));
    }
    if button.clicked() {
        actions.push(action);
    }
}

/// One line of a menu. The keys are shown as this system writes them.
fn entry(ui: &mut egui::Ui, actions: &mut Vec<Action>, name: &str, keys: &str, action: Action) {
    let mut button = Button::new(name);
    if !keys.is_empty() {
        button = button.shortcut_text(shortcut_text(ui.ctx(), keys));
    }
    if ui.add(button).clicked() {
        actions.push(action);
    }
}

/// `Ctrl+S` as `⌘S` on a Mac.
fn shortcut_text(ctx: &egui::Context, keys: &str) -> String {
    let Some(rest) = keys.strip_prefix("Ctrl+") else {
        return keys.to_string();
    };
    let (shift, key) = match rest.strip_prefix("Shift+") {
        Some(key) => (true, key),
        None => (false, rest),
    };
    let key = match key {
        "+" => Some(Key::Plus),
        "-" => Some(Key::Minus),
        other => Key::from_name(other),
    };
    let Some(key) = key else {
        return keys.to_string();
    };
    let modifiers = Modifiers {
        shift,
        ..Modifiers::COMMAND
    };
    ctx.format_shortcut(&KeyboardShortcut::new(modifiers, key))
}
