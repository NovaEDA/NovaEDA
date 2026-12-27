//! The surface on which the board is drawn.

use std::collections::BTreeSet;
use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Stroke, Vec2};
use nova_core::{Area, Id, Pen, Point, Project};
use nova_layout::{
    BoardEditor, BoardItem, BoardMark, BoardTool, Copper, Dragged, Figure, Fill, Film, Island,
    Mark, Owner, Preview,
};
use nova_schematic::Editor;

use super::BoardPage;
use super::check::paint as paint_faults;
use crate::app::{Action, NovaApp, parts_of};
use crate::canvas::{
    Areas, BOARD, Colors, Drawn, Gesture, SELECTED, View, follow_pointer, paint_area,
    paint_dark_grid, paint_figure, paint_ring, shift_of, surface,
};
use crate::keys::Deed;
use crate::language::Texts;
use crate::panels::menu_point;

/// What cannot be where the pointer is.
const CLASH: Color32 = Color32::from_rgb(0xff, 0x6a, 0xf0);

/// The lines over a part that is not put on the board.
const LEFT_OUT: Color32 = Color32::from_rgb(0xff, 0x8a, 0x3d);

/// What there is to know about what a click would do.
const NOTE: Color32 = Color32::from_rgb(0xd8, 0xe4, 0xf0);

impl NovaApp {
    /// Draws the board and lets the pointer act on it.
    pub(crate) fn board_canvas(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let (Some(document), Some(page)) = (&mut self.document, &mut self.board) else {
            return;
        };
        let colors = &self.settings.colors;
        let bounds = || page.editor.scene().area().map(|area| (area.from, area.to));
        let response = surface(ui, &self.texts.board.canvas, &mut page.view, bounds);
        let painter = ui.painter_at(response.rect);
        let pad = |board: &BoardEditor, project: &Project| {
            let pin = self.picked_pin.as_ref()?;
            let part = parts_of(project, &[pin.symbol].into()).into_iter().next()?;
            board.pad_area(project, part, &pin.number)
        };
        self.here.cursor = response
            .hover_pos()
            .map(|position| page.view.to_sheet(position));
        let view = page.view;
        if let Some(ruler) = &mut self.here.ruler {
            let project = document.editor.project();
            let spot = |at| page.editor.spot(project, at, view.reach());
            let cursor = ruler.follow(ui, &response, &view, spot);
            page.paint(&painter, project, Gesture::None, colors, None);
            self.paint_ruler(ui, &response, &view, cursor);
            return;
        }
        let mut laid = Laid {
            design: &mut document.editor,
            page,
            texts: &self.texts,
        };
        let menu_at = menu_point(&response, &view, &laid);
        if let Err(error) = follow_pointer(ui, &response, &view, &mut laid, &mut self.here.gesture)
        {
            self.here.message = error;
        }
        let project = document.editor.project();
        let reach = page.view.reach();
        let plan = (self.here.cursor).map(|cursor| page.editor.preview(project, cursor, reach));
        page.paint(&painter, project, self.here.gesture, colors, plan.as_ref());
        if let Some(pad) = pad(&page.editor, document.editor.project()) {
            paint_ring(&painter, &page.view, pad);
        }
        if let Some(faults) = &page.faults {
            paint_faults(faults, &painter, &page.view, self.here.cursor);
        }
        page.paint_plan(&painter, self.here.cursor.zip(plan.as_ref()), colors);
        if page.editor.is_routing() {
            let at = response.rect.left_bottom() + Vec2::new(8.0, -8.0);
            let mut keys = self.texts.board.route_keys.clone();
            for (gap, deed) in [
                ("{via}", Deed::Via),
                ("{bend}", Deed::Bend),
                ("{back}", Deed::Delete),
                ("{complete}", Deed::Complete),
                ("{end}", Deed::Finish),
                ("{give_up}", Deed::Cancel),
            ] {
                keys = keys.replace(gap, &self.settings.keys.text(ui.ctx(), deed));
            }
            say(&painter, at, &keys, Color32::LIGHT_GRAY);
        }
        let is_selecting = *page.editor.tool() == BoardTool::Select;
        if let Some(at) = response.interact_pointer_pos()
            && response.clicked()
            && is_selecting
        {
            self.pick_pin(view.to_sheet(at), view.reach());
        }
        self.context_menu(&response, menu_at, actions);
    }
}

/// The board together with the design that it is a part of.
struct Laid<'a> {
    design: &'a mut Editor,
    page: &'a mut BoardPage,
    texts: &'a Texts,
}

