//! The sheet: how it is shown, and what the pointer does on it.

mod areas;
mod colors;
mod film;
mod pointer;

pub(crate) use areas::Areas;
pub(crate) use colors::{BOARD, Colors};
pub(crate) use film::{paint_figure, paint_mark, paint_marks};
pub(crate) use pointer::{Drawn, Gesture, follow_pointer, shift_of};

use std::collections::BTreeSet;
use std::iter::successors;

use eframe::egui::emath::Rot2;
use eframe::egui::epaint::TextShape;
use eframe::egui::{
    self, Color32, FontId, Mesh, PointerButton, Pos2, Rect, Role, Sense, Shape, Stroke, StrokeKind,
    Vec2, WidgetInfo,
};
use nova_core::{Area, Id, Pen, Point, slabs};
use nova_schematic::{Anchor, Drawing, Editor, FINE_GRID, Figure, GRID, Item, Tool, snap};

use crate::app::{Action, NovaApp};
use crate::panels::menu_point;

/// Points of the screen for one grid step, as a new window shows it.
const GRID_STEP: f64 = 10.0;

/// How near a click must be, in points of the screen.
const REACH: f64 = 6.0;

/// The color of what is selected.
pub(crate) const SELECTED: Color32 = Color32::from_rgb(0xd9, 0x77, 0x06);

/// The color of the net that is highlighted.
const HIGHLIGHTED: Color32 = Color32::from_rgb(0xd4, 0x00, 0xd4);

/// Points of the screen for one nanometer when things are shown as small as
/// can be.
const LEAST_SCALE: f64 = 0.2 / GRID as f64;

/// Which part of the sheet is shown, and how large.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct View {
    /// The grid of what is drawn, which says how large it is shown at first.
    unit: i64,
    /// Points of the screen for one nanometer.
    scale: f64,
    /// The point of the sheet in the middle of the canvas.
    center: (f64, f64),
    /// The canvas on the screen, as it was last drawn.
    rect: Rect,
    /// Whether to show the whole drawing when the canvas is drawn next.
    pub fit_pending: bool,
    /// Whether the whole drawing is shown, and nothing else was looked at since.
    is_whole: bool,
}

impl Default for View {
    fn default() -> Self {
        View::new(GRID)
    }
}

