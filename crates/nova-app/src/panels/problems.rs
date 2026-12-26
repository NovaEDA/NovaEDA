//! What a check of the schematic or of the board found: the list of it, and
//! what the design says about it.

use std::collections::BTreeMap;

use eframe::egui::{
    self, Button, CollapsingHeader, Color32, ComboBox, Grid, Key, RichText, ScrollArea,
};
use nova_core::{
    Command, Exception, Finding, Found, Id, Level, Levels, Object, Project, Review, Rules,
    erc_exception,
};
use nova_layout::{Fault, drc_exception};

use super::text_field;
use crate::app::Action;
use crate::language::{ProblemTexts, Texts};

pub(crate) const ERROR: Color32 = Color32::from_rgb(0xff, 0x5a, 0x4f);
pub(crate) const WARNING: Color32 = Color32::from_rgb(0xff, 0xc8, 0x3d);

pub(crate) fn color_of(level: Level) -> Color32 {
    match level {
        Level::Error => ERROR,
        Level::Warning => WARNING,
    }
}

/// Something that a check found, and where the design says what is thought of
/// it: in the schematic or in the board.
pub(crate) trait Judged: Found + Clone + PartialEq {
    fn exceptions(project: &Project) -> &BTreeMap<Id, Exception>;
    fn levels(project: &Project) -> &Levels;
    fn set_levels(project: &Project, levels: Levels) -> Command;
    /// Says that it is fine as it is, and why.
    fn accept(&self, project: &Project, note: &str) -> Object;
}

impl Judged for Finding {
    fn exceptions(project: &Project) -> &BTreeMap<Id, Exception> {
        &project.schematic.exceptions
    }

    fn levels(project: &Project) -> &Levels {
        &project.schematic.levels
    }

    fn set_levels(_: &Project, levels: Levels) -> Command {
        Command::SetLevels(levels)
    }

    fn accept(&self, project: &Project, note: &str) -> Object {
        Object::ErcException(erc_exception(project, self, note))
    }
}

impl Judged for Fault {
    fn exceptions(project: &Project) -> &BTreeMap<Id, Exception> {
        &project.board.exceptions
    }

    fn levels(project: &Project) -> &Levels {
        &project.board.rules.levels
    }

    fn set_levels(project: &Project, levels: Levels) -> Command {
        Command::SetRules(Rules {
            levels,
            ..project.board.rules.clone()
        })
    }

    fn accept(&self, project: &Project, note: &str) -> Object {
        Object::DrcException(drc_exception(&project.board, self, note))
    }
}

/// What a check found.
#[derive(Debug)]
pub(crate) struct Problems<T> {
    /// The state of the design that was checked.
    revision: u64,
    review: Review<T>,
    /// The only rule of which something is listed, if it is only one.
    rule: Option<&'static str>,
    /// The one that was looked at last.
    seen: Option<T>,
    /// Why that is fine as it is, as it is typed.
    note: String,
}

impl<T: Judged> Problems<T> {
    pub(crate) fn new(revision: u64, review: Review<T>) -> Self {
        Problems {
            revision,
            review,
            rule: None,
            seen: None,
            note: String::new(),
        }
    }

    /// Takes over what a check finds now if the design is another one.
    pub(crate) fn follow(&mut self, revision: u64, review: impl FnOnce() -> Review<T>) {
        if self.revision == revision {
            return;
        }
        let before = std::mem::replace(self, Problems::new(revision, review()));
        self.rule = (before.rule).filter(|rule| self.rules().iter().any(|(it, _)| it == rule));
        self.seen = (before.seen).filter(|seen| self.all().any(|found| found == seen));
        if self.seen.is_some() {
            self.note = before.note;
        }
    }

    /// How many have to be looked at.
    pub(crate) fn count(&self) -> usize {
        self.review.open.len()
    }

    /// Everything that was found: first what has to be looked at, and then
    /// what is fine as it is.
    fn all(&self) -> impl Iterator<Item = &T> {
        let open = self.review.open.iter().map(|(_, found)| found);
        open.chain(self.review.accepted.iter().map(|(_, found)| found))
    }

    /// Looks at the one with this place among all.
    pub(crate) fn look_at(&mut self, number: usize) -> Option<T> {
        let found = self.all().nth(number)?.clone();
        if self.seen.as_ref() != Some(&found) {
            self.note.clear();
        }
        self.seen = Some(found.clone());
        Some(found)
    }

    /// The one that was looked at last.
    pub(crate) fn seen(&self) -> Option<&T> {
        self.seen.as_ref()
    }