impl Drawn for Laid<'_> {
    type Id = BoardItem;

    fn is_selecting(&self) -> bool {
        *self.page.editor.tool() == BoardTool::Select
    }

    fn click(&mut self, at: Point, reach: i64, add: bool) -> Result<(), String> {
        let click = |board: &mut BoardEditor, project: &_| board.click(project, at, reach, add);
        self.page.act(self.design, click)
    }

    fn pen(&self) -> Option<(&Pen, i64)> {
        let editor = &self.page.editor;
        match editor.tool() {
            BoardTool::Draw { pen, .. } => Some((pen, editor.grid())),
            _ => None,
        }
    }

    fn hit(&self, at: Point, reach: i64) -> Option<BoardItem> {
        self.page.editor.hit(at, reach)
    }

    fn hit_box(&self, from: Point, to: Point) -> Vec<BoardItem> {
        self.page.editor.hit_box(from, to)
    }

    fn selection(&self) -> &BTreeSet<BoardItem> {
        self.page.editor.selection()
    }

    fn select(&mut self, selection: BTreeSet<BoardItem>) {
        self.page.editor.select(selection);
    }

    fn pick(&mut self, item: BoardItem, add: bool) {
        self.page.editor.pick(item, add);
    }

    fn pick_box(&mut self, from: Point, to: Point, add: bool) {
        self.page.editor.pick_box(from, to, add);
    }

    fn move_selection(&mut self, by: Point) -> Result<(), String> {
        if self.page.editor.is_all_held() && by != Point::default() {
            return Err(self.page.held(self.texts));
        }
        let change = |board: &mut BoardEditor, project: &_| board.drag(project, by);
        self.page.act(self.design, change)
    }

    fn cancel(&mut self) {
        self.page.editor.cancel();
    }
}

impl BoardPage {
    /// Paints all of the board in the place that `painter` is for.
    pub(crate) fn paint_whole(
        &mut self,
        painter: &egui::Painter,
        project: &Project,
        colors: &Colors,
    ) {
        let area = self.editor.scene().area();
        let bounds = area.map(|area| (area.from, area.to));
        let view = View::fitting(painter.clip_rect(), bounds, self.editor.grid());
        let own = std::mem::replace(&mut self.view, view);
        self.paint(painter, project, Gesture::None, colors, None);
        self.view = own;
    }

    fn paint(
        &mut self,
        painter: &egui::Painter,
        project: &Project,
        gesture: Gesture,
        colors: &Colors,
        plan: Option<&Preview>,
    ) {
        let (editor, view) = (&self.editor, &self.view);
        let rect = painter.clip_rect();
        painter.rect_filled(rect, 0.0, BOARD);
        paint_dark_grid(painter, view, editor.grid());
        self.pictures.follow(editor);

        let shift = shift_of(gesture, editor.grid());
        let sight = Sight {
            painter,
            view,
            editor,
            colors,
            // The tracks that go along or make room, as they will be.
            dragged: editor.dragged(project, shift),
            shift,
            plan,
        };
        let net = editor.highlighted();
        let above = sight.paint_films(&mut self.pictures, net.is_some());
        if let Some((copper, fills)) = net {
            sight.paint_net(&mut self.pictures, &copper, &fills);
        }
        sight.paint_air();
        for mark in plan.iter().flat_map(|plan| &plan.instead) {
            let color = colors.mark(mark.film, false);
            paint_figure(painter, view, mark, Point::default(), color);
        }
        for mark in sight.dragged.marks() {
            let color = colors.mark(mark.film, true);
            paint_figure(painter, view, &mark, Point::default(), color);
        }
        for BoardMark { item, mark, .. } in above {
            let by = sight.shift_of(*item);
            let color = match sight.dragged.clash {
                Some(_) => CLASH,
                None => colors.mark(mark.film, true),
            };
            paint_figure(painter, view, mark, by, color);
        }
        for id in self.left_out.iter().flat_map(|(_, parts)| parts) {
            sight.cross_out(BoardItem::Object(*id));
        }
        if let (Some(clash), Gesture::Move { to, .. }) = (&sight.dragged.clash, gesture) {
            say_clash(painter, view.to_screen(to), clash);
        }
        if let Gesture::Box { from, to } = gesture {
            paint_area(painter, view, from, to);
        }
    }
}

/// What is seen of the board while it is painted.
struct Sight<'a> {
    painter: &'a egui::Painter,
    view: &'a View,
    editor: &'a BoardEditor,
    colors: &'a Colors,
    /// What goes along with what is dragged.
    dragged: Dragged,
    /// How far the selection is dragged.
    shift: Point,
    plan: Option<&'a Preview>,
}

