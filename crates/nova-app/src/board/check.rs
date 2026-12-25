//! What is against the rules of the board: the list of it, and the marks on
//! the drawing.

use std::rc::Rc;

use eframe::egui::{self, Button, Color32, ComboBox, RichText, ScrollArea, Stroke};
use nova_core::{Point, Project};
use nova_layout::{BoardEditor, BoardTool, Fault, Level, Rule};

use super::BoardPage;
use super::canvas::say;
use crate::app::{Action, NovaApp};
use crate::canvas::View;

pub(super) const ERROR: Color32 = Color32::from_rgb(0xff, 0x5a, 0x4f);
pub(super) const WARNING: Color32 = Color32::from_rgb(0xff, 0xc8, 0x3d);

/// How much of the board is seen at most around a problem, in nanometers.
const AROUND: i64 = 25_000_000;

/// How large a mark is on the board, in nanometers.
const MARK: i64 = 400_000;

/// How far from a mark the pointer can be on the screen to be on it.
const REACH: f32 = 8.0;

/// What a check of the board found.
#[derive(Debug)]
pub(super) struct Faults {
    /// The state of the design that was checked.
    revision: u64,
    all: Vec<Fault>,
    /// The only rule of which something is listed, if it is only one.
    rule: Option<Rule>,
    /// The one that was looked at last.
    seen: Option<Fault>,
}

impl Faults {
    fn new(editor: &BoardEditor, project: &Project) -> Self {
        Faults {
            revision: editor.revision(),
            all: editor.scene().check(project),
            rule: None,
            seen: None,
        }
    }

    /// Checks again if the design is another one now.
    fn follow(&mut self, editor: &BoardEditor, project: &Project) {
        if self.revision == editor.revision() {
            return;
        }
        let (rule, seen) = (self.rule.take(), self.seen.take());
        *self = Faults::new(editor, project);
        self.rule = rule.filter(|rule| self.all.iter().any(|fault| fault.rule == *rule));
        self.seen = seen.filter(|seen| self.all.contains(seen));
    }

    /// The rules that something is against, and how much.
    fn rules(&self) -> Vec<(Rule, usize)> {
        let mut rules: Vec<(Rule, usize)> = Vec::new();
        for fault in &self.all {
            match rules.last_mut().filter(|(rule, _)| *rule == fault.rule) {
                Some((_, count)) => *count += 1,
                None => rules.push((fault.rule, 1)),
            }
        }
        rules
    }

    fn is_listed(&self, fault: &Fault) -> bool {
        self.rule.is_none_or(|rule| rule == fault.rule)
    }

    /// The marks on the drawing, with the place of each. That something is
    /// not connected is seen by its line already.
    fn marks(&self) -> impl Iterator<Item = (&Fault, Point)> {
        let listed = self.all.iter().filter(|fault| self.is_listed(fault));
        listed
            .filter(|fault| fault.rule != Rule::Open || self.seen.as_ref() == Some(fault))
            .filter_map(|fault| Some((fault, fault.at?)))
    }

    /// Marks the places, and says what is wrong at the one under the pointer.
    pub(super) fn paint(&self, painter: &egui::Painter, view: &View, cursor: Option<Point>) {
        let cursor = cursor.map(|cursor| view.to_screen(cursor));
        let shown = painter.clip_rect().expand(REACH);
        // Small ones while much of the board is seen, which has many.
        let radius = view.length(MARK).clamp(2.5, 6.0);
        let mut pointed: Option<(f32, &Fault)> = None;
        for (fault, at) in self.marks() {
            let at = view.to_screen(at);
            if !shown.contains(at) {
                continue;
            }
            let color = color_of(fault.level());
            painter.circle(
                at,
                radius,
                color.gamma_multiply(0.35),
                Stroke::new(1.5, color),
            );
            if self.seen.as_ref() == Some(fault) {
                painter.circle_stroke(at, 12.0, Stroke::new(2.0, color));
            }
            let far = cursor.map_or(f32::INFINITY, |cursor| cursor.distance(at));
            if far < REACH && pointed.is_none_or(|(least, _)| far < least) {
                pointed = Some((far, fault));
            }
        }
        if let (Some((_, fault)), Some(cursor)) = (pointed, cursor) {
            let at = cursor + egui::Vec2::new(14.0, -10.0);
            say(painter, at, &fault.message, color_of(fault.level()));
        }
    }
}