    /// What is listed and has to be looked at, each with its place among all.
    pub(crate) fn listed(&self) -> impl Iterator<Item = (usize, Level, &T)> {
        let open = self.review.open.iter().enumerate();
        open.filter(|(_, (_, found))| self.rule.is_none_or(|rule| rule == found.rule()))
            .map(|(number, (level, found))| (number, *level, found))
    }

    /// The rules that something is against, and how much.
    fn rules(&self) -> Vec<(&'static str, usize)> {
        let mut rules: Vec<(&str, usize)> = Vec::new();
        for (_, found) in &self.review.open {
            // Most are beside others of their rule.
            match rules.iter_mut().rfind(|(rule, _)| *rule == found.rule()) {
                Some((_, count)) => *count += 1,
                None => rules.push((found.rule(), 1)),
            }
        }
        rules
    }

    /// The list, and what can be said about it. A click on a line goes there.
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        project: &Project,
        texts: &Texts,
        actions: &mut Vec<Action>,
    ) {
        let words = &texts.problems;
        CollapsingHeader::new(with_count(&words.title, self.count()))
            .id_salt("problems")
            .default_open(true)
            .show(ui, |ui| {
                if self.review.open.is_empty() {
                    ui.weak(&words.none);
                }
                self.choose_rule(ui, texts);
                let open = self.listed();
                let open = open.map(|(number, level, found)| (number, found, Some(level)));
                self.lines(ui, "problem-list", &open.collect::<Vec<_>>(), actions);
                self.judge(ui, project, words, actions);
                self.accepted(ui, words, actions);
                self.unused(ui, words, actions);
                changed_levels::<T>(ui, project, words, actions);
            });
    }

    /// Asks whether to list only what is against one of the rules.
    fn choose_rule(&mut self, ui: &mut egui::Ui, texts: &Texts) {
        let rules = self.rules();
        if rules.len() < 2 {
            return;
        }
        let name = |rule: Option<&str>| rule.map_or(texts.problems.all.clone(), title);
        let all = (None, self.count());
        let some = rules.iter().map(|(rule, count)| (Some(*rule), *count));
        ui.horizontal(|ui| {
            let label = ui.label(&texts.properties.kind).id;
            ComboBox::from_id_salt("rule")
                .width(170.0)
                .height(400.0)
                .selected_text(name(self.rule))
                .show_ui(ui, |ui| {
                    for (rule, count) in [all].into_iter().chain(some) {
                        let text = format!("{} ({count})", name(rule));
                        ui.selectable_value(&mut self.rule, rule, text);
                    }
                })
                .response
                .labelled_by(label);
        });
    }

    /// Lists some of them, each with its place among all and with how bad it
    /// is, if it is not fine.
    fn lines(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        lines: &[(usize, &T, Option<Level>)],
        actions: &mut Vec<Action>,
    ) {
        ScrollArea::vertical()
            .id_salt(name)
            .max_height(280.0)
            .show_rows(ui, 18.0, lines.len(), |ui, rows| {
                for (number, found, level) in &lines[rows] {
                    let is_seen = self.seen.as_ref() == Some(*found);
                    let mut text = RichText::new(found.message());
                    if let Some(level) = level.filter(|_| !is_seen) {
                        text = text.color(color_of(level));
                    }
                    let line = Button::selectable(is_seen, text).truncate();
                    if ui.add(line).on_hover_text(found.message()).clicked() {
                        actions.push(Action::ShowProblem(*number));
                    }
                }
            });
    }

    /// Says everything about the one that is looked at, and asks what is
    /// thought of it.
    fn judge(
        &mut self,
        ui: &mut egui::Ui,
        project: &Project,
        words: &ProblemTexts,
        actions: &mut Vec<Action>,
    ) {
        let Some(seen) = &self.seen else {
            return;
        };
        let accepted = self.review.accepted.iter().find(|(_, found)| found == seen);
        let open = self.review.open.iter().find(|(_, found)| found == seen);
        ui.group(|ui| {
            ui.label(seen.message());
            if let Some((id, _)) = accepted {
                let note = T::exceptions(project).get(id).map(|it| &*it.note);
                if let Some(note) = note.filter(|note| !note.is_empty()) {
                    ui.weak(note);
                }
                if ui.button(&words.take_back).clicked() {
                    let commands = vec![Command::Remove(*id)];
                    actions.push(Action::Step("Take back an exception", commands));
                }
            }
            let Some((level, _)) = open else {
                return;
            };
            ui.horizontal(|ui| {
                let label = ui.label(&words.severity).id;
                let mut chosen = Some(*level);
                ComboBox::from_id_salt("severity")
                    .selected_text(level_name(chosen, words))
                    .show_ui(ui, |ui| {
                        for level in [Some(Level::Error), Some(Level::Warning), None] {
                            ui.selectable_value(&mut chosen, level, level_name(level, words));
                        }
                    })
                    .response
                    .labelled_by(label)
                    .on_hover_text(title(seen.rule()));
                if chosen != Some(*level) {
                    // What it is anyway does not have to be said.
                    let is_usual = chosen == Some(seen.level());
                    let chosen = (!is_usual).then_some(chosen);
                    actions.push(set_level::<T>(project, seen.rule(), chosen));
                }
            });
            let hint = &words.reason_hint;
            let field =
                ui.horizontal(|ui| text_field(ui, "reason", &words.reason, &mut self.note, hint));
            let is_entered = field.inner.done && ui.input(|input| input.key_pressed(Key::Enter));
            if ui.button(&words.accept).clicked() || is_entered {
                let object = seen.accept(project, self.note.trim());
                let commands = vec![Command::Add(Id::new_v4(), object)];
                actions.push(Action::Step("Accept a problem", commands));
            }
        });
    }

    /// Lists what is fine as it is.
    fn accepted(&self, ui: &mut egui::Ui, words: &ProblemTexts, actions: &mut Vec<Action>) {
        let accepted = &self.review.accepted;
        if accepted.is_empty() {
            return;
        }
        CollapsingHeader::new(with_count(&words.accepted, accepted.len()))
            .id_salt("accepted")
            .show(ui, |ui| {
                let lines = (self.count()..).zip(accepted);
                let lines = lines.map(|(number, (_, found))| (number, found, None));
                self.lines(ui, "accepted-list", &lines.collect::<Vec<_>>(), actions);
            });
    }

    /// Lists the exceptions for what is not found any more.
    fn unused(&self, ui: &mut egui::Ui, words: &ProblemTexts, actions: &mut Vec<Action>) {
        let unused = &self.review.unused;
        if unused.is_empty() {
            return;
        }
        CollapsingHeader::new(with_count(&words.unused, unused.len()))
            .id_salt("unused")
            .show(ui, |ui| {
                if ui.button(&words.remove_unused).clicked() {
                    let commands = unused.iter().map(|(id, _)| Command::Remove(*id));
                    actions.push(Action::Step("Remove exceptions", commands.collect()));
                }
                ScrollArea::vertical()
                    .id_salt("unused-list")
                    .max_height(140.0)
                    .show_rows(ui, 18.0, unused.len(), |ui, rows| {
                        for (_, text) in &unused[rows] {
                            let label = egui::Label::new(RichText::new(text).weak());
                            ui.add(label.truncate()).on_hover_text(text);
                        }
                    });
            });
    }
}