impl<'a> Sight<'a> {
    /// Whether something stays where it is when it is dragged. The reference of
    /// a locked part stays with it.
    fn is_held(&self, item: BoardItem) -> bool {
        match item {
            BoardItem::Caption(id) if self.is_selected(BoardItem::Object(id)) => {
                self.editor.is_held(BoardItem::Object(id))
            }
            item => self.editor.is_held(item),
        }
    }

    fn is_selected(&self, item: BoardItem) -> bool {
        self.editor.selection().contains(&item)
    }

    /// How far something is dragged that goes with the selection.
    fn shift_of(&self, item: BoardItem) -> Point {
        match self.is_held(item) {
            true => Point::default(),
            false => self.shift,
        }
    }

    /// How far something is dragged, if it is selected.
    fn shift_if_selected(&self, item: BoardItem) -> Point {
        match self.is_selected(item) {
            true => self.shift_of(item),
            false => Point::default(),
        }
    }

    /// Whether something is painted where it will be, and not where it is.
    fn is_elsewhere(&self, id: Id) -> bool {
        self.dragged.has(id) || self.plan.is_some_and(|plan| plan.gone.contains(&id))
    }

    /// Paints what is on the films, the lowest first, and weaker beside a net
    /// that is highlighted. Returns what is above all: the selection.
    fn paint_films(&self, pictures: &mut Pictures, is_beside_net: bool) -> Vec<&'a BoardMark> {
        let Sight {
            painter,
            view,
            editor,
            colors,
            ..
        } = *self;
        let (selection, seen) = (editor.selection(), view.seen());
        let rest = if is_beside_net { 0.3 } else { 1.0 };
        let mut above = Vec::new();
        for film in editor.films() {
            if let Film::Fill(layer) = film {
                // What is below is seen through it.
                let strength = if layer == editor.layer() { 0.45 } else { 0.25 };
                let color = colors.mark(film, false).gamma_multiply(strength * rest);
                pictures.paint(painter, view, film, color);
            }
            let color = colors.mark(film, false).gamma_multiply(rest);
            for mark in editor.scene().on(film) {
                if mark.item.id().is_some_and(|id| self.is_elsewhere(id)) {
                    // Shown where it will be.
                } else if goes_with(mark.item, selection) {
                    above.push(mark);
                } else if meet(mark.area, seen) {
                    paint_figure(painter, view, &mark.mark, Point::default(), color);
                }
            }
        }
        above
    }

    /// Paints the copper of the net that is highlighted.
    fn paint_net(&self, pictures: &mut Pictures, copper: &[&Copper], fills: &[&Fill]) {
        let (painter, view, editor) = (self.painter, self.view, self.editor);
        let seen = view.seen();
        for film in editor.films() {
            let color = self.colors.mark(film, false);
            match film {
                Film::Fill(layer) => {
                    for fill in fills.iter().filter(|fill| fill.layer == layer) {
                        let color = color.gamma_multiply(0.7);
                        pictures.paint_one(painter, view, &fill.islands, color);
                    }
                }
                Film::Copper(layer) => {
                    let number = editor.scene().metal.layer_number(layer);
                    let pieces = copper.iter().filter(|piece| {
                        piece.layers.has(number)
                            && !self.is_elsewhere(piece.owner.id())
                            && meet(piece.blob.area(), seen)
                    });
                    for piece in pieces {
                        let figure = Figure::Blob(piece.blob.clone());
                        let mark = Mark { film, figure };
                        paint_figure(painter, view, &mark, Point::default(), color);
                    }
                }
                _ => {}
            }
        }
    }

    /// Paints the lines between what is still to be connected. They go along
    /// with what is dragged.
    fn paint_air(&self) {
        if !self.editor.is_shown(Film::Air) {
            return;
        }
        let color = self.colors.mark(Film::Air, false).gamma_multiply(0.7);
        let stroke = Stroke::new(1.0, color);
        let end = |at: Point, owner: Owner| {
            let by = self.shift_if_selected(BoardItem::Object(owner.id()));
            self.view.to_screen(moved(at, by))
        };
        for air in &self.editor.scene().air {
            let ends = [end(air.from, air.from_owner), end(air.to, air.to_owner)];
            self.painter.line_segment(ends, stroke);
        }
    }

    /// Paints a cross over a part that is left out, if anything of it is shown.
    fn cross_out(&self, part: BoardItem) {
        let scene = self.editor.scene();
        let mut marks = scene.marks_of(part);
        let is_seen = marks.any(|mark| self.editor.is_shown(mark.mark.film));
        let Some(area) = scene.area_of(part).filter(|_| is_seen) else {
            return;
        };
        let by = self.shift_if_selected(part);
        let [from, to] = [area.from, area.to].map(|at| self.view.to_screen(moved(at, by)));
        let across = [Pos2::new(from.x, to.y), Pos2::new(to.x, from.y)];
        let stroke = Stroke::new(1.5, LEFT_OUT);
        self.painter.line_segment([from, to], stroke);
        self.painter.line_segment(across, stroke);
    }
}

