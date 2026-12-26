//! Simulating the schematic, and looking at what came out.

mod axis;
mod curve;
mod form;
mod plot;
mod run;

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use eframe::egui::{self, Button, Grid, Label, Role, ScrollArea, Sense, Vec2, WidgetInfo};
use nova_core::{Analysis, Board, Project, Schematic, Simulation};
use nova_parser::utils::fs::write_replacing;
use nova_schematic::{Editor, SIMULATIONS_STEP};
use nova_sim::{Engine, Trouble, Waves, write_value};

use crate::app::{Action, NovaApp, Window};
use crate::language::Texts;

use form::{Draft, kind_name, kinds, own_name};
use plot::{Plot, paint_key};
use run::{End, Job, Outcome, Running};

/// The simulations of the design, and their results.
#[derive(Debug, Default)]
pub(crate) struct SimulationPage {
    /// Whether it is in front of the design. The results are kept if not.
    is_shown: bool,
    /// The place in the list of the one that is looked at.
    chosen: usize,
    draft: Option<Draft>,
    /// The one that is being worked out, by its name.
    running: Option<(String, Running)>,
    /// How each ended the last time, by its name.
    ends: HashMap<String, Ended>,
    /// Whether there was no ngspice to run one with.
    is_without_engine: bool,
}

/// How a simulation ended.
#[derive(Debug)]
struct Ended {
    result: Result<Box<Outcome>, Vec<Trouble>>,
    /// What it was then, and the schematic in the variant that was shown.
    of: Option<(Simulation, Schematic)>,
    /// Whether the design is another one now, and the state of it for which
    /// this was found out.
    is_old: (u64, bool),
}

/// What is to be done with the list of simulations.
enum Asked {
    Choose(usize),
    Add(Analysis),
    Copy,
    Remove,
}

impl SimulationPage {
    /// Follows the design and what is being worked out. Returns what to say
    /// about it.
    fn follow(&mut self, ctx: &egui::Context, editor: &Editor, texts: &Texts) -> Option<String> {
        let simulations = &editor.project().schematic.simulations;
        self.chosen = self.chosen.min(simulations.len().saturating_sub(1));
        let of = (self.chosen, editor.revision());
        if self.draft.as_ref().is_none_or(|draft| draft.of != of) {
            let simulation = simulations.get(self.chosen).cloned();
            self.draft = simulation.map(|simulation| Draft::new(of, simulation));
        }
        let message = self.take_end(ctx, texts);
        if let Some(simulation) = simulations.get(self.chosen)
            && let Some(ended) = self.ends.get_mut(&simulation.name)
        {
            ended.follow(editor, simulation);
        }
        message
    }

    /// Keeps the results once they are there.
    fn take_end(&mut self, ctx: &egui::Context, texts: &Texts) -> Option<String> {
        let words = &texts.simulation;
        let (_, running) = self.running.as_ref()?;
        let Some((job, end)) = running.end() else {
            // The time that it takes is counted.
            ctx.request_repaint_after(Duration::from_millis(200));
            return None;
        };
        let time = write_value(
            running.start.elapsed().as_secs_f64(),
            nova_sim::Unit::Second,
        );
        let (name, _) = self.running.take()?;
        let (result, message) = match end {
            End::Stopped => return Some(words.stopped.clone()),
            End::Failed(troubles) => (Err(troubles), words.failed.clone()),
            End::Done(outcome) => (Ok(outcome), words.done.replace("{time}", &time)),
        };
        let before = self.ends.remove(&name);
        let mut ended = Ended {
            result,
            of: job.map(|job| (job.simulation, job.project.schematic)),
            is_old: (u64::MAX, false),
        };
        let before = before.and_then(|ended| ended.result.ok()?.plot);
        if let (Ok(outcome), Some(before)) = (&mut ended.result, before)
            && let Some(plot) = &mut outcome.plot
        {
            plot.look_as(before);
        }
        self.ends.insert(name, ended);
        Some(message)
    }

    /// Keeps the results of a simulation that has another name now.
    fn rename(&mut self, old: &str, new: &str) {
        if let Some(ended) = self.ends.remove(old) {
            self.ends.insert(new.to_string(), ended);
        }
        if let Some((name, _)) = self.running.as_mut().filter(|(name, _)| name == old) {
            *name = new.to_string();
        }
    }

    /// How the simulation that is looked at ended.
    fn ended(&mut self) -> Option<&mut Ended> {
        let name = &self.draft.as_ref()?.simulation.name;
        self.ends.get_mut(name)
    }

