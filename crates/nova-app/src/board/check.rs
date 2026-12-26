//! What is against the rules of the board: the list of it, and the marks on
//! the drawing.

use std::sync::Arc;

use eframe::egui::{self, Color32, Stroke, Vec2};
use nova_core::{Level, Point, Project, Review};
use nova_layout::{BoardEditor, BoardTool, Fault, Rule, review_faults};

use super::BoardPage;
use super::canvas::say;
use crate::app::{Action, NovaApp};
use crate::canvas::View;
use crate::panels::{Problems, color_of};

/// How much of the board is seen at most around a problem, in nanometers.
const AROUND: i64 = 25_000_000;

/// How large a mark is on the board, in nanometers.
const MARK: i64 = 400_000;

/// How far from a mark the pointer can be on the screen to be on it.
const REACH: f32 = 8.0;

fn review(editor: &BoardEditor, project: &Project) -> Review<Fault> {
    review_faults(project, editor.scene().check(project))
}

/// The marks on the drawing, with how bad each is and its place. That
/// something is not connected is seen by its line already.
fn marks(faults: &Problems<Fault>) -> impl Iterator<Item = (Level, &Fault, Point)> {
    faults
        .listed()
        .filter(|(_, _, fault)| fault.rule != Rule::Open || faults.seen() == Some(fault))
        .filter_map(|(_, level, fault)| Some((level, fault, fault.at?)))
}

/// Marks the places, and says what is wrong at the one under the pointer.
pub(super) fn paint(
    faults: &Problems<Fault>,
    painter: &egui::Painter,
    view: &View,
    cursor: Option<Point>,
) {
    let cursor = cursor.map(|cursor| view.to_screen(cursor));
    let shown = painter.clip_rect().expand(REACH);
    // Small ones while much of the board is seen, which has many.
    let radius = view.length(MARK).clamp(2.5, 6.0);
    let mut pointed: Option<(f32, &Fault, Color32)> = None;
    for (level, fault, at) in marks(faults) {
        let at = view.to_screen(at);
        if !shown.contains(at) {
            continue;
        }
        let color = color_of(level);
        let line = Stroke::new(1.5, color);
        painter.circle(at, radius, color.gamma_multiply(0.35), line);
        if faults.seen() == Some(fault) {
            painter.circle_stroke(at, 12.0, Stroke::new(2.0, color));
        }
        let far = cursor.map_or(f32::INFINITY, |cursor| cursor.distance(at));
        if far < REACH && pointed.is_none_or(|(least, ..)| far < least) {
            pointed = Some((far, fault, color));
        }
    }
    if let (Some((_, fault, color)), Some(cursor)) = (pointed, cursor) {
        let at = cursor + Vec2::new(14.0, -10.0);
        say(painter, at, &fault.message, color);
    }
}

impl BoardPage {
    /// Looks at one of the problems: selects what it is about and goes there.
    pub(super) fn go_to_fault(&mut self, number: usize) {
        let fault = (self.faults.as_mut()).and_then(|faults| faults.look_at(number));
        let Some(fault) = fault else {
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
        let faults = Problems::new(document.editor.revision(), review(&page.editor, project));
        self.here.message = self.texts.problems.found(faults.count());
        page.faults = Some(faults);
    }

    /// What is wrong, once that was asked for. A click on a line goes there.
    pub(super) fn fault_list(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let texts = Arc::clone(&self.texts);
        let (Some(document), Some(page)) = (&self.document, &mut self.board) else {
            return;
        };
        let Some(faults) = &mut page.faults else {
            return;
        };
        // Once checked, the list follows the design.
        let (editor, project) = (&page.editor, document.editor.project());
        faults.follow(editor.revision(), || review(editor, project));
        faults.show(ui, project, &texts, actions);
        ui.separator();
    }
}