impl BoardPage {
    /// Shows what a click would put on the board, or why it cannot be there.
    fn paint_plan(
        &self,
        painter: &egui::Painter,
        plan: Option<(Point, &Preview)>,
        colors: &Colors,
    ) {
        let (editor, view) = (&self.editor, &self.view);
        let begun = match editor.tool() {
            BoardTool::Draw { pen, .. } => pen.begun(),
            BoardTool::Measure { points, .. } => points,
            _ => &[],
        };
        for point in begun {
            painter.circle_filled(view.to_screen(*point), 3.0, SELECTED);
        }
        let Some((cursor, preview)) = plan else {
            return;
        };
        for mark in &preview.marks {
            let color = match (&preview.clash, mark.film) {
                (Some(_), film) if film != Film::Drill => CLASH,
                (_, film) => colors.mark(film, false),
            };
            let color = color.gamma_multiply(0.8);
            paint_figure(painter, view, mark, Point::default(), color);
        }
        if let Some(clash) = &preview.clash {
            say_clash(painter, view.to_screen(cursor), clash);
        } else if let Some(note) = &preview.note {
            let at = view.to_screen(cursor) + Vec2::new(14.0, -10.0);
            say(painter, at, note, NOTE);
        }
    }
}

/// Says beside the pointer why something cannot be there.
fn say_clash(painter: &egui::Painter, pointer: Pos2, clash: &str) {
    say(painter, pointer + Vec2::new(14.0, -10.0), clash, CLASH);
}

/// Writes on the drawing, right of and above a place.
pub(super) fn say(painter: &egui::Painter, at: Pos2, text: &str, color: Color32) {
    let font = FontId::proportional(13.0);
    let text = painter.layout_no_wrap(text.to_string(), font, color);
    let area = Align2::LEFT_BOTTOM.anchor_size(at, text.size());
    painter.rect_filled(area.expand(4.0), 3.0, Color32::from_black_alpha(200));
    painter.galley(area.min, text, color);
}

/// Whether an item is selected, or is the reference of a part that is.
fn goes_with(item: BoardItem, selection: &BTreeSet<BoardItem>) -> bool {
    let of_part = |id: Id| selection.contains(&BoardItem::Object(id));
    !selection.is_empty()
        && (selection.contains(&item) || matches!(item, BoardItem::Caption(id) if of_part(id)))
}

fn moved(point: Point, by: Point) -> Point {
    Point {
        x: point.x.saturating_add(by.x),
        y: point.y.saturating_add(by.y),
    }
}

fn meet(a: Area, b: Area) -> bool {
    a.from.x <= b.to.x && b.from.x <= a.to.x && a.from.y <= b.to.y && b.from.y <= a.to.y
}

/// The copper of the zones as it is shown.
#[derive(Debug, Default)]
pub(super) struct Pictures {
    fills: Vec<Picture>,
    /// The state of the design that they are of.
    revision: Option<u64>,
}

#[derive(Debug)]
struct Picture {
    film: Film,
    islands: Arc<Vec<Island>>,
    areas: Areas,
}

impl Pictures {
    /// Cuts the copper that is new.
    fn follow(&mut self, editor: &BoardEditor) {
        if self.revision == Some(editor.revision()) {
            return;
        }
        self.revision = Some(editor.revision());
        let mut before = std::mem::take(&mut self.fills);
        for fill in &editor.scene().fills {
            let film = Film::Fill(fill.layer);
            let same = |picture: &Picture| {
                picture.film == film && Arc::ptr_eq(&picture.islands, &fill.islands)
            };
            self.fills.push(match before.iter().position(same) {
                Some(place) => before.swap_remove(place),
                None => Picture {
                    film,
                    islands: Arc::clone(&fill.islands),
                    areas: Areas::new(&fill.islands),
                },
            });
        }
    }

    /// Shows only the fill that these pieces are.
    fn paint_one(
        &mut self,
        painter: &egui::Painter,
        view: &View,
        islands: &Arc<Vec<Island>>,
        color: Color32,
    ) {
        let mut fills = self.fills.iter_mut();
        if let Some(picture) = fills.find(|picture| Arc::ptr_eq(&picture.islands, islands)) {
            picture.areas.paint(painter, view, color);
        }
    }

    fn paint(&mut self, painter: &egui::Painter, view: &View, film: Film, color: Color32) {
        for picture in self.fills.iter_mut().filter(|picture| picture.film == film) {
            picture.areas.paint(painter, view, color);
        }
    }
}