    fn plot(&mut self) -> Option<&mut Plot> {
        self.ended()?.result.as_mut().ok()?.plot.as_mut()
    }
}

impl Ended {
    /// Finds out whether the design is still the one that was simulated.
    fn follow(&mut self, editor: &Editor, simulation: &Simulation) {
        let revision = editor.revision();
        if self.is_old.0 == revision {
            return;
        }
        let is_same = self.of.as_mut().is_some_and(|(known, schematic)| {
            // The others do not matter, and neither does its name.
            known.name.clone_from(&simulation.name);
            let now = editor.project().schematic.in_variant(editor.variant());
            schematic.simulations.clone_from(&now.simulations);
            known == simulation && *schematic == *now
        });
        self.is_old = (revision, !is_same);
    }
}

impl NovaApp {
    /// Whether the simulations are in front of the schematic, in the window for
    /// that.
    pub(crate) fn is_simulating(&self) -> bool {
        let is_shown = self.simulation.as_ref().is_some_and(|page| page.is_shown);
        is_shown && self.window == Window::Schematic
    }

    /// Does what was asked for to the simulations. Returns `false` if they are
    /// not in front, or if it is about something else.
    pub(crate) fn perform_on_simulation(&mut self, action: &Action, ctx: &egui::Context) -> bool {
        if self.here.plots.is_some() {
            return false;
        }
        if !self.is_simulating() {
            let is_asked = *action == Action::ToggleSimulation;
            if is_asked && self.document.is_some() {
                self.commit_fields();
                self.open_window(Window::Schematic);
                let state = self.state_mut(Window::Schematic);
                state.cursor = None;
                state.message.clear();
                self.simulation.get_or_insert_default().is_shown = true;
            }
            return is_asked;
        }
        let Some(page) = &mut self.simulation else {
            return false;
        };
        match action {
            action if action.is_of_program() => return false,
            // The view in space is in the other window.
            Action::SetVariant(_) | Action::ToggleScene => return false,
            Action::ToggleSimulation | Action::ClosePage => self.leave_simulation(),
            Action::Show(_) => {
                self.leave_simulation();
                return false;
            }
            Action::Simulate => self.start_simulation(ctx),
            Action::StopSimulation => {
                if let Some((_, running)) = &page.running {
                    running.stop();
                }
            }
            Action::SaveWaves => {
                let dialog = rfd::FileDialog::new()
                    .set_title(&self.texts.simulation.save)
                    .add_filter("CSV", &["csv"])
                    .set_file_name("waves.csv");
                if let Some(file) = dialog.save_file() {
                    self.save_waves(&file);
                }
            }
            Action::Undo | Action::Redo => {
                self.commit_fields();
                let is_undo = *action == Action::Undo;
                let (can_undo, can_redo) = self.simulation_steps();
                if let Some(editor) = self.editor_mut() {
                    // Only what can be seen here.
                    if is_undo && can_undo {
                        editor.undo();
                    } else if !is_undo && can_redo {
                        editor.redo();
                    }
                }
            }
            Action::ZoomIn | Action::ZoomOut => {
                let times = if *action == Action::ZoomIn { 0.8 } else { 1.25 };
                if let Some(plot) = page.plot() {
                    plot.zoom(times);
                }
            }
            Action::ZoomToFit => {
                if let Some(plot) = page.plot() {
                    plot.fit();
                }
            }
            Action::Cancel => {
                if let Some(plot) = page.plot() {
                    plot.unmark();
                }
            }
            // The rest is about the design, which is out of sight.
            _ => {}
        }
        true
    }

    /// Goes back to the design. What is being worked out is stopped.
    pub(crate) fn leave_simulation(&mut self) {
        // It was about the simulation.
        self.here.message.clear();
        self.commit_fields();
        if let Some(page) = &mut self.simulation {
            page.is_shown = false;
            page.running = None;
        }
    }

    /// Whether the last step that was taken, or taken back, changed the
    /// simulations. Others could not be seen here.
    fn simulation_steps(&self) -> (bool, bool) {
        let Some(editor) = self.editor() else {
            return (false, false);
        };
        let history = editor.history();
        let is_it = |name: Option<&str>| name == Some(SIMULATIONS_STEP);
        (
            is_it(history.undo_names().next()),
            is_it(history.redo_names().next()),
        )
    }

