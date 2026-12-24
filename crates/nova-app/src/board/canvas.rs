//! The surface on which the board is drawn.

use std::collections::BTreeSet;
use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, FontId, Mesh, Pos2, Rect, Shape, Stroke, Vec2};
use nova_core::{Area, Id, PenKind, Point, Project, slabs, snap};
use nova_layout::{BoardEditor, BoardItem, BoardMark, BoardTool, Film, Island, Owner};
use nova_schematic::Editor;

use super::BoardPage;
use crate::app::NovaApp;
use crate::canvas::{
    BOARD, Drawn, Gesture, SELECTED, View, follow_pointer, mark_color, paint_area, paint_dark_grid,
    paint_figure, shift_of, surface,
};

/// What cannot be where the pointer is.
const CLASH: Color32 = Color32::from_rgb(0xff, 0x6a, 0xf0);

impl NovaApp {
    /// Draws the board and lets the pointer act on it.
    pub(super) fn board_canvas(&mut self, ui: &mut egui::Ui) {
        let (Some(document), Some(page)) = (&mut self.document, &mut self.board) else {
            return;
        };
        let bounds = || page.editor.scene().area().map(|area| (area.from, area.to));
        let response = surface(ui, &self.texts.board.canvas, &mut page.view, bounds);
        self.cursor = response
            .hover_pos()
            .map(|position| page.view.to_sheet(position));
        let view = page.view;
        let mut laid = Laid {
            design: &mut document.editor,
            page,
        };
        if let Err(error) = follow_pointer(ui, &response, &view, &mut laid, &mut self.gesture) {
            self.message = error;
        }
        let painter = ui.painter_at(response.rect);
        page.paint(&painter, self.gesture);
        if let Some(faults) = &page.faults {
            faults.paint(&painter, &page.view, self.cursor);
        }
        page.paint_plan(&painter, document.editor.project(), self.cursor);
        if page.editor.is_routing() {
            let at = response.rect.left_bottom() + Vec2::new(8.0, -8.0);
            say(
                &painter,
                at,
                &self.texts.board.route_keys,
                Color32::LIGHT_GRAY,
            );
        }
    }
}

/// The board together with the design that it is a part of.
struct Laid<'a> {
    design: &'a mut Editor,
    page: &'a mut BoardPage,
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

    fn begin_figure(&mut self, from: Point, reach: i64) -> bool {
        let begins = match self.page.editor.tool() {
            BoardTool::Draw { pen, .. } => pen.begun().is_empty() && pen.kind() != PenKind::Text,
            _ => false,
        };
        // The first click of a figure is always possible.
        begins && self.click(from, reach, false).is_ok()
    }

    fn end_figure(&mut self, at: Point, reach: i64) -> Result<(), String> {
        let editor = &self.page.editor;
        let BoardTool::Draw { pen, .. } = editor.tool() else {
            return Ok(());
        };
        let is_line = pen.kind() == PenKind::Line;
        if pen.begun().last() == Some(&snap(at, editor.grid())) {
            return Ok(());
        }
        self.click(at, reach, false)?;
        if is_line {
            // Nothing goes on from the end of a line that was dragged.
            self.cancel();
        }
        Ok(())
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
        let change = |board: &mut BoardEditor, project: &_| board.move_selection(project, by);
        self.page.change(self.design, change)
    }

    fn cancel(&mut self) {
        self.page.editor.cancel();
    }
}