fn color_of(level: Level) -> Color32 {
    match level {
        Level::Error => ERROR,
        Level::Warning => WARNING,
    }
}

/// The name of a rule as it is read, such as `Hole clearance`.
fn title(rule: Rule) -> String {
    let name = rule.name().replace('-', " ");
    let mut letters = name.chars();
    (letters.next())
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

impl BoardPage {
    /// Looks at one of the problems: selects what it is about and goes there.
    pub(super) fn go_to_fault(&mut self, number: usize) {
        let Some(faults) = &mut self.faults else {
            return;
        };
        let Some(fault) = faults.all.get(number) else {
            return;
        };
        let editor = &mut self.editor;
        editor.set_tool(BoardTool::Select);
        editor.select(fault.items.iter().copied());
        if let Some(layer) = fault.layer {
            editor.set_layer(layer);
        }
        let middle = || {
            let mut areas = (fault.items.iter()).filter_map(|item| editor.scene().area_of(*item));
            areas.next().map(|area| Point {
                x: area.from.x.midpoint(area.to.x),
                y: area.from.y.midpoint(area.to.y),
            })
        };
        if let Some(at) = fault.at.or_else(middle) {
            self.view.look_at(at, AROUND);
        }
        faults.seen = Some(fault.clone());
    }
}

impl NovaApp {
    /// Checks the board, and lists what is wrong with it from now on.
    pub(super) fn check_the_board(&mut self) {
        let (Some(document), Some(page)) = (&self.document, &mut self.board) else {
            return;
        };
        let project = document.editor.project();
        page.editor.follow(project, document.editor.revision());
        let faults = Faults::new(&page.editor, project);
        self.message = self.texts.problems.found(faults.all.len());
        page.faults = Some(faults);
    }

    /// What is wrong, once that was asked for. A click on a line goes there.
    pub(super) fn fault_list(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let texts = Rc::clone(&self.texts);
        let (Some(document), Some(page)) = (&self.document, &mut self.board) else {
            return;
        };
        let Some(faults) = &mut page.faults else {
            return;
        };
        // Once checked, the list follows the design.
        faults.follow(&page.editor, document.editor.project());
        let words = &texts.problems;
        let with_count = |text: &str, count: usize| text.replace("{count}", &count.to_string());
        egui::CollapsingHeader::new(with_count(&words.title, faults.all.len()))
            .id_salt("problems")
            .default_open(true)
            .show(ui, |ui| {
                let rules = faults.rules();
                if rules.is_empty() {
                    ui.weak(&words.none);
                }
                if rules.len() > 1 {
                    ui.horizontal(|ui| {
                        let name = |rule: Option<Rule>| match rule {
                            Some(rule) => title(rule),
                            None => words.all.clone(),
                        };
                        let label = ui.label(&texts.properties.kind).id;
                        ComboBox::from_id_salt("rule")
                            .width(170.0)
                            .height(400.0)
                            .selected_text(name(faults.rule))
                            .show_ui(ui, |ui| {
                                let all = (None, faults.all.len());
                                let some = rules.iter().map(|(rule, count)| (Some(*rule), *count));
                                for (rule, count) in [all].into_iter().chain(some) {
                                    let text = format!("{} ({count})", name(rule));
                                    ui.selectable_value(&mut faults.rule, rule, text);
                                }
                            })
                            .response
                            .labelled_by(label);
                    });
                }
                let listed = faults.all.iter().enumerate();
                let listed = listed.filter(|(_, fault)| faults.is_listed(fault));
                let listed: Vec<(usize, &Fault)> = listed.collect();
                ScrollArea::vertical()
                    .id_salt("problem-list")
                    .max_height(280.0)
                    .show_rows(ui, 18.0, listed.len(), |ui, rows| {
                        for (number, fault) in &listed[rows] {
                            let is_seen = faults.seen.as_ref() == Some(*fault);
                            let mut text = RichText::new(&fault.message);
                            if !is_seen {
                                text = text.color(color_of(fault.level()));
                            }
                            let line = Button::selectable(is_seen, text).truncate();
                            if ui.add(line).on_hover_text(&fault.message).clicked() {
                                actions.push(Action::ShowFault(*number));
                            }
                        }
                    });
            });
        ui.separator();
    }
}