    /// Puts what was typed about a simulation into the design.
    pub(crate) fn commit_simulation(&mut self) {
        let Some(page) = &mut self.simulation else {
            return;
        };
        let Some(draft) = page.draft.take_if(|draft| draft.is_typed) else {
            return;
        };
        let (number, revision) = draft.of;
        let Some(document) = &mut self.document else {
            return;
        };
        let editor = &mut document.editor;
        let mut simulations = editor.project().schematic.simulations.clone();
        let known = simulations.get_mut(number);
        let Some(known) = known.filter(|_| editor.revision() == revision) else {
            return;
        };
        let new = draft.read();
        let (old_name, new_name) = (known.name.clone(), new.name.clone());
        *known = new;
        match editor.set_simulations(simulations) {
            Ok(()) if old_name != new_name => page.rename(&old_name, &new_name),
            Ok(()) => {}
            Err(error) => self.here.message = error.to_string(),
        }
    }

    /// The ngspice that the user chose, or else one that is found.
    fn engine(&self) -> Option<Engine> {
        match self.settings.ngspice.trim() {
            "" => Engine::find(),
            program => Some(Engine::at(program)),
        }
    }

    /// Begins to work out the simulation that is looked at.
    fn start_simulation(&mut self, ctx: &egui::Context) {
        self.here.message.clear();
        self.commit_fields();
        // Something that was typed cannot be like that.
        if !self.here.message.is_empty() {
            return;
        }
        let engine = self.engine();
        let (Some(document), Some(page)) = (&self.document, &mut self.simulation) else {
            return;
        };
        let editor = &document.editor;
        let project = editor.project();
        let Some(simulation) = project.schematic.simulations.get(page.chosen) else {
            return;
        };
        page.is_without_engine = engine.is_none();
        let Some(engine) = engine else {
            return;
        };
        let job = Job {
            project: Project {
                id: project.id,
                name: project.name.clone(),
                schematic: (project.schematic.in_variant(editor.variant())).into_owned(),
                board: Board::default(),
                libraries: project.libraries.clone(),
            },
            manifest: document.manifest().to_path_buf(),
            simulation: simulation.clone(),
            engine,
        };
        // One that is still running ends before.
        page.running = None;
        match Running::new(job, ctx) {
            Ok(running) => page.running = Some((simulation.name.clone(), running)),
            Err(error) => self.report(error.to_string()),
        }
    }

    /// Writes the results that are looked at as a table for other programs.
    pub fn save_waves(&mut self, path: &Path) {
        let ended = self.simulation.as_mut().and_then(SimulationPage::ended);
        let Some(Ok(outcome)) = ended.map(|ended| &ended.result) else {
            return;
        };
        let texts = &self.texts.files;
        let file = path.display().to_string();
        if crate::app::is_design_file(path) {
            return self.report(texts.over_design.replace("{file}", &file));
        }
        match write_replacing(path, outcome.waves.csv()) {
            Ok(()) => self.here.message = texts.wrote.replace("{file}", &file),
            Err(error) => self.report(format!("{file}: {error}")),
        }
    }