impl View {
    /// Shows things that are drawn on a grid of this step.
    pub(crate) fn new(unit: i64) -> Self {
        View {
            unit,
            scale: GRID_STEP / unit as f64,
            center: (0.0, 0.0),
            rect: Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.0)),
            fit_pending: false,
            is_whole: false,
        }
    }

    pub(crate) fn to_screen(self, point: Point) -> Pos2 {
        let middle = self.rect.center();
        Pos2::new(
            middle.x + ((point.x as f64 - self.center.0) * self.scale) as f32,
            middle.y + ((point.y as f64 - self.center.1) * self.scale) as f32,
        )
    }

    pub(crate) fn to_sheet(self, position: Pos2) -> Point {
        let offset = position - self.rect.center();
        Point {
            x: (self.center.0 + f64::from(offset.x) / self.scale).round() as i64,
            y: (self.center.1 + f64::from(offset.y) / self.scale).round() as i64,
        }
    }

    /// The canvas on the screen.
    pub(crate) fn rect(&self) -> Rect {
        self.rect
    }

    /// The part of the sheet that is shown.
    pub(crate) fn seen(&self) -> Area {
        Area {
            from: self.to_sheet(self.rect.min),
            to: self.to_sheet(self.rect.max),
        }
    }

    /// The point in the middle of the canvas.
    pub(crate) fn middle(&self) -> Point {
        self.to_sheet(self.rect.center())
    }

    pub(crate) fn center_on(&mut self, point: Point) {
        self.is_whole = false;
        self.center = (point.x as f64, point.y as f64);
    }

    /// Goes to a point, and near enough to see at most so much around it.
    pub(crate) fn look_at(&mut self, point: Point, around: i64) {
        self.center_on(point);
        let seen = f64::from(self.rect.size().max_elem()) / self.scale;
        self.zoom((seen / around as f64).max(1.0));
    }

    /// Goes to where an area is in sight as a whole, if it is not so already.
    pub(crate) fn bring(&mut self, area: Option<Area>) {
        let Some(area) = area.filter(|_| !self.fit_pending) else {
            return;
        };
        let around = Rect::from_two_pos(self.to_screen(area.from), self.to_screen(area.to));
        if self.rect.contains_rect(around) {
            return;
        }
        self.center_on(Point {
            x: area.from.x / 2 + area.to.x / 2,
            y: area.from.y / 2 + area.to.y / 2,
        });
        let fitting = 0.8 * self.rect.size() / around.size().max(Vec2::splat(1.0));
        self.zoom(f64::from(fitting.min_elem().min(1.0)));
    }

    /// Shows the sheet larger or smaller around the middle.
    pub(crate) fn zoom(&mut self, factor: f64) {
        self.is_whole = false;
        let most = 200.0 / self.unit as f64;
        self.scale = (self.scale * factor).clamp(LEAST_SCALE, most);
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
        self.is_whole &= by == Vec2::ZERO;
        self.center.0 -= f64::from(by.x) / self.scale;
        self.center.1 -= f64::from(by.y) / self.scale;
    }

    /// Shows all that is within `bounds` in `rect`.
    pub(crate) fn fitting(rect: Rect, bounds: Option<(Point, Point)>, unit: i64) -> Self {
        let mut view = View {
            rect,
            ..View::new(unit)
        };
        let Some((low, high)) = bounds else {
            return view;
        };
        view.center = (
            (low.x as f64 + high.x as f64) / 2.0,
            (low.y as f64 + high.y as f64) / 2.0,
        );
        let margin = 8.0 * unit as f64;
        let width = (high.x as f64 - low.x as f64) + margin;
        let height = (high.y as f64 - low.y as f64) + margin;
        let fitting = (f64::from(rect.width()) / width).min(f64::from(rect.height()) / height);
        // A small drawing is not blown up to fill the window.
        view.scale = fitting.clamp(LEAST_SCALE, 2.0 * GRID_STEP / unit as f64);
        view
    }

    /// How near in the sheet a click must be.
    pub(crate) fn reach(&self) -> i64 {
        (REACH / self.scale) as i64
    }

    /// How many points of the screen a length is.
    pub(crate) fn length(&self, length: i64) -> f32 {
        (length as f64 * self.scale) as f32
    }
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
    // It stays whole if the window gets smaller or larger.
    let is_resized = view.is_whole && view.rect.size() != rect.size();
    view.rect = rect;
    if std::mem::take(&mut view.fit_pending) || is_resized {
        let bounds = bounds();
        *view = View::fitting(rect, bounds, view.unit);
        view.is_whole = bounds.is_some();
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
    pub(crate) fn canvas(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(document) = &mut self.document else {
            return;
        };
        let editor = &mut document.editor;
        let bounds = || editor.drawing().bounds();
        let response = surface(ui, &self.texts.sheet.name, &mut self.view, bounds);
        let view = &self.view;
        self.here.cursor = response.hover_pos().map(|position| view.to_sheet(position));
        if let Some(ruler) = &mut self.here.ruler {
            let spot = |at| editor.connect_point(at, view.reach());
            let cursor = ruler.follow(ui, &response, view, spot);
            self.paint(ui, response.rect, None);
            self.paint_ruler(ui, &response, &self.view, cursor);
            return;
        }
        let menu_at = menu_point(&response, view, editor);
        if let Err(error) = follow_pointer(ui, &response, view, editor, &mut self.here.gesture) {
            self.here.message = error;
        }
        // The first click of the two has selected it.
        let pointer = response.interact_pointer_pos().map(|p| view.to_sheet(p));
        if editor.is_selecting()
            && is_double_click(&response)
            && let Some(id) = pointer.and_then(|at| editor.hit(at, view.reach()))
        {
            if editor.part(id).is_some() {
                actions.push(Action::Details(id));
            } else if editor.page().blocks.contains_key(&id) {
                actions.push(Action::GoIn);
            }
        }

        if response.clicked()
            && let Some(at) = pointer.filter(|_| editor.is_selecting())
        {
            let reach = view.reach();
            self.pick_pin(at, reach);
        }
        self.paint(ui, response.rect, self.here.cursor);
        self.context_menu(&response, menu_at, actions);
    }

    fn paint(&self, ui: &egui::Ui, rect: Rect, cursor: Option<Point>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let painter = ui.painter_at(rect);
        let view = &self.view;
        let colors = &self.settings.colors;
        painter.rect_filled(rect, 0.0, colors.sheet());
        paint_grid(&painter, view, GRID, colors.dot(0x3b));
        if let Some(Area { from, to }) = editor.drawing().paper {
            let paper = Rect::from_two_pos(view.to_screen(from), view.to_screen(to));
            let stroke = Stroke::new(1.0, colors.dot(0x60));
            painter.rect_stroke(paper, 0.0, stroke, StrokeKind::Middle);
        }

        let shift = shift_of(self.here.gesture, GRID);
        for (number, item) in editor.drawing().items.iter().enumerate() {
            let selected = item.id.is_some_and(|id| editor.selection().contains(&id));
            let highlighted = editor.highlight().is_some_and(|net| net.contains(number));
            let color = match (selected, highlighted) {
                (true, _) => SELECTED,
                (false, true) => HIGHLIGHTED,
                (false, false) => colors.item(item, 255),
            };
            let by = if selected { shift } else { Point::default() };
            paint_item(&painter, view, item, by, color, selected || highlighted);
        }
        if let Some(cursor) = cursor {
            let tolerance = view.reach();
            for item in editor.preview(cursor, tolerance) {
                let color = colors.item(&item, 140);
                paint_item(&painter, view, &item, Point::default(), color, false);
            }
        }
        let begun = match editor.tool() {
            Tool::Wire { from }
            | Tool::Bus { from }
            | Tool::Member { from, .. }
            | Tool::Block { from, .. } => from.as_slice(),
            Tool::Draw(pen) => pen.begun(),
            _ => &[],
        };
        for point in begun {
            painter.circle_filled(view.to_screen(*point), 3.0, SELECTED);
        }
        if let Some(end) = self.picked_pin().and_then(|pin| editor.pin_end(pin)) {
            paint_ring(&painter, view, Area { from: end, to: end });
        }
        if let (Some(_), Gesture::Box { from, to }) = (cursor, self.here.gesture) {
            paint_area(&painter, view, from, to);
        }
    }
}

