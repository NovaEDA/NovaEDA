//! A table with many lines, of which only those in sight are drawn.

use eframe::egui::{self, Align, Label, Layout, Rect, RichText, ScrollArea, UiBuilder, Vec2};

/// The columns of a table and how many lines it has.
pub(super) struct Table<'t> {
    /// What no other table in the window is called.
    pub name: &'t str,
    /// The title and the width of each column.
    pub columns: &'t [(String, f32)],
    pub lines: usize,
    /// How high it can get, without the titles.
    pub height: f32,
}

impl Table<'_> {
    /// Shows it under its titles, which stay in sight. `cell` draws what is in
    /// a line and a column, both counted from 0.
    pub fn show(self, ui: &mut egui::Ui, mut cell: impl FnMut(&mut egui::Ui, usize, usize)) {
        let row = ui.spacing().interact_size.y;
        let (_, titles) = ui.allocate_space(Vec2::new(ui.available_width(), row));
        let place = |ui: &mut egui::Ui, width: f32, content: &mut dyn FnMut(&mut egui::Ui)| {
            let size = Vec2::new(width, row);
            ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_size(size);
                content(ui);
            });
        };
        let area = ScrollArea::both()
            .id_salt(self.name)
            .auto_shrink([false, true])
            .max_height(self.height);
        let shown = area.show_rows(ui, row, self.lines, |ui, lines| {
            for line in lines {
                ui.horizontal(|ui| {
                    for (column, (_, width)) in self.columns.iter().enumerate() {
                        place(ui, *width, &mut |ui| cell(ui, line, column));
                    }
                });
            }
        });
        // They go along to the side.
        let start = titles.min - Vec2::new(shown.state.clamped_offset().x, 0.0);
        let area = Rect::from_min_max(start, titles.max);
        let mut titled = ui.new_child(UiBuilder::new().max_rect(area));
        titled.set_clip_rect(titles.intersect(ui.clip_rect()));
        titled.horizontal(|ui| {
            for (title, width) in self.columns {
                place(ui, *width, &mut |ui| {
                    ui.add(Label::new(RichText::new(title).weak()).truncate());
                });
            }
        });
    }
}
