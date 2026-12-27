//! The surface on which a symbol is drawn.

use std::collections::BTreeSet;

use eframe::egui::{self, Color32, Rect, Stroke};
use nova_core::{Pen, Point, snap};
use nova_schematic::{FINE_GRID, GRID, SymbolEditor, SymbolTool};

use crate::app::{Action, NovaApp, Page};
use crate::canvas::{
    Drawn, Gesture, SELECTED, follow_pointer, paint_area, paint_grid, paint_item, shift_of, surface,
};
use crate::panels::menu_point;

use super::SymbolPage;

impl NovaApp {
    /// Draws the symbol and lets the pointer act on it.
    pub(crate) fn symbol_canvas(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(Page::Symbol(SymbolPage { editor, view, .. })) = &mut self.here.page else {
            return;
        };
        let response = surface(ui, &self.texts.symbol.canvas, view, || editor.bounds());
        self.here.cursor = response.hover_pos().map(|position| view.to_sheet(position));
        if let Some(ruler) = &mut self.here.ruler {
            let spot = |at| snap(at, FINE_GRID);
            let cursor = ruler.follow(ui, &response, view, spot);
            let view = *view;
            self.here.cursor = None;
            self.paint_symbol(ui, response.rect);
            self.paint_ruler(ui, &response, &view, cursor);
            self.here.cursor = cursor;
            return;
        }
        let menu_at = menu_point(&response, view, editor);
        if let Err(error) = follow_pointer(ui, &response, view, editor, &mut self.here.gesture) {
            self.here.message = error;
        }
        self.paint_symbol(ui, response.rect);
        self.context_menu(&response, menu_at, actions);
    }

    fn paint_symbol(&self, ui: &egui::Ui, rect: Rect) {
        let Some(Page::Symbol(SymbolPage { editor, view, .. })) = &self.here.page else {
            return;
        };
        let painter = ui.painter_at(rect);
        let colors = &self.settings.colors;
        painter.rect_filled(rect, 0.0, colors.sheet());
        paint_grid(&painter, view, FINE_GRID, colors.dot(0x1b));
        paint_grid(&painter, view, GRID, colors.dot(0x4b));
        // The origin, about which a placed symbol turns.
        let origin = view.to_screen(Point::default());
        let stroke = Stroke::new(1.0, Color32::from_rgb(0x9c, 0xb8, 0xd8));
        painter.hline(rect.x_range(), origin.y, stroke);
        painter.vline(origin.x, rect.y_range(), stroke);

        // Neither of these can be changed here, so they are pale.
        for item in editor.shared().items.iter().chain(&editor.titles().items) {
            let color = colors.item(item, 90);
            paint_item(&painter, view, item, Point::default(), color, false);
        }
        let shift = shift_of(self.here.gesture, editor.step());
        for (index, drawing) in editor.drawings().iter().enumerate() {
            let selected = editor.selection().contains(&index);
            for item in &drawing.items {
                let (by, color) = match selected {
                    true => (shift, SELECTED),
                    false => (Point::default(), colors.item(item, 255)),
                };
                paint_item(&painter, view, item, by, color, selected);
            }
        }
        if let Some(cursor) = self.here.cursor {
            for item in editor.preview(cursor) {
                let color = colors.item(&item, 140);
                paint_item(&painter, view, &item, Point::default(), color, false);
            }
        }
        if let SymbolTool::Draw(pen) = editor.tool() {
            for point in pen.begun() {
                painter.circle_filled(view.to_screen(*point), 3.0, SELECTED);
            }
        }
        if let Gesture::Box { from, to } = self.here.gesture {
            paint_area(&painter, view, from, to);
        }
    }
}

impl Drawn for SymbolEditor {
    type Id = usize;

    fn is_selecting(&self) -> bool {
        *self.tool() == SymbolTool::Select
    }

    fn click(&mut self, at: Point, reach: i64, add: bool) -> Result<(), String> {
        self.click(at, reach, add);
        Ok(())
    }

    fn pen(&self) -> Option<(&Pen, i64)> {
        match self.tool() {
            SymbolTool::Draw(pen) => Some((pen, FINE_GRID)),
            _ => None,
        }
    }

    fn hit(&self, at: Point, reach: i64) -> Option<usize> {
        self.hit(at, reach)
    }

    fn hit_box(&self, from: Point, to: Point) -> Vec<usize> {
        self.hit_box(from, to)
    }

    fn selection(&self) -> &BTreeSet<usize> {
        self.selection()
    }

    fn select(&mut self, selection: BTreeSet<usize>) {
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
