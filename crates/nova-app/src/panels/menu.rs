//! The menus at the top of a window.

use eframe::egui;
use nova_core::Arrangement;
use nova_layout::FanOut;

use crate::app::{Action, Export, NovaApp, Page, Window};

/// What is looked at, which decides what the menus have.
#[derive(Debug, Clone, Copy)]
struct Seen {
    on_plots: bool,
    on_scene: bool,
    on_simulation: bool,
    on_board: bool,
    on_sheet: bool,
    /// Whether this is the window to start from.
    on_start: bool,
    /// Whether a design is there and nothing hides it but a simulation.
    has_design: bool,
}

impl Seen {
    /// Whether the sheet, the board or what is drawn in their place is in
    /// sight.
    fn can_edit(&self) -> bool {
        self.has_design && !self.on_simulation && !self.on_start
    }
}

impl NovaApp {
    fn seen(&self) -> Seen {
        // What is behind files that are looked at is out of reach.
        let on_plots = self.here.plots.is_some();
        let on_scene = self.here.scene.is_some();
        // The sheet is out of sight while something is drawn in its place.
        let is_free = self.here.page.is_none();
        Seen {
            on_plots,
            on_scene,
            on_simulation: self.is_simulating() && !on_plots && !on_scene,
            on_board: is_free && self.window == Window::Board,
            on_sheet: is_free && self.window == Window::Schematic,
            on_start: self.window == Window::Start,
            has_design: self.document.is_some() && !on_plots && !on_scene,
        }
    }