impl BoardPage {
    fn paint(&mut self, painter: &egui::Painter, gesture: Gesture) {
        let (editor, view) = (&self.editor, &self.view);
        let rect = painter.clip_rect();
        painter.rect_filled(rect, 0.0, BOARD);
        paint_dark_grid(painter, view, editor.grid());
        self.pictures.follow(editor);

        let scene = editor.scene();
        let seen = view.seen();
        let shift = shift_of(gesture, editor.grid());
        let selection = editor.selection();
        let mut above = Vec::new();
        for film in editor.films() {
            if let Film::Fill(layer) = film {
                // What is below is seen through it.
                let strength = if layer == editor.layer() { 0.45 } else { 0.25 };
                let color = mark_color(film, false).gamma_multiply(strength);
                self.pictures.paint(painter, view, film, color);
            }
            let color = mark_color(film, false);
            for mark in scene.on(film) {
                if goes_with(mark.item, selection) {
                    above.push(mark);
                } else if meet(mark.area, seen) {
                    paint_figure(painter, view, &mark.mark, Point::default(), color);
                }
            }
        }
        if editor.is_shown(Film::Air) {
            let stroke = Stroke::new(1.0, mark_color(Film::Air, false).gamma_multiply(0.7));
            for air in &scene.air {
                // The lines go along with what is dragged.
                let end = |at: Point, owner: Owner| {
                    let by = match selection.contains(&BoardItem::Object(owner.id())) {
                        true => shift,
                        false => Point::default(),
                    };
                    view.to_screen(moved(at, by))
                };
                let ends = [end(air.from, air.from_owner), end(air.to, air.to_owner)];
                painter.line_segment(ends, stroke);
            }
        }
        for BoardMark { mark, .. } in above {
            paint_figure(painter, view, mark, shift, mark_color(mark.film, true));
        }
        if let Gesture::Box { from, to } = gesture {
            paint_area(painter, view, from, to);
        }
    }
}

impl BoardPage {
    /// Shows what a click would put on the board, or why it cannot be there.
    fn paint_plan(&self, painter: &egui::Painter, project: &Project, cursor: Option<Point>) {
        let (editor, view) = (&self.editor, &self.view);
        if let BoardTool::Draw { pen, .. } = editor.tool() {
            for point in pen.begun() {
                painter.circle_filled(view.to_screen(*point), 3.0, SELECTED);
            }
        }
        let Some(cursor) = cursor else {
            return;
        };
        let preview = editor.preview(project, cursor, view.reach());
        for mark in &preview.marks {
            let color = match (&preview.clash, mark.film) {
                (Some(_), film) if film != Film::Drill => CLASH,
                (_, film) => mark_color(film, false),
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

/// The copper of the zones, cut into pieces that can be drawn. That takes much
/// longer than to draw them.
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
    pieces: Vec<[Point; 4]>,
    /// The pieces on the screen, and how the board was shown then.
    mesh: Option<(View, Color32, Arc<Mesh>)>,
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
                    pieces: (fill.islands.iter())
                        .flat_map(|island| slabs(&island.lines().collect::<Vec<_>>()))
                        .collect(),
                    mesh: None,
                },
            });
        }
    }

    fn paint(&mut self, painter: &egui::Painter, view: &View, film: Film, color: Color32) {
        for picture in self.fills.iter_mut().filter(|picture| picture.film == film) {
            let known = picture.mesh.as_ref();
            let known = known.filter(|(of, was, _)| of == view && *was == color);
            let mesh = match known {
                Some((.., mesh)) => Arc::clone(mesh),
                None => {
                    let mesh = Arc::new(mesh_of(&picture.pieces, view, color));
                    picture.mesh = Some((*view, color, Arc::clone(&mesh)));
                    mesh
                }
            };
            painter.add(Shape::Mesh(mesh));
        }
    }
}

/// The pieces that are in sight, on the screen.
fn mesh_of(pieces: &[[Point; 4]], view: &View, color: Color32) -> Mesh {
    let seen = view.seen();
    let mut mesh = Mesh::default();
    for piece in pieces {
        let (top, bottom) = (piece[0].y.min(piece[1].y), piece[2].y.max(piece[3].y));
        if bottom < seen.from.y || top > seen.to.y {
            continue;
        }
        let corners: [Pos2; 4] = piece.map(|corner| view.to_screen(corner));
        if !Rect::from_points(&corners).intersects(view.rect()) {
            continue;
        }
        let first = mesh.vertices.len() as u32;
        for corner in corners {
            mesh.colored_vertex(corner, color);
        }
        mesh.add_triangle(first, first + 1, first + 2);
        mesh.add_triangle(first, first + 2, first + 3);
    }
    mesh
}