    pub(crate) fn simulation_panels(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(mut page) = self.simulation.take() else {
            return;
        };
        let Some(editor) = self.editor() else {
            return;
        };
        if let Some(message) = page.follow(ui.ctx(), editor, &self.texts) {
            self.here.message = message;
        }
        let texts = std::sync::Arc::clone(&self.texts);
        egui::Panel::top("actions").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| self.simulation_buttons(ui, &mut page, actions));
        });
        egui::Panel::bottom("status").show(ui, |ui| match &*self.here.message {
            "" => ui.weak(&texts.simulation.hint),
            message => ui.label(message),
        });
        let mut asked = None;
        let mut is_done = false;
        egui::Panel::left("simulations")
            .default_size(330.0)
            .resizable(true)
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    let Some(editor) = self.editor() else {
                        return;
                    };
                    asked = list(ui, page.chosen, editor.project(), &texts);
                    if let Some(draft) = &mut page.draft {
                        ui.separator();
                        let edited = draft.show(ui, editor.project(), &texts);
                        is_done = edited.done && !edited.given_up;
                        if edited.given_up {
                            page.draft = None;
                        }
                    }
                });
            });
        egui::Panel::right("inspector")
            .default_size(300.0)
            .resizable(true)
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.heading(&texts.simulation.results);
                    if let Some(ended) = page.ended() {
                        results(ui, ended, &texts, actions);
                    }
                });
            });
        egui::CentralPanel::no_frame().show(ui, |ui| surface(ui, &mut page, &texts, actions));
        self.simulation = Some(page);
        if is_done || asked.is_some() {
            self.commit_simulation();
        }
        if let Some(asked) = asked {
            self.change_simulations(asked);
        }
    }

    fn simulation_buttons(
        &self,
        ui: &mut egui::Ui,
        page: &mut SimulationPage,
        actions: &mut Vec<Action>,
    ) {
        let texts = &self.texts;
        let words = &texts.simulation;
        self.action_button(ui, actions, &texts.buttons.close, Action::ClosePage);
        ui.separator();
        match &page.running {
            Some((name, running)) => {
                self.action_button(ui, actions, &words.stop, Action::StopSimulation);
                let time = running.start.elapsed().as_secs().to_string();
                let text = words.running.replace("{name}", name);
                ui.label(text.replace("{time}", &time));
            }
            None => {
                ui.add_enabled_ui(page.draft.is_some(), |ui| {
                    self.action_button(ui, actions, &words.run, Action::Simulate);
                });
            }
        }
        ui.separator();
        let (can_undo, can_redo) = self.simulation_steps();
        let is_typed = page.draft.as_ref().is_some_and(|draft| draft.is_typed);
        let has_waves = page.ended().is_some_and(|ended| ended.result.is_ok());
        let has_plot = page.plot().is_some();
        for (name, action, is_possible) in [
            (&texts.actions.undo, Action::Undo, can_undo || is_typed),
            (&texts.actions.redo, Action::Redo, can_redo && !is_typed),
            (&texts.actions.fit, Action::ZoomToFit, has_plot),
            (&words.save, Action::SaveWaves, has_waves),
        ] {
            ui.add_enabled_ui(is_possible, |ui| {
                self.action_button(ui, actions, name, action);
            });
        }
        self.choose_variant(ui, actions);
    }

    /// Changes which simulations there are, or which one is looked at.
    fn change_simulations(&mut self, asked: Asked) {
        let texts = std::sync::Arc::clone(&self.texts);
        let (Some(document), Some(page)) = (&mut self.document, &mut self.simulation) else {
            return;
        };
        let editor = &mut document.editor;
        let mut simulations = editor.project().schematic.simulations.clone();
        let present = simulations.get(page.chosen).cloned();
        let names = simulations
            .iter()
            .map(|simulation| simulation.name.as_str());
        let chosen = match asked {
            Asked::Choose(number) => {
                page.chosen = number;
                return;
            }
            Asked::Add(analysis) => {
                let name = own_name(kind_name(&analysis, &texts.simulation), names);
                // It mostly has the same sources as the others.
                let mut new = Simulation {
                    name,
                    analysis,
                    ..present.unwrap_or_default()
                };
                if let (Analysis::Sweep { source, .. }, Some(first)) =
                    (&mut new.analysis, new.sources.first())
                {
                    source.clone_from(&first.name);
                }
                simulations.push(new);
                simulations.len() - 1
            }
            Asked::Copy => {
                let Some(mut copy) = present else {
                    return;
                };
                let name = texts.variants.copied.replace("{name}", &copy.name);
                copy.name = own_name(&name, names);
                simulations.insert(page.chosen + 1, copy);
                page.chosen + 1
            }
            Asked::Remove => {
                if page.chosen >= simulations.len() {
                    return;
                }
                simulations.remove(page.chosen);
                page.chosen
            }
        };
        match editor.set_simulations(simulations) {
            Ok(()) => page.chosen = chosen,
            Err(error) => self.here.message = error.to_string(),
        }
    }
}

/// The list of the simulations, and buttons to change it.
fn list(ui: &mut egui::Ui, chosen: usize, project: &Project, texts: &Texts) -> Option<Asked> {
    let words = &texts.simulation;
    let mut asked = None;
    ui.heading(&words.title);
    let simulations = &project.schematic.simulations;
    for (number, simulation) in simulations.iter().enumerate() {
        ui.horizontal(|ui| {
            let line = ui.selectable_label(number == chosen, &simulation.name);
            if line.clicked() && number != chosen {
                asked = Some(Asked::Choose(number));
            }
            ui.weak(kind_name(&simulation.analysis, words));
        });
    }
    ui.horizontal(|ui| {
        ui.menu_button(&words.add, |ui| {
            for kind in kinds() {
                if ui.button(kind_name(&kind, words)).clicked() {
                    asked = Some(Asked::Add(kind));
                }
            }
        });
        for (name, what) in [
            (&texts.menu.copy, Asked::Copy),
            (&texts.menu.delete, Asked::Remove),
        ] {
            let button = ui.add_enabled(!simulations.is_empty(), Button::new(name));
            if button.clicked() {
                asked = Some(what);
            }
        }
    });
    asked
}

