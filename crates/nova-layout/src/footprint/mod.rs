//! A footprint of a library being drawn.

mod piece;
mod tool;

use std::collections::BTreeSet;

use nova_core::{
    Area, Arrangement, Contour, Footprint, InkShape, Land, LandKind, LandShape, Point, Steps,
    arrange, distance, next_pin_number, snap,
};

use crate::{Film, Mark, Place, area_of};

use piece::{add, get, ids, marks_of, put};

pub use piece::{FootprintError, Piece, PieceId};
pub use tool::FootprintTool;

/// The grid that a new editor puts points on, `0.1mm`.
const GRID: i64 = 100_000;

/// The most pieces that one step can make.
const MOST: usize = 10_000;

/// A footprint with what drawing it needs: the selection, the tool in hand,
/// the grid and the named steps that can be undone.
///
/// # Examples
///
/// ```
/// use nova_core::{Footprint, LandKind, Point};
/// use nova_layout::FootprintEditor;
///
/// let mut editor = FootprintEditor::new(Footprint::default());
/// editor.set_tool(editor.land_tool(LandKind::Smd));
/// editor.click(Point::default(), 0, false);
/// assert_eq!(editor.footprint().lands.len(), 1);
/// assert_eq!(editor.steps().undo_names().next(), Some("Place pad 1"));
/// ```
#[derive(Debug)]
pub struct FootprintEditor {
    steps: Steps<Footprint>,
    selection: BTreeSet<PieceId>,
    tool: FootprintTool,
    grid: i64,
    /// What is shown of each piece.
    marks: Vec<(PieceId, Vec<Mark>)>,
    revision: u64,
    /// What the selection turns about, kept while it is turned again.
    pivot: Option<Point>,
}

impl FootprintEditor {
    /// Starts with a footprint as its library says it.
    pub fn new(footprint: Footprint) -> Self {
        let mut editor = FootprintEditor {
            steps: Steps::new(footprint),
            selection: BTreeSet::new(),
            tool: FootprintTool::Select,
            grid: GRID,
            marks: Vec::new(),
            revision: 0,
            pivot: None,
        };
        editor.draw();
        editor
    }

    /// The footprint as its library is to say it.
    pub fn footprint(&self) -> &Footprint {
        self.steps.now()
    }

    /// A piece of it.
    pub fn piece(&self, id: PieceId) -> Option<Piece> {
        get(self.footprint(), id)
    }

    /// Everything that is shown, with the piece that it is of.
    pub fn drawing(&self) -> impl Iterator<Item = (PieceId, &Mark)> {
        (self.marks.iter()).flat_map(|(id, marks)| marks.iter().map(|mark| (*id, mark)))
    }

    /// What is shown of one piece.
    pub fn marks(&self, id: PieceId) -> &[Mark] {
        let found = self.marks.iter().find(|(of, _)| *of == id);
        found.map_or(&[], |(_, marks)| marks)
    }

    /// The rectangle around everything.
    pub fn area(&self) -> Option<Area> {
        area_of(self.marks.iter().flat_map(|(_, marks)| marks))
    }

    /// A number that is another one after every change of the footprint.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The grid that points are put on, in nanometers.
    pub fn grid(&self) -> i64 {
        self.grid
    }

    /// Puts what is drawn from now on on another grid.
    pub fn set_grid(&mut self, grid: i64) {
        self.grid = grid.max(1);
    }

    /// The footprint gets another name. This is not a step, but has to be
    /// saved.
    pub fn rename(&mut self, name: &str) {
        (self.steps).change_all(|footprint| footprint.name = name.to_string());
        self.draw();
    }

    /// Changes what is said about the footprint, and the path of its model.
    pub fn set_about(&mut self, about: Option<String>, solid: Option<String>) {
        let mut footprint = self.footprint().clone();
        (footprint.about, footprint.solid) = (about, solid);
        self.apply("Change properties".to_string(), footprint);
    }

    /// Puts a piece in the place of another of its kind. A land whose kind or
    /// shape is changed gets the drill or the corners that it then needs.
    ///
    /// # Errors
    ///
    /// Returns [`FootprintError`] if the piece is not there, or if a file
    /// could not hold the new one.
    pub fn set(&mut self, id: PieceId, piece: Piece) -> Result<(), FootprintError> {
        let mut footprint = self.footprint().clone();
        let known = get(&footprint, id);
        let piece = match (piece, known) {
            (Piece::Land(land), Some(Piece::Land(known))) => {
                Piece::Land(piece::fitted(land, &known))
            }
            // The one area can be new.
            (piece, None) if id != PieceId::Keepout => {
                drop(piece);
                return Err(FootprintError::Missing);
            }
            (piece, _) => piece,
        };
        piece.check()?;
        let name = format!("Change {}", piece.name());
        put(&mut footprint, id, piece)?;
        self.apply(name, footprint);
        Ok(())
    }

