//! The sheet: how it is shown, and what the pointer does on it.

use eframe::egui::emath::Rot2;
use eframe::egui::epaint::TextShape;
use eframe::egui::{
    self, Color32, FontId, Mesh, PointerButton, Pos2, Rect, Role, Sense, Shape, Stroke, StrokeKind,
    Vec2, WidgetInfo,
};
use nova_core::{Point, slabs};
use nova_schematic::{Anchor, Drawing, Figure, GRID, Item, Tool, snap};

use crate::app::{Dialog, NovaApp};
use crate::details::Details;

/// Points of the screen for one grid step, as a new window shows it.
const GRID_STEP: f64 = 10.0;

/// How near a click must be, in points of the screen.
const REACH: f64 = 6.0;

/// The color of what is selected.
pub(crate) const SELECTED: Color32 = Color32::from_rgb(0xd9, 0x77, 0x06);

/// The color of the net that is highlighted.
const HIGHLIGHTED: Color32 = Color32::from_rgb(0xd4, 0x00, 0xd4);

/// Which part of the sheet is shown, and how large.
#[derive(Debug)]
pub(crate) struct View {
    /// Points of the screen for one nanometer.
    scale: f64,
    /// The point of the sheet in the middle of the canvas.
    center: (f64, f64),
    /// The canvas on the screen, as it was last drawn.
    rect: Rect,
    /// Whether to show the whole drawing when the canvas is drawn next.
    pub fit_pending: bool,
}

impl Default for View {
    fn default() -> Self {
        View {
            scale: GRID_STEP / GRID as f64,
            center: (0.0, 0.0),
            rect: Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.0)),
            fit_pending: false,
        }
    }
}

impl View {
    pub(crate) fn to_screen(&self, point: Point) -> Pos2 {
        let middle = self.rect.center();
        Pos2::new(
            middle.x + ((point.x as f64 - self.center.0) * self.scale) as f32,
            middle.y + ((point.y as f64 - self.center.1) * self.scale) as f32,
        )
    }

    pub(crate) fn to_sheet(&self, position: Pos2) -> Point {
        let offset = position - self.rect.center();
        Point {
            x: (self.center.0 + f64::from(offset.x) / self.scale).round() as i64,
            y: (self.center.1 + f64::from(offset.y) / self.scale).round() as i64,
        }
    }

    /// The point in the middle of the canvas.
    pub(crate) fn middle(&self) -> Point {
        self.to_sheet(self.rect.center())
    }

    pub(crate) fn center_on(&mut self, point: Point) {
        self.center = (point.x as f64, point.y as f64);
    }

    /// Shows the sheet larger or smaller around the middle.
    pub(crate) fn zoom(&mut self, factor: f64) {
        let least = 0.2 / GRID as f64;
        let most = 200.0 / GRID as f64;
        self.scale = (self.scale * factor).clamp(least, most);
    }

    /// Zooms while the point under `position` stays there.
    fn zoom_about(&mut self, position: Pos2, factor: f64) {
        let held = self.to_sheet(position);
        self.zoom(factor);
        let offset = position - self.rect.center();
        self.center = (
            held.x as f64 - f64::from(offset.x) / self.scale,
            held.y as f64 - f64::from(offset.y) / self.scale,
        );
    }

    fn pan(&mut self, by: Vec2) {
        self.center.0 -= f64::from(by.x) / self.scale;
        self.center.1 -= f64::from(by.y) / self.scale;
    }

    /// Shows all that is within `bounds` in `rect`.
    pub(crate) fn fitting(rect: Rect, bounds: Option<(Point, Point)>) -> Self {
        let mut view = View {
            rect,
            ..View::default()
        };
        let Some((low, high)) = bounds else {
            return view;
        };
        view.center = (
            (low.x as f64 + high.x as f64) / 2.0,
            (low.y as f64 + high.y as f64) / 2.0,
        );
        let margin = 8.0 * GRID as f64;
        let width = (high.x as f64 - low.x as f64) + margin;
        let height = (high.y as f64 - low.y as f64) + margin;
        let fitting = (f64::from(rect.width()) / width).min(f64::from(rect.height()) / height);
        // A small drawing is not blown up to fill the window.
        view.scale = fitting.min(2.0 * GRID_STEP / GRID as f64);
        view
    }

    /// How near in the sheet a click must be.
    pub(crate) fn reach(&self) -> i64 {
        (REACH / self.scale) as i64
    }
}

/// What the pointer is dragging.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) enum Gesture {
    #[default]
    None,
    /// What is selected.
    Move { from: Point, to: Point },
    /// A box around what to select.
    Box { from: Point, to: Point },
    /// A line or box of a symbol, from where the drag began.
    Draw,
}

