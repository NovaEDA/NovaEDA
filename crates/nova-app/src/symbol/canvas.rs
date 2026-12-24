//! The surface on which a symbol is drawn.

use std::collections::BTreeSet;

use eframe::egui::{self, Color32, Rect, Stroke};
use nova_core::{Point, snap};
use nova_schematic::{FINE_GRID, GRID, SymbolEditor, SymbolTool};

use crate::app::{NovaApp, Page};
use crate::canvas::{
    Drawn, Gesture, SELECTED, color_of, follow_pointer, paint_area, paint_grid, paint_item,
    shift_of, surface,
};

use super::SymbolPage;

impl NovaApp {
    /// Draws the symbol and lets the pointer act on it.
    pub(super) fn symbol_canvas(&mut self, ui: &mut egui::Ui) {
        let Some(Page::Symbol(SymbolPage { editor, view, .. })) = &mut self.page else {
            return;
        };
        let response = surface(ui, &self.texts.symbol.canvas, view, || editor.bounds());
        self.cursor = response.hover_pos().map(|position| view.to_sheet(position));
        if let Err(error) = follow_pointer(ui, &response, view, editor, &mut self.gesture) {
            self.message = error;
        }
        self.paint_symbol(ui, response.rect);
    }

    fn paint_symbol(&self, ui: &egui::Ui, rect: Rect) {
        let Some(Page::Symbol(SymbolPage { editor, view, .. })) = &self.page else {
            return;
        };
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, Color32::WHITE);
        paint_grid(&painter, view, FINE_GRID, Color32::from_gray(0xe4));
        paint_grid(&painter, view, GRID, Color32::from_gray(0xb4));
        // The origin, about which a placed symbol turns.
        let origin = view.to_screen(Point::default());
        let stroke = Stroke::new(1.0, Color32::from_rgb(0x9c, 0xb8, 0xd8));
        painter.hline(rect.x_range(), origin.y, stroke);
        painter.vline(origin.x, rect.y_range(), stroke);

        let shift = shift_of(self.gesture, editor.step());
        for (index, drawing) in editor.drawings().iter().enumerate() {
            let selected = editor.selection().contains(&index);
            for item in &drawing.items {
                let (by, color) = match selected {
                    true => (shift, SELECTED),
                    false => (Point::default(), color_of(item, 255)),
                };
                paint_item(&painter, view, item, by, color, selected);
            }
        }
        // Not a part of the symbol, so they are pale.
        for item in &editor.titles().items {
            let color = color_of(item, 90);
            paint_item(&painter, view, item, Point::default(), color, false);
        }
        if let Some(cursor) = self.cursor {
            for item in editor.preview(cursor) {
                let color = color_of(&item, 140);
                paint_item(&painter, view, &item, Point::default(), color, false);
            }
        }
        if let SymbolTool::Line { from: Some(from) } | SymbolTool::Box { from: Some(from) } =
            editor.tool()
        {
            painter.circle_filled(view.to_screen(*from), 3.0, SELECTED);
        }
        if let Gesture::Box { from, to } = self.gesture {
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

    fn begin_figure(&mut self, from: Point, reach: i64) -> bool {
        let begins = matches!(
            self.tool(),
            SymbolTool::Line { from: None } | SymbolTool::Box { from: None }
        );
        if begins {
            self.click(from, reach, false);
        }
        begins
    }

    fn end_figure(&mut self, at: Point, reach: i64) -> Result<(), String> {
        match *self.tool() {
            SymbolTool::Line { from: Some(from) } if snap(at, FINE_GRID) != from => {
                self.click(at, reach, false);
                self.set_tool(SymbolTool::Line { from: None });
            }
            SymbolTool::Box { from: Some(from) } if snap(at, FINE_GRID) != from => {
                self.click(at, reach, false);
            }
            _ => {}
        }
        Ok(())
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