/// Where the curves are drawn, or what is said instead.
fn surface(ui: &mut egui::Ui, page: &mut SimulationPage, texts: &Texts, actions: &mut Vec<Action>) {
    let words = &texts.simulation;
    if let Some(plot) = page.plot().filter(|plot| !plot.lines.is_empty()) {
        return plot.show(ui, &words.curves);
    }
    let is_without_engine = page.is_without_engine;
    let has_simulation = page.draft.is_some();
    let frame = egui::Frame::new().fill(ui.visuals().extreme_bg_color);
    frame.inner_margin(24.0).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        if is_without_engine {
            ui.label(&words.no_engine);
            if ui.button(&texts.settings.ask).clicked() {
                actions.push(Action::Settings);
            }
            return;
        }
        match page.ended().map(|ended| &ended.result) {
            Some(Ok(outcome)) => values(ui, &outcome.waves),
            Some(Err(troubles)) => {
                ui.strong(&words.failed);
                ui.add_space(8.0);
                trouble_list(ui, troubles, actions);
            }
            None if has_simulation => {
                ui.weak(&words.not_run);
            }
            None => {
                ui.weak(&words.none);
            }
        }
    });
}

/// The results that are just one number each.
fn values(ui: &mut egui::Ui, waves: &Waves) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let grid = Grid::new("values").num_columns(2).striped(true);
        grid.spacing([32.0, 6.0]).show(ui, |ui| {
            for trace in &waves.traces {
                ui.label(&trace.name);
                let value = trace.values.sizes().first().copied();
                let text = value.map(|value| write_value(value, trace.unit));
                ui.monospace(text.unwrap_or_default());
                ui.end_row();
            }
        });
    });
}

/// What is wrong, each with a way to the parts that it is about.
fn trouble_list(ui: &mut egui::Ui, troubles: &[Trouble], actions: &mut Vec<Action>) {
    let list = ScrollArea::vertical().id_salt("troubles").max_height(400.0);
    list.show(ui, |ui| {
        for trouble in troubles {
            if trouble.ids.is_empty() {
                ui.label(&trouble.message);
            } else if ui.link(&trouble.message).clicked() {
                actions.push(Action::Show(trouble.ids.clone()));
            }
        }
    });
}

/// What came out of a simulation: the values where the pointer is, and what
/// may be wrong with them.
fn results(ui: &mut egui::Ui, ended: &mut Ended, texts: &Texts, actions: &mut Vec<Action>) {
    let words = &texts.simulation;
    let warning = ui.visuals().warn_fg_color;
    if ended.is_old.1 {
        ui.colored_label(warning, &words.old);
    }
    let Ok(outcome) = &mut ended.result else {
        return;
    };
    if let Some(plot) = &mut outcome.plot {
        legend(ui, plot, texts);
    }
    if !outcome.notes.is_empty() {
        ui.separator();
        ui.colored_label(warning, &words.notes);
        trouble_list(ui, &outcome.notes, actions);
    }
}

/// The curves by their names, with their values where the pointer is and how
/// much more that is than at the marker. What is not known has its place too,
/// so that nothing moves when the pointer does.
fn legend(ui: &mut egui::Ui, plot: &mut Plot, texts: &Texts) {
    let words = &texts.simulation;
    let known = |text: Option<String>| text.unwrap_or_else(|| "–".to_string());
    ui.label(words.place.replace("{place}", &known(plot.place())));
    let is_marked = plot.is_marked();
    if is_marked {
        let distance = known(plot.distance());
        ui.label(words.distance.replace("{distance}", &distance));
    }
    let is_dark = ui.visuals().dark_mode;
    for number in 0..plot.lines.len() {
        let values = known(plot.values(number));
        let differences = plot.differences(number);
        let extremes = plot.extremes(number);
        let line = &mut plot.lines[number];
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let shown = ui.checkbox(&mut line.is_shown, "");
            let title = texts.board.shown.replace("{name}", &line.name);
            shown.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, line.is_shown, &title));
            let (key, _) = ui.allocate_exact_size(Vec2::new(16.0, 12.0), Sense::hover());
            paint_key(ui.painter(), key, number, is_dark);
            let name = ui.add(Label::new(&line.name).truncate());
            if let Some((low, high)) = extremes {
                let text = words.extremes.replace("{low}", &low);
                name.on_hover_text(text.replace("{high}", &high));
            }
        });
        ui.indent(number, |ui| {
            ui.monospace(values);
            if is_marked {
                ui.weak(format!("Δ {}", known(differences)));
            }
        });
    }
}