/// A ring around something small, however far away it is looked at.
pub(crate) fn paint_ring(painter: &egui::Painter, view: &View, area: Area) {
    let around = Rect::from_two_pos(view.to_screen(area.from), view.to_screen(area.to));
    let radius = (around.size().length() / 2.0 + 4.0).max(9.0);
    let stroke = Stroke::new(2.0, SELECTED);
    painter.circle_stroke(around.center(), radius, stroke);
}

impl Drawn for Editor {
    type Id = Id;

    fn is_selecting(&self) -> bool {
        *self.tool() == Tool::Select
    }

    fn click(&mut self, at: Point, reach: i64, add: bool) -> Result<(), String> {
        (self.click(at, reach, add)).map_err(|error| error.to_string())
    }

    fn pen(&self) -> Option<(&Pen, i64)> {
        match self.tool() {
            Tool::Draw(pen) => Some((pen, FINE_GRID)),
            _ => None,
        }
    }

    fn hit(&self, at: Point, reach: i64) -> Option<Id> {
        self.hit(at, reach)
    }

    fn hit_box(&self, from: Point, to: Point) -> Vec<Id> {
        self.hit_box(from, to)
    }

    fn selection(&self) -> &BTreeSet<Id> {
        self.selection()
    }

    fn select(&mut self, selection: BTreeSet<Id>) {
        self.select(selection);
    }

    fn pick(&mut self, id: Id, add: bool) {
        self.pick(id, add);
    }

    fn pick_box(&mut self, from: Point, to: Point, add: bool) {
        self.pick_box(from, to, add);
    }

    fn move_selection(&mut self, by: Point) -> Result<(), String> {
        (self.move_selection(snap(by, GRID))).map_err(|error| error.to_string())
    }

    fn cancel(&mut self) {
        self.cancel();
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
pub(crate) fn paint_drawing(
    painter: &egui::Painter,
    view: &View,
    drawing: &Drawing,
    colors: &Colors,
) {
    for item in &drawing.items {
        paint_item(
            painter,
            view,
            item,
            Point::default(),
            colors.item(item, 255),
            false,
        );
    }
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
    // A file can have things at the very end of what a position can say.
    let steps = |first: i64, last: i64| {
        let steps = successors(Some(first), move |at| at.checked_add(step));
        steps.take_while(move |at| *at <= last)
    };
    for y in steps(first.y, last.y) {
        for x in steps(first.x, last.x) {
            painter.circle_filled(view.to_screen(Point { x, y }), 0.8, color);
        }
    }
}

/// Dots on a grid and brighter ones on every tenth line of it. The finest ones
/// that would be too close are left out.
pub(crate) fn paint_dark_grid(painter: &egui::Painter, view: &View, grid: i64) {
    let mut step = grid;
    // This ends, as nothing is shown smaller than some meters to a window.
    while view.length(step) < 8.0 {
        step *= 10;
    }
    paint_grid(painter, view, step, Color32::from_gray(0x3c));
    paint_grid(painter, view, 10 * step, Color32::from_gray(0x80));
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
    // Most lines are 0.15mm wide on the sheet. All are visible however far
    // away.
    let width = if item.width > 0 { item.width } else { 150_000 };
    let width = (width as f64 * view.scale).max(1.0) as f32;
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
            let left = match anchor {
                Anchor::Start => 0.0,
                Anchor::Middle => 0.5,
                Anchor::End => 1.0,
            };
            let size = view.length(*size);
            write(painter, at(*position), text, size, left, *turn, color);
        }
    }
}

/// Writes a line of text on a point of the screen, of which this part is left
/// of the point. `size` is that of the font.
fn write(
    painter: &egui::Painter,
    at: Pos2,
    text: &str,
    size: f32,
    left: f32,
    turn: u32,
    color: Color32,
) {
    // In half points, so that zooming does not make endless sizes.
    let size = (size * 2.0).round() / 2.0;
    if size < 4.0 {
        return;
    }
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(size), color);
    // The letters stand on the point; what hangs below goes under it.
    let corner = Vec2::new(-left * galley.size().x, size * 0.2 - galley.size().y);
    let angle = -(turn as f32 / 1000.0).to_radians();
    let corner = at + Rot2::from_angle(angle) * corner;
    painter.add(TextShape::new(corner, galley, color).with_angle(angle));
}