    /// Adds a piece. The area of the part takes the place of the one there is.
    ///
    /// # Errors
    ///
    /// Returns [`FootprintError`] if a file could not hold it.
    pub fn add(&mut self, piece: Piece) -> Result<PieceId, FootprintError> {
        piece.check()?;
        let mut footprint = self.footprint().clone();
        let verb = match &piece {
            Piece::Keepout(_) if footprint.keepout.is_some() => "Change",
            Piece::Land(_) | Piece::Hole(_) => "Place",
            _ => "Draw",
        };
        let name = format!("{verb} {}", piece.name());
        let id = add(&mut footprint, piece);
        self.apply(name, footprint);
        Ok(id)
    }

    /// Moves what is selected, by whole steps of the grid.
    pub fn move_selection(&mut self, by: Point) {
        let by = snap(by, self.grid);
        self.change_selected("Move", |piece| piece.moved(by));
    }

    /// Lines up what is selected, or spreads it evenly.
    pub fn arrange(&mut self, how: Arrangement) {
        let framed = self.selection.iter();
        let framed = framed.filter_map(|id| Some((*id, area_of(self.marks(*id))?)));
        let (pieces, areas): (Vec<PieceId>, Vec<Area>) = framed.unzip();
        let mut footprint = self.footprint().clone();
        for (id, by) in pieces.into_iter().zip(arrange(&areas, how)) {
            if let Some(piece) = get(&footprint, id) {
                // It is of the kind that is there.
                let _ = put(&mut footprint, id, piece.moved(by));
            }
        }
        let name = self.step_name(how.verb());
        self.apply(name, footprint);
    }

    /// Where something near a point is that can be measured from: the middle
    /// of a land or a hole, or the end of a line. Without one it is the point
    /// of the grid.
    pub fn spot(&self, at: Point, reach: i64) -> Point {
        let footprint = self.footprint();
        let middles = (footprint.lands.iter().map(|land| land.at))
            .chain(footprint.holes.iter().map(|hole| hole.at));
        let ends = footprint.ink.iter().flat_map(|ink| match &ink.shape {
            InkShape::Line { from, to } | InkShape::Arc { from, to, .. } => vec![*from, *to],
            InkShape::Circle { at, .. } => vec![*at],
            InkShape::Polygon { contour, .. } => corners(contour),
            InkShape::Text(_) => Vec::new(),
        });
        let edge = footprint.keepout.iter().flat_map(corners);
        let near = middles.chain(ends).chain(edge);
        let near = near.map(|spot| (distance(spot, at), spot));
        let near = near.filter(|(away, _)| *away <= reach as f64);
        let nearest = near.min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.map_or_else(|| snap(at, self.grid), |(_, spot)| spot)
    }

    /// Turns the land in hand, or else what is selected, by a quarter
    /// counter-clockwise.
    pub fn rotate(&mut self) {
        if let FootprintTool::Land(land) = &mut self.tool {
            land.turn = (land.turn + 90_000) % 360_000;
            return;
        }
        let pivot = self.pivot();
        self.change_selected("Rotate", |piece| piece.turned(pivot));
        self.pivot = Some(pivot);
    }

    /// Mirrors what is selected left to right.
    pub fn flip(&mut self) {
        let pivot = self.pivot();
        self.change_selected("Flip", |piece| piece.mirrored(pivot));
        self.pivot = Some(pivot);
    }

    /// Takes away what is selected.
    pub fn delete_selection(&mut self) {
        let name = self.step_name("Delete");
        let known = self.footprint();
        let mut footprint = Footprint {
            lands: Vec::new(),
            holes: Vec::new(),
            ink: Vec::new(),
            keepout: None,
            ..known.clone()
        };
        for id in ids(known).filter(|id| !self.selection.contains(id)) {
            if let Some(piece) = get(known, id) {
                add(&mut footprint, piece);
            }
        }
        self.selection.clear();
        self.apply(name, footprint);
    }

    /// Makes a copy of what is selected beside it, and selects that instead.
    /// Lands get the next free numbers.
    pub fn duplicate(&mut self) {
        let by = Point {
            x: self.grid.max(MM),
            y: self.grid.max(MM),
        };
        let name = self.step_name("Duplicate");
        let mut footprint = self.footprint().clone();
        let copies = self.copy_selected(&mut footprint, by);
        self.apply(name, footprint);
        self.select(copies);
    }