/// The canvas in all the room there is, which the pointer pans and zooms.
/// `bounds` is what to show when the whole is asked for.
pub(crate) fn surface(
    ui: &mut egui::Ui,
    name: &str,
    view: &mut View,
    bounds: impl FnOnce() -> Option<(Point, Point)>,
) -> egui::Response {
    let size = ui.available_size();
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, name));
    view.rect = rect;
    if std::mem::take(&mut view.fit_pending) {
        *view = View::fitting(rect, bounds());
    }
    if let Some(pointer) = response.hover_pos() {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
        if zoom != 1.0 {
            view.zoom_about(pointer, f64::from(zoom));
        }
        view.pan(scroll);
    }
    if response.dragged_by(PointerButton::Middle) || response.dragged_by(PointerButton::Secondary) {
        view.pan(response.drag_delta());
    }
    response
}

impl NovaApp {
    /// Draws the sheet and lets the pointer act on it.
    pub(crate) fn canvas(&mut self, ui: &mut egui::Ui) {
        let Some(document) = &mut self.document else {
            return;
        };
        let editor = &mut document.editor;
        let bounds = || editor.drawing().bounds();
        let response = surface(ui, &self.texts.sheet.name, &mut self.view, bounds);
        let view = &self.view;
        self.cursor = response.hover_pos().map(|position| view.to_sheet(position));
        let tolerance = view.reach();
        let pointer = response.interact_pointer_pos().map(|p| view.to_sheet(p));
        let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
        let mut error = None;

        if response.secondary_clicked() {
            editor.cancel();
        }
        let selecting = *editor.tool() == Tool::Select;
        // With another tool, a click that slid is still a click.
        let clicked = response.clicked_by(PointerButton::Primary)
            || (!selecting && response.drag_stopped_by(PointerButton::Primary));
        if clicked {
            if let Some(at) = pointer {
                error = editor.click(at, tolerance, add).err();
            }
        } else if selecting && response.drag_started_by(PointerButton::Primary) {
            let origin = ui.input(|i| i.pointer.press_origin());
            if let Some(from) = origin.map(|position| view.to_sheet(position)) {
                self.gesture = match editor.hit(from, tolerance) {
                    Some(id) => {
                        if !editor.selection().contains(&id) {
                            let mut selection = match add {
                                true => editor.selection().clone(),
                                false => Default::default(),
                            };
                            selection.insert(id);
                            editor.select(selection);
                        }
                        Gesture::Move { from, to: from }
                    }
                    None => Gesture::Box { from, to: from },
                };
            }
        }
        if let Some(at) = pointer {
            match &mut self.gesture {
                Gesture::Move { to, .. } | Gesture::Box { to, .. } => *to = at,
                Gesture::Draw | Gesture::None => {}
            }
        }
        if response.drag_stopped_by(PointerButton::Primary) {
            match std::mem::take(&mut self.gesture) {
                Gesture::Move { from, to } => {
                    let by = snap(delta(from, to), GRID);
                    error = editor.move_selection(by).err();
                }
                Gesture::Box { from, to } => {
                    let mut selection = match add {
                        true => editor.selection().clone(),
                        false => Default::default(),
                    };
                    selection.extend(editor.hit_box(from, to));
                    editor.select(selection);
                }
                Gesture::Draw | Gesture::None => {}
            }
        }
        if let Some(error) = error {
            self.message = error.to_string();
        }
        // The first click of the two has selected it.
        if selecting
            && is_double_click(&response)
            && let Some(id) = pointer.and_then(|at| editor.hit(at, tolerance))
            && let Some(details) = Details::of(editor.project(), id, &self.texts)
        {
            editor.select([id]);
            self.dialog = Some(Dialog::Symbol(Box::new(details)));
        }

        self.paint(ui, response.rect);
    }

    fn paint(&self, ui: &egui::Ui, rect: Rect) {
        let Some(editor) = self.editor() else {
            return;
        };
        let painter = ui.painter_at(rect);
        let view = &self.view;
        painter.rect_filled(rect, 0.0, Color32::WHITE);
        paint_grid(&painter, view, GRID, Color32::from_gray(0xc4));

        let shift = match self.gesture {
            Gesture::Move { from, to } => Some(snap(delta(from, to), GRID)),
            _ => None,
        };
        for (number, item) in editor.drawing().items.iter().enumerate() {
            let selected = item.id.is_some_and(|id| editor.selection().contains(&id));
            let highlighted = editor.highlight().is_some_and(|net| net.contains(number));
            let color = match (selected, highlighted) {
                (true, _) => SELECTED,
                (false, true) => HIGHLIGHTED,
                (false, false) => color_of(item, 255),
            };
            let by = shift.filter(|_| selected).unwrap_or_default();
            paint_item(&painter, view, item, by, color, selected || highlighted);
        }
        if let Some(cursor) = self.cursor {
            let tolerance = view.reach();
            for item in editor.preview(cursor, tolerance) {
                let color = color_of(&item, 140);
                paint_item(&painter, view, &item, Point::default(), color, false);
            }
        }
        if let Tool::Wire { from: Some(from) } = editor.tool() {
            painter.circle_filled(view.to_screen(*from), 3.0, SELECTED);
        }
        if let Gesture::Box { from, to } = self.gesture {
            paint_area(&painter, view, from, to);
        }
    }
}

