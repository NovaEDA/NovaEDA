//! The surface on which a footprint is drawn.

use std::collections::BTreeSet;

use eframe::egui::{self, Color32, Rect, Stroke};
use nova_core::{PenKind, Point, snap};
use nova_layout::{Film, FootprintEditor, FootprintTool, PieceId};

use crate::app::{NovaApp, Page};
use crate::canvas::{
    BOARD, Drawn, Gesture, SELECTED, View, follow_pointer, mark_color, paint_area, paint_grid,
    paint_mark, shift_of, surface,
};

use super::FootprintPage;

impl NovaApp {
    /// Draws the footprint and lets the pointer act on it.
    pub(super) fn footprint_canvas(&mut self, ui: &mut egui::Ui) {
        let Some(Page::Footprint(FootprintPage { editor, view, .. })) = &mut self.page else {
            return;
        };
        let bounds = || editor.area().map(|area| (area.from, area.to));
        let response = surface(ui, &self.texts.footprint.canvas, view, bounds);
        self.cursor = response.hover_pos().map(|position| view.to_sheet(position));
        if let Err(error) = follow_pointer(ui, &response, view, editor, &mut self.gesture) {
            self.message = error;
        }
        self.paint_footprint(ui, response.rect);
    }

    fn paint_footprint(&self, ui: &egui::Ui, rect: Rect) {
        let Some(FootprintPage { editor, view, .. }) = self.footprint_page() else {
            return;
        };
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, BOARD);
        paint_dark_grid(&painter, view, editor.grid());
        // The origin, which is where a part is on a board.
        let origin = view.to_screen(Point::default());
        let stroke = Stroke::new(1.0, Color32::from_rgb(0x34, 0x50, 0x6c));
        painter.hline(rect.x_range(), origin.y, stroke);
        painter.vline(origin.x, rect.y_range(), stroke);

        let shift = shift_of(self.gesture, editor.grid());
        for (id, mark) in editor.drawing() {
            let selected = editor.selection().contains(&id);
            let by = if selected { shift } else { Point::default() };
            // The number of a pad with a hole is on the hole, which stays dark.
            let on_hole = mark.film == Film::Number
                && matches!(id, PieceId::Land(at) if editor.footprint().lands[at].drill.is_some());
            let color = mark_color(mark.film, selected && !on_hole);
            paint_mark(&painter, view, mark, by, color);
        }
        if let Some(cursor) = self.cursor {
            for mark in editor.preview(cursor) {
                let color = mark_color(mark.film, false).gamma_multiply(0.6);
                paint_mark(&painter, view, &mark, Point::default(), color);
            }
        }
        if let FootprintTool::Draw { pen, .. } = editor.tool() {
            for point in pen.begun() {
                painter.circle_filled(view.to_screen(*point), 3.0, SELECTED);
            }
        }
        if let Gesture::Box { from, to } = self.gesture {
            paint_area(&painter, view, from, to);
        }
    }
}

/// Dots on a grid and brighter ones on every tenth line of it. The finest ones
/// that would be too close are left out.
fn paint_dark_grid(painter: &egui::Painter, view: &View, grid: i64) {
    let mut step = grid;
    // This ends, as nothing is shown smaller than some meters to a window.
    while view.length(step) < 8.0 {
        step *= 10;
    }
    paint_grid(painter, view, step, Color32::from_gray(0x3c));
    paint_grid(painter, view, 10 * step, Color32::from_gray(0x80));
}

impl Drawn for FootprintEditor {
    type Id = PieceId;

    fn is_selecting(&self) -> bool {
        *self.tool() == FootprintTool::Select
    }

    fn click(&mut self, at: Point, reach: i64, add: bool) -> Result<(), String> {
        self.click(at, reach, add);
        Ok(())
    }

    fn begin_figure(&mut self, from: Point, reach: i64) -> bool {
        let begins = match self.tool() {
            FootprintTool::Draw { pen, .. } => {
                pen.begun().is_empty() && pen.kind() != PenKind::Text
            }
            _ => false,
        };
        if begins {
            self.click(from, reach, false);
        }
        begins
    }

    fn end_figure(&mut self, at: Point, reach: i64) {
        let FootprintTool::Draw { pen, .. } = self.tool() else {
            return;
        };
        let is_line = pen.kind() == PenKind::Line;
        if pen.begun().last() == Some(&snap(at, self.grid())) {
            return;
        }
        self.click(at, reach, false);
        if is_line {
            // Nothing goes on from the end of a line that was dragged.
            self.cancel();
        }
    }

    fn hit(&self, at: Point, reach: i64) -> Option<PieceId> {
        self.hit(at, reach)
    }

    fn hit_box(&self, from: Point, to: Point) -> Vec<PieceId> {
        self.hit_box(from, to)
    }

    fn selection(&self) -> &BTreeSet<PieceId> {
        self.selection()
    }

    fn select(&mut self, selection: BTreeSet<PieceId>) {
        self.select(selection);
    }

    fn move_selection(&mut self, by: Point) -> Result<(), String> {
        self.move_selection(by);
        Ok(())
    }

    fn cancel(&mut self) {
        self.cancel();
    }
}
