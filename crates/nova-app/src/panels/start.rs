//! The window to start from: the projects that are known, and the schematic and
//! the board of the one that is open, each of which opens its own window.

use std::path::Path;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Image, Rect, Response, RichText, Role, ScrollArea, Sense, StrokeKind, TextStyle,
    TextWrapMode, Vec2, WidgetInfo, WidgetText,
};
use nova_core::{Area, Project};
use nova_schematic::GRID;

use crate::app::{Action, NovaApp, Window};
use crate::canvas::{View, paint_drawing};

/// How high a card is at least and at most.
const CARD_HEIGHT: (f32, f32) = (200.0, 400.0);

/// What is left between the edge of a card and its picture.
const CARD_MARGIN: f32 = 10.0;

/// The room for the words on a card.
const CARD_WORDS: f32 = 44.0;

impl NovaApp {
    pub(super) fn start_panels(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        self.library_panel(ui);
        egui::Panel::left("projects")
            .default_size(270.0)
            .resizable(false)
            .show(ui, |ui| self.projects(ui, actions));
        egui::CentralPanel::default().show(ui, |ui| match self.document {
            Some(_) => self.open_project(ui, actions),
            None => self.no_project(ui),
        });
    }

    /// What makes or opens a project, and those that were open before.
    fn projects(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let logo = self.logo(ui.ctx());
            ui.add(Image::new(&logo).fit_to_exact_size(Vec2::splat(44.0)));
            ui.label(RichText::new("Nova").size(28.0).strong());
        });
        ui.add_space(12.0);
        let texts = &self.texts.welcome;
        ui.with_layout(
            egui::Layout::top_down_justified(egui::Align::Center),
            |ui| {
                ui.spacing_mut().button_padding.y = 7.0;
                for (name, action) in [
                    (&texts.new, Action::New),
                    (&texts.open, Action::Open),
                    (&texts.import, Action::Import),
                ] {
                    self.action_button(ui, actions, name, action);
                }
            },
        );
        if self.recent.paths().is_empty() {
            return;
        }
        ui.add_space(12.0);
        ui.strong(&texts.recent);
        ui.add_space(2.0);
        let open = self.document.as_ref().map(|document| document.manifest());
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for path in self.recent.paths() {
                if project_row(ui, path, open == Some(path)).clicked() {
                    actions.push(Action::OpenPath(path.clone()));
                }
            }
        });
    }

    fn no_project(&self, ui: &mut egui::Ui) {
        let texts = &self.texts.welcome;
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.36);
            ui.heading(&texts.none);
            ui.add_space(6.0);
            let layout = egui::Layout::top_down(egui::Align::Center);
            ui.allocate_ui_with_layout(Vec2::new(360.0, 60.0), layout, |ui| {
                ui.weak(&texts.hint);
            });
        });
    }

    /// The project that is open: what it is called, a card for each of its
    /// windows, and what else can be done with it.
    fn open_project(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let texts = Arc::clone(&self.texts);
        let Some(document) = &self.document else {
            return;
        };
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(document.name()).size(24.0).strong());
            if document.editor.is_changed() {
                ui.weak(&texts.welcome.not_saved);
            }
        });
        let folder = WidgetText::from(shorten(document.folder())).weak();
        ui.add(egui::Label::new(folder).truncate());
        ui.add_space(12.0);

        let gap = 14.0;
        let below = 60.0;
        let width = (ui.available_width() - gap) / 2.0;
        let (least, most) = CARD_HEIGHT;
        let height = (ui.available_height() - below).clamp(least, most);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for window in [Window::Schematic, Window::Board] {
                let size = Vec2::new(width, height);
                if self.card(ui, window, size).clicked() {
                    actions.push(Action::ShowWindow(window));
                }
            }
        });
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            for (name, action) in [
                (&texts.board.show_both, Action::ShowBoth),
                (&texts.scene.title, Action::ToggleScene),
                (&texts.simulation.title, Action::ToggleSimulation),
            ] {
                self.action_button(ui, actions, name, action);
            }
            ui.separator();
            for (name, action) in [
                (&texts.menu.save, Action::Save),
                (&texts.menu.close, Action::CloseProject),
            ] {
                self.action_button(ui, actions, name, action);
            }
        });
    }

    /// A picture of the schematic or the board with what there is to know about
    /// it. A click opens its window.
    fn card(&mut self, ui: &mut egui::Ui, window: Window, size: Vec2) -> Response {
        let texts = Arc::clone(&self.texts);
        let (title, name) = match window {
            Window::Board => (&texts.windows.board, &texts.board.show_board),
            _ => (&texts.windows.schematic, &texts.board.show_schematic),
        };
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let is_enabled = ui.is_enabled();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, is_enabled, name));
        let visuals = *ui.style().interact(&response);
        let round = 8.0;
        let painter = ui.painter();
        painter.rect_filled(rect, round, ui.visuals().faint_bg_color);
        let stroke = match self.is_open(window) {
            true => ui.visuals().selection.stroke,
            false => visuals.bg_stroke,
        };
        painter.rect_stroke(rect, round, stroke, StrokeKind::Inside);

        let mut picture = rect.shrink(CARD_MARGIN);
        picture.max.y -= CARD_WORDS;
        self.paint_picture(ui, window, picture);

        let words = Rect::from_min_max(
            picture.left_bottom() + Vec2::new(2.0, 8.0),
            rect.max - Vec2::splat(CARD_MARGIN),
        );
        let visuals = ui.visuals();
        let (strong, weak) = (visuals.strong_text_color(), visuals.weak_text_color());
        let font = |style: TextStyle| style.resolve(ui.style());
        let heading = font(TextStyle::Heading);
        painter.text(words.min, Align2::LEFT_TOP, title, heading, strong);
        if self.is_open(window) {
            let accent = visuals.hyperlink_color;
            let body = font(TextStyle::Body);
            let at = words.right_top() + Vec2::new(0.0, 2.0);
            let open = &texts.windows.is_open;
            let written = painter.text(at, Align2::RIGHT_TOP, open, body, accent);
            let dot = written.left_center() - Vec2::new(8.0, 0.0);
            painter.circle_filled(dot, 3.5, accent);
        }
        let facts = self.facts(window).join("  ·  ");
        let facts = WidgetText::from(facts).into_galley(
            ui,
            Some(TextWrapMode::Truncate),
            words.width(),
            TextStyle::Small,
        );
        let at = words.left_bottom() - Vec2::new(0.0, facts.size().y);
        painter.galley(at, facts, weak);
        response
    }

    /// The sheet that was looked at last, or the board.
    fn paint_picture(&mut self, ui: &egui::Ui, window: Window, rect: Rect) {
        if window == Window::Board {
            self.prepare_board();
        }
        let painter = ui.painter_at(rect);
        let Some(document) = &self.document else {
            return;
        };
        let (editor, colors) = (&document.editor, &self.settings.colors);
        match (&mut self.board, window) {
            (Some(page), Window::Board) => {
                page.follow(editor);
                page.paint_whole(&painter, editor.project(), colors);
            }
            _ => {
                painter.rect_filled(rect, 0.0, colors.sheet());
                let drawing = editor.drawing();
                let view = View::fitting(rect, drawing.bounds(), GRID);
                paint_drawing(&painter, &view, drawing, colors);
            }
        }
    }

    /// What there is to know about the schematic or the board.
    fn facts(&self, window: Window) -> Vec<String> {
        let Some(editor) = self.editor() else {
            return Vec::new();
        };
        let texts = &self.texts.welcome;
        let Project {
            schematic, board, ..
        } = editor.project();
        let count = |text: &str, count: usize| text.replace("{count}", &count.to_string());
        if window != Window::Board {
            return vec![
                count(&texts.sheets, schematic.sheets.len()),
                count(&texts.symbols, schematic.symbols.len()),
            ];
        }
        let mut facts = vec![
            count(&texts.parts, board.parts.len()),
            count(&texts.layers, board.layers.into()),
        ];
        let outline = board.outline.as_ref();
        if let Some(Area { from, to }) = outline.and_then(|line| Area::around(line.points())) {
            let millimeters = |from: i64, to: i64| {
                let length = (to as f64 - from as f64) / 1e6;
                ((length * 100.0).round() / 100.0).to_string()
            };
            let size = texts.size.replace("{width}", &millimeters(from.x, to.x));
            facts.push(size.replace("{height}", &millimeters(from.y, to.y)));
        }
        facts
    }
}