/// The box around what to select.
pub(crate) fn paint_area(painter: &egui::Painter, view: &View, from: Point, to: Point) {
    let area = Rect::from_two_pos(view.to_screen(from), view.to_screen(to));
    painter.rect_filled(area, 0.0, SELECTED.gamma_multiply(0.1));
    let stroke = Stroke::new(1.0, SELECTED);
    painter.rect_stroke(area, 0.0, stroke, StrokeKind::Middle);
}

/// Whether the last two clicks were at one place. A click just before them, at
/// another place, makes egui count three.
pub(crate) fn is_double_click(response: &egui::Response) -> bool {
    response.double_clicked() || response.triple_clicked()
}

/// Draws a drawing by itself.
pub(crate) fn paint_drawing(painter: &egui::Painter, view: &View, drawing: &Drawing) {
    for item in &drawing.items {
        paint_item(
            painter,
            view,
            item,
            Point::default(),
            color_of(item, 255),
            false,
        );
    }
}

/// How far a drag went.
pub(crate) fn delta(from: Point, to: Point) -> Point {
    Point {
        x: to.x.saturating_sub(from.x),
        y: to.y.saturating_sub(from.y),
    }
}

pub(crate) fn color_of(item: &Item, alpha: u8) -> Color32 {
    let [red, green, blue] = item.layer.color();
    Color32::from_rgba_unmultiplied(red, green, blue, alpha)
}

/// Dots on a grid, as long as they stay apart.
pub(crate) fn paint_grid(painter: &egui::Painter, view: &View, grid: i64, color: Color32) {
    let apart = grid as f64 * view.scale;
    let step = match apart {
        _ if apart >= 8.0 => grid,
        _ if apart >= 4.0 => 2 * grid,
        _ => return,
    };
    let first = snap(view.to_sheet(view.rect.min), step);
    let last = view.to_sheet(view.rect.max);
    let mut y = first.y;
    while y <= last.y {
        let mut x = first.x;
        while x <= last.x {
            painter.circle_filled(view.to_screen(Point { x, y }), 0.8, color);
            x += step;
        }
        y += step;
    }
}

/// Fills the inside of closed lines. What an odd number of them is around is
/// inside.
pub(crate) fn fill<L: AsRef<[Point]>>(
    painter: &egui::Painter,
    color: Color32,
    lines: &[L],
    at: impl Fn(Point) -> Pos2,
) {
    let mut mesh = Mesh::default();
    for slab in slabs(lines) {
        let first = mesh.vertices.len() as u32;
        for corner in slab {
            mesh.colored_vertex(at(corner), color);
        }
        mesh.add_triangle(first, first + 1, first + 2);
        mesh.add_triangle(first, first + 2, first + 3);
    }
    painter.add(mesh);
}

pub(crate) fn paint_item(
    painter: &egui::Painter,
    view: &View,
    item: &Item,
    by: Point,
    color: Color32,
    heavy: bool,
) {
    let at = |point: Point| {
        view.to_screen(Point {
            x: point.x.saturating_add(by.x),
            y: point.y.saturating_add(by.y),
        })
    };
    // Lines are 0.15mm wide on the sheet, and visible however far away.
    let width = (150_000.0 * view.scale).max(1.0) as f32;
    let stroke = Stroke::new(if heavy { width + 1.0 } else { width }, color);
    let (low, high) = item.figure.bounds();
    // What is outside the canvas is not drawn.
    if !Rect::from_two_pos(at(low), at(high))
        .expand(width + 2.0)
        .intersects(view.rect)
    {
        return;
    }
    match &item.figure {
        Figure::Line { from, to } => {
            painter.line_segment([at(*from), at(*to)], stroke);
        }
        Figure::Circle {
            center,
            radius,
            filled,
        } => {
            let radius = (*radius as f64 * view.scale) as f32;
            if *filled {
                painter.circle_filled(at(*center), radius, color);
            } else {
                painter.circle_stroke(at(*center), radius, stroke);
            }
        }
        Figure::Path {
            points,
            closed,
            filled,
        } => {
            if *filled {
                fill(painter, color, &[points], at);
            }
            let points = points.iter().map(|point| at(*point)).collect();
            painter.add(match closed {
                true => Shape::closed_line(points, stroke),
                false => Shape::line(points, stroke),
            });
        }
        Figure::Text {
            at: position,
            text,
            size,
            anchor,
            turn,
        } => {
            // In half points, so that zooming does not make endless sizes.
            let size = ((*size as f64 * view.scale) * 2.0).round() as f32 / 2.0;
            if size < 4.0 {
                return;
            }
            let galley = painter.layout_no_wrap(text.clone(), FontId::proportional(size), color);
            let left = match anchor {
                Anchor::Start => 0.0,
                Anchor::Middle => galley.size().x / 2.0,
                Anchor::End => galley.size().x,
            };
            // The letters stand on the point; what hangs below goes under it.
            let corner = Vec2::new(-left, size * 0.2 - galley.size().y);
            let angle = -(*turn as f32 / 1000.0).to_radians();
            let corner = at(*position) + Rot2::from_angle(angle) * corner;
            painter.add(TextShape::new(corner, galley, color).with_angle(angle));
        }
    }
}