/// Lists the rules that are not as bad here as in every design.
fn changed_levels<T: Judged>(
    ui: &mut egui::Ui,
    project: &Project,
    words: &ProblemTexts,
    actions: &mut Vec<Action>,
) {
    let levels = T::levels(project);
    if levels.is_empty() {
        return;
    }
    CollapsingHeader::new(with_count(&words.changed, levels.len()))
        .id_salt("changed")
        .show(ui, |ui| {
            Grid::new("levels").num_columns(3).show(ui, |ui| {
                for (rule, level) in levels {
                    ui.label(title(rule));
                    ui.label(level_name(*level, words));
                    if ui.button(&words.set_back).clicked() {
                        actions.push(set_level::<T>(project, rule, None));
                    }
                    ui.end_row();
                }
            });
        });
}

/// Says how bad it is to be against a rule, or that it is as bad as usual.
fn set_level<T: Judged>(project: &Project, rule: &str, level: Option<Option<Level>>) -> Action {
    let mut levels = T::levels(project).clone();
    match level {
        Some(level) => levels.insert(rule.to_string(), level),
        None => levels.remove(rule),
    };
    let commands = vec![T::set_levels(project, levels)];
    Action::Step("Change a severity", commands)
}

fn level_name(level: Option<Level>, words: &ProblemTexts) -> &str {
    match level {
        Some(Level::Error) => &words.error,
        Some(Level::Warning) => &words.warning,
        None => &words.off,
    }
}

/// The name of a rule as it is read, such as `Hole clearance`.
fn title(rule: &str) -> String {
    let name = rule.replace('-', " ");
    let mut letters = name.chars();
    (letters.next()).map_or_default(|first| first.to_uppercase().chain(letters).collect())
}

fn with_count(text: &str, count: usize) -> String {
    text.replace("{count}", &count.to_string())
}
