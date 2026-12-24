//! The surface on which the board is drawn.

use std::collections::BTreeSet;
use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Stroke, Vec2};
use nova_core::{Area, Id, Pen, Point, Project};
use nova_layout::{
    BoardEditor, BoardItem, BoardMark, BoardTool, Figure, Film, Island, Mark, Owner, Trails,
    track_mark,
};
use nova_schematic::Editor;

use super::BoardPage;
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

impl NovaApp {
    /// Draws the board and lets the pointer act on it.
    pub(crate) fn board_canvas(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let is_beside = self.board_page().is_none();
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
        if is_beside {
            // The sheet is worked on while both are shown.
            page.paint(&painter, document.editor.project(), Gesture::None, colors);
            if let Some(pad) = pad(&page.editor, document.editor.project()) {
                paint_ring(&painter, &page.view, pad);
            }
            return;
        }
        self.cursor = response
            .hover_pos()
            .map(|position| page.view.to_sheet(position));
        let view = page.view;
        if let Some(ruler) = &mut self.ruler {
            let project = document.editor.project();
            let spot = |at| page.editor.spot(project, at, view.reach());
            let cursor = ruler.follow(ui, &response, &view, spot);
            page.paint(&painter, project, Gesture::None, colors);
            self.paint_ruler(ui, &response, &view, cursor);
            return;
        }
        let mut laid = Laid {
            design: &mut document.editor,
            page,
            texts: &self.texts,
        };
        let menu_at = menu_point(&response, &view, &laid);
        if let Err(error) = follow_pointer(ui, &response, &view, &mut laid, &mut self.gesture) {
            self.message = error;
        }
        page.paint(&painter, document.editor.project(), self.gesture, colors);
        if let Some(pad) = pad(&page.editor, document.editor.project()) {
            paint_ring(&painter, &page.view, pad);
        }
        if let Some(faults) = &page.faults {
            faults.paint(&painter, &page.view, self.cursor);
        }
        page.paint_plan(&painter, document.editor.project(), self.cursor, colors);
        if page.editor.is_routing() {
            let at = response.rect.left_bottom() + Vec2::new(8.0, -8.0);
            let mut keys = self.texts.board.route_keys.clone();
            for (gap, deed) in [
                ("{via}", Deed::Via),
                ("{bend}", Deed::Bend),
                ("{back}", Deed::Delete),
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

    fn move_selection(&mut self, by: Point) -> Result<(), String> {
        if self.page.editor.is_all_held() && by != Point::default() {
            return Err(self.page.held(self.texts));
        }
        let change = |board: &mut BoardEditor, project: &_| board.move_selection(project, by);
        self.page.change(self.design, change)
    }

    fn cancel(&mut self) {
        self.page.editor.cancel();
    }
}

impl BoardPage {
    fn paint(
        &mut self,
        painter: &egui::Painter,
        project: &Project,
        gesture: Gesture,
        colors: &Colors,
    ) {
        let (editor, view) = (&self.editor, &self.view);
        let rect = painter.clip_rect();
        painter.rect_filled(rect, 0.0, BOARD);
        paint_dark_grid(painter, view, editor.grid());
        self.pictures.follow(editor);

        let scene = editor.scene();
        let seen = view.seen();
        let shift = shift_of(gesture, editor.grid());
        let selection = editor.selection();
        // The reference of a locked part stays with it.
        let is_held = |item: BoardItem| match item {
            BoardItem::Caption(id) if selection.contains(&BoardItem::Object(id)) => {
                editor.is_held(BoardItem::Object(id))
            }
            item => editor.is_held(item),
        };
        // The tracks that go along, as they will be.
        let trails = match shift == Point::default() {
            true => Trails::new(),
            false => editor.trails(project, shift),
        };
        let mut above = Vec::new();
        let net = editor.highlighted();
        // How strong the colors are of what is not of the net.
        let rest = if net.is_some() { 0.3 } else { 1.0 };
        for film in editor.films() {
            if let Film::Fill(layer) = film {
                // What is below is seen through it.
                let strength = if layer == editor.layer() { 0.45 } else { 0.25 };
                let color = colors.mark(film, false).gamma_multiply(strength * rest);
                self.pictures.paint(painter, view, film, color);
            }
            let color = colors.mark(film, false).gamma_multiply(rest);
            for mark in scene.on(film) {
                if goes_with(mark.item, selection) {
                    above.push(mark);
                } else if mark.item.id().is_some_and(|id| trails.contains_key(&id)) {
                    // Shown below where it will be.
                } else if meet(mark.area, seen) {
                    paint_figure(painter, view, &mark.mark, Point::default(), color);
                }
            }
        }
        if let Some((copper, fills)) = net {
            for film in editor.films() {
                let color = colors.mark(film, false);
                match film {
                    Film::Fill(layer) => {
                        let zones = fills.iter().filter(|fill| fill.layer == layer);
                        for fill in zones {
                            let color = color.gamma_multiply(0.7);
                            self.pictures.paint_one(painter, view, &fill.islands, color);
                        }
                    }
                    Film::Copper(layer) => {
                        let number = scene.metal.layer_number(layer);
                        for piece in copper.iter().filter(|piece| piece.layers.has(number)) {
                            if meet(piece.blob.area(), seen) {
                                let figure = Figure::Blob(piece.blob.clone());
                                let mark = Mark { film, figure };
                                paint_figure(painter, view, &mark, Point::default(), color);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if editor.is_shown(Film::Air) {
            let stroke = Stroke::new(1.0, colors.mark(Film::Air, false).gamma_multiply(0.7));
            for air in &scene.air {
                // The lines go along with what is dragged.
                let end = |at: Point, owner: Owner| {
                    let item = BoardItem::Object(owner.id());
                    let by = match selection.contains(&item) && !is_held(item) {
                        true => shift,
                        false => Point::default(),
                    };
                    view.to_screen(moved(at, by))
                };
                let ends = [end(air.from, air.from_owner), end(air.to, air.to_owner)];
                painter.line_segment(ends, stroke);
            }
        }
        for track in trails.values().flatten() {
            let mark = track_mark(track);
            let color = colors.mark(mark.film, true);
            paint_figure(painter, view, &mark, Point::default(), color);
        }
        for BoardMark { item, mark, .. } in above {
            let by = if is_held(*item) {
                Point::default()
            } else {
                shift
            };
            paint_figure(painter, view, mark, by, colors.mark(mark.film, true));
        }
        if let Gesture::Box { from, to } = gesture {
            paint_area(painter, view, from, to);
        }
    }
}

impl BoardPage {
    /// Shows what a click would put on the board, or why it cannot be there.
    fn paint_plan(
        &self,
        painter: &egui::Painter,
        project: &Project,
        cursor: Option<Point>,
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
        let Some(cursor) = cursor else {
            return;
        };
        let preview = editor.preview(project, cursor, view.reach());
        for mark in &preview.marks {
            let color = match (&preview.clash, mark.film) {
                (Some(_), film) if film != Film::Drill => CLASH,
                (_, film) => colors.mark(film, false),
            };
            let color = color.gamma_multiply(0.8);
            paint_figure(painter, view, mark, Point::default(), color);
        }
        if let Some(clash) = &preview.clash {
            let at = view.to_screen(cursor) + Vec2::new(14.0, -10.0);
            say(painter, at, clash, CLASH);
        }
    }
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
