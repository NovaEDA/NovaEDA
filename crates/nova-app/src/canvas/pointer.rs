//! What the pointer does to a drawing, whatever is drawn.

use std::collections::BTreeSet;

use eframe::egui::{self, PointerButton};
use nova_core::{Pen, PenKind, Point, snap};

use super::View;

/// What the pointer is dragging.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) enum Gesture {
    #[default]
    None,
    /// What is selected.
    Move { from: Point, to: Point },
    /// A box around what to select.
    Box { from: Point, to: Point },
    /// A figure, from where the drag began.
    Draw,
}

/// A drawing that the pointer can act on. A reach is how near counts as on.
pub(crate) trait Drawn {
    /// What it is made of.
    type Id: Copy + Ord;

    /// Whether what is clicked is selected, and nothing drawn.
    fn is_selecting(&self) -> bool;

    fn click(&mut self, at: Point, reach: i64, add: bool) -> Result<(), String>;

    /// The pen in hand, if one is, and the grid that it draws on.
    fn pen(&self) -> Option<(&Pen, i64)> {
        None
    }

    /// Begins a figure, if the tool in hand draws one that can be dragged.
    fn begin_figure(&mut self, from: Point, reach: i64) -> bool {
        let begins = (self.pen())
            .is_some_and(|(pen, _)| pen.begun().is_empty() && pen.kind() != PenKind::Text);
        // The first click of a figure is always possible.
        begins && self.click(from, reach, false).is_ok()
    }

    /// Ends the figure that was dragged. One that went nowhere was a click
    /// that slid, and goes on.
    fn end_figure(&mut self, at: Point, reach: i64) -> Result<(), String> {
        let Some((pen, grid)) = self.pen() else {
            return Ok(());
        };
        if pen.begun().last() == Some(&snap(at, grid)) {
            return Ok(());
        }
        let is_line = pen.kind() == PenKind::Line;
        self.click(at, reach, false)?;
        if is_line {
            // Nothing goes on from the end of a line that was dragged.
            self.cancel();
        }
        Ok(())
    }

    fn hit(&self, at: Point, reach: i64) -> Option<Self::Id>;

    fn hit_box(&self, from: Point, to: Point) -> Vec<Self::Id>;

    fn selection(&self) -> &BTreeSet<Self::Id>;

    fn select(&mut self, selection: BTreeSet<Self::Id>);

    /// Selects something with all that goes together with it. With `add`, what
    /// was selected stays so.
    fn pick(&mut self, id: Self::Id, add: bool) {
        let mut selection = kept(self, add);
        selection.insert(id);
        self.select(selection);
    }

    /// The same for what is in a box.
    fn pick_box(&mut self, from: Point, to: Point, add: bool) {
        let mut selection = kept(self, add);
        selection.extend(self.hit_box(from, to));
        self.select(selection);
    }

    fn move_selection(&mut self, by: Point) -> Result<(), String>;

    fn cancel(&mut self);
}

/// Lets the pointer act on what is drawn on the canvas.
pub(crate) fn follow_pointer<D: Drawn>(
    ui: &egui::Ui,
    response: &egui::Response,
    view: &View,
    editor: &mut D,
    gesture: &mut Gesture,
) -> Result<(), String> {
    let reach = view.reach();
    let pointer = response.interact_pointer_pos().map(|p| view.to_sheet(p));
    let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
    if response.secondary_clicked() {
        if !editor.is_selecting() {
            editor.cancel();
        } else if let Some(at) = pointer {
            // What is there is what the menu is about.
            match editor.hit(at, reach) {
                Some(id) if editor.selection().contains(&id) => {}
                Some(id) => editor.pick(id, false),
                None => editor.select(BTreeSet::new()),
            }
        }
    }
    let Some(at) = pointer else {
        if response.drag_stopped() {
            *gesture = Gesture::None;
        }
        return Ok(());
    };
    if response.clicked_by(PointerButton::Primary) {
        return editor.click(at, reach, add);
    }
    if response.drag_started_by(PointerButton::Primary) {
        let origin = ui.input(|i| i.pointer.press_origin());
        if let Some(from) = origin.map(|position| view.to_sheet(position)) {
            *gesture = begin(editor, from, reach, add);
        }
    }
    if let Gesture::Move { to, .. } | Gesture::Box { to, .. } = gesture {
        *to = at;
    }
    if !response.drag_stopped_by(PointerButton::Primary) {
        return Ok(());
    }
    match std::mem::take(gesture) {
        Gesture::Move { from, to } => return editor.move_selection(delta(from, to)),
        Gesture::Box { from, to } => {
            editor.pick_box(from, to, add);
        }
        Gesture::Draw => return editor.end_figure(at, reach),
        // With another tool, a click that slid is still a click.
        Gesture::None if !editor.is_selecting() => return editor.click(at, reach, add),
        Gesture::None => {}
    }
    Ok(())
}

/// What a drag from `from` does.
fn begin<D: Drawn>(editor: &mut D, from: Point, reach: i64, add: bool) -> Gesture {
    if !editor.is_selecting() {
        return match editor.begin_figure(from, reach) {
            true => Gesture::Draw,
            false => Gesture::None,
        };
    }
    let Some(id) = editor.hit(from, reach) else {
        return Gesture::Box { from, to: from };
    };
    if !editor.selection().contains(&id) {
        editor.pick(id, add);
    }
    Gesture::Move { from, to: from }
}

/// What stays selected when more is.
fn kept<D: Drawn + ?Sized>(editor: &D, add: bool) -> BTreeSet<D::Id> {
    match add {
        true => editor.selection().clone(),
        false => BTreeSet::new(),
    }
}

/// How far a drag went.
fn delta(from: Point, to: Point) -> Point {
    Point {
        x: to.x.saturating_sub(from.x),
        y: to.y.saturating_sub(from.y),
    }
}

/// How far what is selected has been dragged, in steps of a grid.
pub(crate) fn shift_of(gesture: Gesture, grid: i64) -> Point {
    match gesture {
        Gesture::Move { from, to } => snap(delta(from, to), grid),
        _ => Point::default(),
    }
}