    /// Repeats what is selected in columns and rows, each so far from the one
    /// before. Lands are numbered on, row by row.
    ///
    /// # Errors
    ///
    /// Returns [`FootprintError::TooMany`] if that would be a great many.
    pub fn repeat(
        &mut self,
        columns: usize,
        rows: usize,
        pitch: Point,
    ) -> Result<(), FootprintError> {
        let count = columns.checked_mul(rows);
        let count = count.and_then(|count| count.checked_mul(self.selection.len()));
        if count.is_none_or(|count| count > MOST) {
            return Err(FootprintError::TooMany);
        }
        let name = self.step_name("Repeat");
        let mut footprint = self.footprint().clone();
        let mut all = self.selection.clone();
        for row in 0..rows {
            for column in 0..columns {
                if (row, column) != (0, 0) {
                    let by = Point {
                        x: pitch.x.saturating_mul(column as i64),
                        y: pitch.y.saturating_mul(row as i64),
                    };
                    all.extend(self.copy_selected(&mut footprint, by));
                }
            }
        }
        self.apply(name, footprint);
        self.select(all);
        Ok(())
    }

    /// Adds copies of what is selected to a footprint. The area of the part is
    /// not copied, as there is only one.
    fn copy_selected(&self, footprint: &mut Footprint, by: Point) -> Vec<PieceId> {
        let selected = self.selection.iter().filter(|id| **id != PieceId::Keepout);
        let mut copies = Vec::new();
        for piece in selected.filter_map(|&id| self.piece(id)) {
            let mut piece = piece.moved(by);
            if let Piece::Land(land) = &mut piece {
                land.number = next_number(footprint);
            }
            copies.push(add(footprint, piece));
        }
        copies
    }

    /// The selected pieces.
    pub fn selection(&self) -> &BTreeSet<PieceId> {
        &self.selection
    }

    /// Selects these pieces and no others.
    pub fn select(&mut self, pieces: impl IntoIterator<Item = PieceId>) {
        let known: BTreeSet<PieceId> = ids(self.footprint()).collect();
        self.selection = pieces.into_iter().filter(|id| known.contains(id)).collect();
        self.pivot = None;
    }

    /// Selects everything.
    pub fn select_all(&mut self) {
        self.selection = ids(self.footprint()).collect();
        self.pivot = None;
    }

    /// The piece within `tolerance` of a point: lands and holes before ink,
    /// that before the area of the part, and small ones before large ones.
    pub fn hit(&self, point: Point, tolerance: i64) -> Option<PieceId> {
        let near = |marks: &[Mark]| {
            let marks = marks
                .iter()
                .filter(|mark| !matches!(mark.film, Film::Number(_)));
            marks
                .map(|mark| mark.distance(point))
                .fold(f64::INFINITY, f64::min)
        };
        let found = self.marks.iter().filter_map(|(id, marks)| {
            let away = near(marks);
            let rank = match id {
                PieceId::Land(_) | PieceId::Hole(_) => 0,
                PieceId::Ink(_) => 1,
                PieceId::Keepout => 2,
            };
            let area = area_of(marks)?;
            let size = (area.to.x - area.from.x).saturating_add(area.to.y - area.from.y);
            (away <= tolerance as f64).then_some(((away > 0.0, rank, size), *id))
        });
        found.min().map(|(_, id)| id)
    }

    /// The pieces in the rectangle from `a` to `b`: those wholly inside, or,
    /// if `b` is left of `a`, those the rectangle touches.
    pub fn hit_box(&self, a: Point, b: Point) -> Vec<PieceId> {
        let hit = (self.marks.iter())
            .filter(|(_, marks)| area_of(marks).is_some_and(|area| is_in_box(area, a, b)));
        hit.map(|(id, _)| *id).collect()
    }

    /// The steps that were taken and those that can be taken again.
    pub fn steps(&self) -> &Steps<Footprint> {
        &self.steps
    }

    /// Goes to where `position` steps were taken, back or forth. A position
    /// past the last step means the last step. Returns whether that is
    /// somewhere else.
    pub fn go_to(&mut self, position: usize) -> bool {
        let is_new = self.steps.go_to(position);
        if is_new {
            self.draw();
            self.select([]);
        }
        is_new
    }