/// A project that was open before, with its folder below its name.
fn project_row(ui: &mut egui::Ui, path: &Path, is_open: bool) -> Response {
    let name = path.file_stem().unwrap_or(path.as_os_str());
    let name = name.to_string_lossy();
    let folder = shorten(path.parent().unwrap_or(path));
    let size = Vec2::new(ui.available_width(), 38.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let is_enabled = ui.is_enabled();
    let label = format!("{name} ({folder})");
    response.widget_info(|| WidgetInfo::selected(Role::Button, is_enabled, is_open, &label));
    let visuals = ui.style().interact_selectable(&response, is_open);
    if is_open || response.hovered() || response.has_focus() {
        let (round, fill) = (visuals.corner_radius, visuals.weak_bg_fill);
        ui.painter().rect_filled(rect, round, fill);
    }
    let inner = rect.shrink2(Vec2::new(8.0, 4.0));
    let line = |text: WidgetText, style| {
        text.into_galley(ui, Some(TextWrapMode::Truncate), inner.width(), style)
    };
    let name = line(RichText::new(name).into(), TextStyle::Body);
    let folder = line(RichText::new(folder).into(), TextStyle::Small);
    let below = inner.left_bottom() - Vec2::new(0.0, folder.size().y);
    let weak = match is_open {
        true => visuals.text_color(),
        false => ui.visuals().weak_text_color(),
    };
    ui.painter().galley(inner.min, name, visuals.text_color());
    ui.painter().galley(below, folder, weak);
    response.on_hover_text(path.display().to_string())
}

/// A path as people write it, with `~` for their own folder.
fn shorten(path: &Path) -> String {
    let home = std::env::home_dir().filter(|home| !home.as_os_str().is_empty());
    let inside = home.and_then(|home| Some(path.strip_prefix(home).ok()?.to_path_buf()));
    match inside {
        Some(inside) => Path::new("~").join(inside).display().to_string(),
        None => path.display().to_string(),
    }
}