    pub(super) fn menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let seen = self.seen();
        let texts = &self.texts.menu;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(&texts.file, |ui| self.file_menu(ui, actions, seen));
            if seen.can_edit() {
                ui.menu_button(&texts.edit, |ui| self.edit_menu(ui, actions, seen));
            }
            if seen.can_edit() || seen.on_plots || seen.on_scene || seen.on_simulation {
                ui.menu_button(&texts.view, |ui| self.view_menu(ui, actions, seen));
            }
            if seen.can_edit() && seen.on_board {
                ui.menu_button(&texts.design, |ui| self.board_design_menu(ui, actions));
            } else if seen.can_edit() && seen.on_sheet {
                ui.menu_button(&texts.design, |ui| self.sheet_design_menu(ui, actions));
            }
        });
    }

    fn file_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>, seen: Seen) {
        let texts = &self.texts.menu;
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
        if seen.has_design {
            ui.separator();
            self.entry(ui, actions, &texts.save, Action::Save);
        }
        if let Some(page) = self.here.page.as_ref().filter(|_| seen.can_edit()) {
            let (save_as, close) = match page {
                Page::Symbol(_) => (&texts.save_symbol_as, &texts.close_symbol),
                Page::Footprint(_) => (&texts.save_footprint_as, &texts.close_footprint),
            };
            self.entry(ui, actions, save_as, Action::SaveAs);
            self.entry(ui, actions, close, Action::ClosePage);
        }
        if seen.can_edit() && (seen.on_sheet || seen.on_board) {
            self.entry(ui, actions, &self.texts.artwork.ask, Action::BringIn);
        }
        if seen.can_edit() && seen.on_sheet {
            let pieces = &self.texts.pieces;
            self.entry(ui, actions, &pieces.ask, Action::AddProject);
            if self
                .editor()
                .is_some_and(|editor| !editor.selection().is_empty())
            {
                self.entry(ui, actions, &pieces.save, Action::SaveSelected);
            }
            let export = Action::Export;
            self.entry(ui, actions, &texts.export_svg, export(Export::Svg));
            self.entry(ui, actions, &texts.export_pdf, export(Export::Pdf));
            self.entry(ui, actions, &texts.export_netlist, export(Export::Netlist));
        }
        if seen.can_edit() && seen.on_board {
            self.entry(ui, actions, &self.texts.paper.ask, Action::Print);
            self.entry(ui, actions, &self.texts.body.ask, Action::Shape);
        }
        if seen.can_edit() && self.here.page.is_none() {
            self.entry(ui, actions, &self.texts.bom.ask, Action::ListBom);
            self.entry(ui, actions, &self.texts.fab.ask, Action::Fabricate);
        }
        ui.separator();
        let plots = &self.texts.plots;
        self.entry(ui, actions, &plots.open, Action::OpenPlots);
        self.entry(ui, actions, &plots.open_folder, Action::OpenPlotFolder);
        if seen.on_plots {
            self.entry(ui, actions, &plots.close, Action::ClosePage);
        }
        if seen.on_scene {
            self.entry(ui, actions, &self.texts.scene.close, Action::ClosePage);
        }
        if seen.on_simulation {
            let texts = &self.texts.simulation;
            self.entry(ui, actions, &texts.save, Action::SaveWaves);
            self.entry(ui, actions, &texts.close, Action::ClosePage);
        }
        ui.separator();
        let settings = &self.texts.settings;
        self.entry(ui, actions, &settings.ask, Action::Settings);
        self.entry(ui, actions, &settings.ask_keys, Action::ListKeys);
        if self.supply.is_some() {
            self.entry(ui, actions, &self.texts.library.ask, Action::ShowLibrary);
        }
        ui.separator();
        if seen.has_design {
            self.entry(ui, actions, &texts.close, Action::CloseProject);
        }
        if !seen.on_start {
            let close = &self.texts.windows.close;
            self.entry(ui, actions, close, Action::CloseWindow);
        }
        self.entry(ui, actions, &texts.quit, Action::Quit);
    }

    fn edit_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>, seen: Seen) {
        let texts = &self.texts.menu;
        let (steps, position) = self.steps();
        let undo = match position.checked_sub(1).map(|last| steps[last]) {
            Some(step) => &texts.undo_step.replace("{step}", step),
            None => &texts.undo,
        };
        self.entry(ui, actions, undo, Action::Undo);
        let redo = match steps.get(position) {
            Some(step) => &texts.redo_step.replace("{step}", step),
            None => &texts.redo,
        };
        self.entry(ui, actions, redo, Action::Redo);
        ui.separator();
        if seen.on_sheet || seen.on_board {
            self.entry(ui, actions, &texts.cut, Action::Cut);
            self.entry(ui, actions, &texts.copy, Action::Copy);
            self.entry(ui, actions, &texts.paste, Action::Paste);
        }
        self.entry(ui, actions, &texts.duplicate, Action::Duplicate);
        self.entry(ui, actions, &texts.delete, Action::Delete);
        self.entry(ui, actions, &texts.select_all, Action::SelectAll);
        if seen.on_sheet || seen.on_board {
            self.entry(ui, actions, &self.texts.find.ask, Action::Find);
        }
        ui.separator();
        self.entry(ui, actions, &texts.rotate, Action::Rotate);
        self.entry(ui, actions, &texts.flip, Action::Flip);
        self.arrange_menu(ui, actions);
        if seen.on_sheet || seen.on_board {
            self.group_entries(ui, actions);
        }
        match seen.on_sheet {
            true => self.entry(ui, actions, &self.texts.leads.title, Action::LeadOut),
            false => self.repeat_entry(ui, actions),
        }
        if seen.on_board {
            self.entry(ui, actions, &self.texts.board.lock, Action::Lock);
            self.fan_entries(ui, actions);
            let complete = &self.texts.board.complete;
            self.entry(ui, actions, complete, Action::Complete);
        }
        ui.separator();
        self.entry(ui, actions, &self.texts.ruler.measure, Action::Measure);
    }

    fn view_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>, seen: Seen) {
        let texts = &self.texts.menu;
        self.entry(ui, actions, &texts.zoom_in, Action::ZoomIn);
        self.entry(ui, actions, &texts.zoom_out, Action::ZoomOut);
        self.entry(ui, actions, &texts.zoom_to_fit, Action::ZoomToFit);
        ui.separator();
        if self.document.is_some() {
            self.entry(ui, actions, self.other_side(), Action::ToggleBoard);
            let both = &self.texts.board.show_both;
            self.entry(ui, actions, both, Action::ShowBoth);
        }
        let start = Action::ShowWindow(Window::Start);
        self.entry(ui, actions, &self.texts.windows.show_start, start);
        if !seen.can_edit() || !(seen.on_sheet || seen.on_board) {
            return;
        }
        ui.separator();
        self.entry(ui, actions, &self.texts.scene.title, Action::ToggleScene);
        self.entry(ui, actions, &self.texts.update.ask, Action::UpdateBoard);
    }

    /// What can be done with the whole design while the board is in sight.
    fn board_design_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        self.entry(ui, actions, &self.texts.menu.check, Action::Check);
        self.entry(ui, actions, &self.texts.lengths.title, Action::ListLengths);
        self.entry(ui, actions, &self.texts.numbering.ask, Action::Annotate);
        self.entry(ui, actions, &self.texts.setup.ask, Action::SetUpBoard);
        self.entry(ui, actions, &self.texts.parts.ask, Action::ListParts);
        self.entry(ui, actions, &self.texts.variants.ask, Action::ListVariants);
        let simulation = &self.texts.simulation.title;
        self.entry(ui, actions, simulation, Action::ToggleSimulation);
    }

    /// What can be done with the whole design while a sheet is in sight.
    fn sheet_design_menu(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let texts = &self.texts.menu;
        self.entry(ui, actions, &texts.number, Action::Annotate);
        self.entry(ui, actions, &texts.check, Action::Check);
        self.entry(ui, actions, &self.texts.parts.ask, Action::ListParts);
        self.entry(ui, actions, &self.texts.variants.ask, Action::ListVariants);
        let simulation = &self.texts.simulation.title;
        self.entry(ui, actions, simulation, Action::ToggleSimulation);
        ui.separator();
        let sheet = &self.texts.sheet;
        self.entry(ui, actions, &sheet.new, Action::NewSheet);
        self.entry(ui, actions, &sheet.next, Action::SheetBeside(false));
        self.entry(ui, actions, &sheet.before, Action::SheetBeside(true));
        let paper = &self.texts.heading.ask;
        self.entry(ui, actions, paper, Action::ChoosePaper);
        ui.separator();
        let block = &self.texts.block;
        self.entry(ui, actions, &block.new, Action::NewBlock);
        self.entry(ui, actions, &block.go_in, Action::GoIn);
        self.entry(ui, actions, &block.go_out, Action::GoOut);
        ui.separator();
        self.entry(ui, actions, &texts.new_symbol, Action::NewSymbol);
        let selected = self.selected_lib();
        ui.add_enabled_ui(selected.is_some(), |ui| {
            let action = Action::EditSymbol(selected.unwrap_or_default());
            self.entry(ui, actions, &texts.edit_symbol, action);
        });
        ui.separator();
        self.entry(ui, actions, &texts.new_footprint, Action::NewFootprint);
        let generate = &texts.generate_footprint;
        self.entry(ui, actions, generate, Action::GenerateFootprint);
        self.entry(ui, actions, &texts.edit_footprint, Action::ChooseFootprint);
    }

    pub(crate) fn repeat_entry(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let repeat = format!("{}…", self.texts.repeat.title);
        self.entry(ui, actions, &repeat, Action::Repeat);
    }

    /// The ways to lead the pads of the selected parts out.
    pub(crate) fn fan_entries(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let words = &self.texts.board;
        let ways = [
            (&words.fan_out, FanOut::Open),
            (&words.fan_to_zones, FanOut::ToZones),
        ];
        for (name, which) in ways {
            self.entry(ui, actions, name, Action::FanOut(which));
        }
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
}