    /// Takes back the last step. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        self.go_to(self.steps.position().saturating_sub(1))
    }

    /// Takes a step that was taken back. Returns whether there was one.
    pub fn redo(&mut self) -> bool {
        self.go_to(self.steps.position() + 1)
    }

    /// Records that the footprint as it is now was saved.
    pub fn mark_saved(&mut self) {
        self.steps.mark_saved();
    }

    /// The next land of a kind: like the last one of it, with the next number.
    fn next_land(&self, kind: LandKind) -> Land {
        let last = (self.footprint().lands.iter()).rfind(|land| land.kind == kind);
        let mut land = last.cloned().unwrap_or_else(|| match kind {
            LandKind::Smd | LandKind::Back => Land {
                kind,
                ..Land::default()
            },
            LandKind::Thru => Land {
                kind,
                shape: LandShape::Circle,
                size: piece::even(1_600_000),
                drill: Some(piece::even(800_000)),
                ..Land::default()
            },
        });
        land.number = next_number(self.footprint());
        land
    }

    /// Makes a step of a changed footprint, unless nothing changed.
    fn apply(&mut self, name: String, footprint: Footprint) {
        if self.steps.take(name, footprint) {
            self.draw();
            // What is not there any more cannot stay selected.
            self.select(self.selection.clone());
        }
    }

    fn change_selected(&mut self, verb: &str, change: impl Fn(Piece) -> Piece) {
        let name = self.step_name(verb);
        let mut footprint = self.footprint().clone();
        for &id in &self.selection {
            if let Some(piece) = get(&footprint, id) {
                // It is of the kind that is there.
                let _ = put(&mut footprint, id, change(piece));
            }
        }
        self.apply(name, footprint);
    }

    /// Such as `Move pad 1` or `Delete 3 pieces`.
    fn step_name(&self, verb: &str) -> String {
        let mut selected = self.selection.iter();
        match (selected.next(), selected.next()) {
            (Some(&only), None) => {
                let name = self.piece(only).map_or(String::new(), |piece| piece.name());
                format!("{verb} {name}")
            }
            _ => format!("{verb} {} pieces", self.selection.len()),
        }
    }

    /// What the selection turns about: where a land or a hole alone is, or
    /// else the middle, on the grid.
    fn pivot(&self) -> Point {
        if let Some(pivot) = self.pivot {
            return pivot;
        }
        let mut selected = self.selection.iter();
        if let (Some(&only), None) = (selected.next(), selected.next()) {
            match self.piece(only) {
                Some(Piece::Land(land)) => return land.at,
                Some(Piece::Hole(hole)) => return hole.at,
                _ => {}
            }
        }
        let marks = self.selection.iter().flat_map(|&id| self.marks(id));
        let area = area_of(marks).unwrap_or_default();
        let middle = Point {
            x: area.from.x / 2 + area.to.x / 2,
            y: area.from.y / 2 + area.to.y / 2,
        };
        snap(middle, self.grid)
    }

    /// Finds again what is shown, after a change.
    fn draw(&mut self) {
        self.revision += 1;
        let footprint = self.steps.now();
        let marks = ids(footprint).filter_map(|id| {
            let piece = get(footprint, id)?;
            Some((id, marks_of(&piece, &Place::LIBRARY)))
        });
        // The area of the part is below everything, and ink below the lands.
        let mut marks: Vec<_> = marks.collect();
        marks.sort_by_key(|(id, _)| match id {
            PieceId::Keepout => 0,
            PieceId::Ink(_) => 1,
            PieceId::Land(_) => 2,
            PieceId::Hole(_) => 3,
        });
        self.marks = marks;
        // The land in hand is like the last one and numbered after it.
        if let FootprintTool::Land(land) = &self.tool {
            self.tool = self.land_tool(land.kind);
        }
    }
}

const MM: i64 = 1_000_000;

fn corners(contour: &Contour) -> Vec<Point> {
    contour.corners.iter().map(|corner| corner.at).collect()
}

fn next_number(footprint: &Footprint) -> String {
    next_pin_number(footprint.lands.iter().map(|land| &*land.number))
}

/// Whether something with this area is in the rectangle from `a` to `b`:
/// wholly, or if `b` is left of `a`, partly.
pub(crate) fn is_in_box(area: Area, a: Point, b: Point) -> bool {
    let (left, right) = (a.x.min(b.x), a.x.max(b.x));
    let (top, bottom) = (a.y.min(b.y), a.y.max(b.y));
    let (low, high) = (area.from, area.to);
    match b.x < a.x {
        true => low.x <= right && high.x >= left && low.y <= bottom && high.y >= top,
        false => low.x >= left && high.x <= right && low.y >= top && high.y <= bottom,
    }
}
