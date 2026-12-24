//! The surface on which a symbol is drawn.

use eframe::egui::{self, Color32, PointerButton, Rect, Stroke};
use nova_core::Point;
use nova_schematic::{FINE_GRID, GRID, SymbolEditor, SymbolTool, snap};

use crate::app::NovaApp;
use crate::canvas::{
    Gesture, SELECTED, color_of, delta, paint_area, paint_grid, paint_item, surface,
};

use super::SymbolPage;

impl NovaApp {
    /// Draws the symbol and lets the pointer act on it.
    pub(super) fn symbol_canvas(&mut self, ui: &mut egui::Ui) {
        let Some(SymbolPage { editor, view, .. }) = &mut self.symbol else {
            return;
        };
        let response = surface(ui, &self.texts.symbol.canvas, view, || editor.bounds());
        self.cursor = response.hover_pos().map(|position| view.to_sheet(position));
        let tolerance = view.reach();
        let pointer = response.interact_pointer_pos().map(|p| view.to_sheet(p));
        let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
        let selecting = *editor.tool() == SymbolTool::Select;

        if response.secondary_clicked() {
            editor.cancel();
        }
        if response.clicked_by(PointerButton::Primary) {
            if let Some(at) = pointer {
                editor.click(at, tolerance, add);
            }
        } else if response.drag_started_by(PointerButton::Primary) {
            let origin = ui.input(|i| i.pointer.press_origin());
            if let Some(from) = origin.map(|position| view.to_sheet(position)) {
                self.gesture = begin(editor, from, tolerance, add);
            }
        }
        if let (Some(at), Gesture::Move { to, .. } | Gesture::Box { to, .. }) =
            (pointer, &mut self.gesture)
        {
            *to = at;
        }
        if response.drag_stopped_by(PointerButton::Primary) {
            match std::mem::take(&mut self.gesture) {
                Gesture::Move { from, to } => editor.move_selection(delta(from, to)),
                Gesture::Box { from, to } => {
                    let mut selection = match add {
                        true => editor.selection().clone(),
                        false => Default::default(),
                    };
                    selection.extend(editor.hit_box(from, to));
                    editor.select(selection);
                }
                Gesture::Draw => {
                    if let Some(at) = pointer {
                        end_drawing(editor, at, tolerance);
                    }
                }
                // With another tool, a click that slid is still a click.
                Gesture::None if !selecting => {
                    if let Some(at) = pointer {
                        editor.click(at, tolerance, add);
                    }
                }
                Gesture::None => {}
            }
        }
        self.paint_symbol(ui, response.rect);
    }

    fn paint_symbol(&self, ui: &egui::Ui, rect: Rect) {
        let Some(SymbolPage { editor, view, .. }) = &self.symbol else {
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

        let shift = match self.gesture {
            Gesture::Move { from, to } => snap(delta(from, to), editor.step()),
            _ => Point::default(),
        };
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

/// What a drag from `from` does.
fn begin(editor: &mut SymbolEditor, from: Point, tolerance: i64, add: bool) -> Gesture {
    match editor.tool() {
        SymbolTool::Select => {}
        SymbolTool::Line { from: None } | SymbolTool::Box { from: None } => {
            editor.click(from, tolerance, false);
            return Gesture::Draw;
        }
        _ => return Gesture::None,
    }
    let Some(index) = editor.hit(from, tolerance) else {
        return Gesture::Box { from, to: from };
    };
    if !editor.selection().contains(&index) {
        let mut selection = match add {
            true => editor.selection().clone(),
            false => Default::default(),
        };
        selection.insert(index);
        editor.select(selection);
    }
    Gesture::Move { from, to: from }
}

/// Ends the line or box that was dragged. One that went nowhere was a click
/// that slid, and goes on.
fn end_drawing(editor: &mut SymbolEditor, at: Point, tolerance: i64) {
    match *editor.tool() {
        SymbolTool::Line { from: Some(from) } if snap(at, FINE_GRID) != from => {
            editor.click(at, tolerance, false);
            editor.set_tool(SymbolTool::Line { from: None });
        }
        SymbolTool::Box { from: Some(from) } if snap(at, FINE_GRID) != from => {
            editor.click(at, tolerance, false);
        }
        _ => {}
    }
}
