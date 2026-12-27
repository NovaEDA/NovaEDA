//! Repeating what is selected on a board, and putting its parts in rows or
//! around a point.

use nova_core::reference::natural_cmp;
use nova_core::{Area, Array, Id, Object, Part, Point, Project, Shift};

use super::clipboard::{added, named, numbered};
use super::group::regrouped;
use super::item::{Change, changed_object};
use super::{BoardEditor, BoardItem, BoardTool, Step};

/// More copies than any board needs.
const MOST: usize = 10_000;

/// Why something cannot be repeated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ArrayError {
    /// It would be a great many.
    #[error("that would be more than {MOST} things")]
    TooMany,
    /// Some parts would have no place.
    #[error("there is room for only {places} of the {parts} parts")]
    TooFew {
        /// How many parts are selected.
        parts: usize,
        /// How many places there are for them.
        places: usize,
    },
}

impl From<Shift> for Change {
    fn from(shift: Shift) -> Self {
        match shift {
            Shift::Move(by) => Change::Move(by),
            Shift::Turn(center, turn) => Change::Turn(center, turn),
        }
    }
}

impl BoardEditor {
    /// Adds copies of what is selected, which is the first of them, and selects
    /// them all. Parts get references as in [`BoardEditor::paste`].
    ///
    /// # Errors
    ///
    /// Returns [`ArrayError::TooMany`] if that would be a great many.
    pub fn repeat(&mut self, project: &Project, array: &Array) -> Result<Option<Step>, ArrayError> {
        let taken = self.taken(self.selection.iter().copied());
        let (objects, groups) = (taken.objects, taken.groups);
        if array.count().saturating_mul(objects.len()) > MOST {
            return Err(ArrayError::TooMany);
        }
        let middle = match objects[..] {
            [Object::Part(Part { at, .. })] => at,
            _ => middle_of(taken.area),
        };
        let shifts = array.shifts(middle).skip(1);
        let copies = shifts.flat_map(|shift| {
            let copies = objects.iter().cloned();
            copies.map(move |object| changed_object(&project.board, object, shift.into()))
        });
        let copies = numbered(project, copies);
        if copies.is_empty() {
            return Ok(None);
        }
        let (ids, mut commands) = added(copies);
        commands.extend(regrouped(project, &groups, &ids, objects.len()));
        let first = self.selection.iter().copied();
        self.tool = BoardTool::Select;
        self.fresh = first.chain(ids).collect();
        Ok(Some(Step {
            name: named("Repeat", &objects),
            commands,
        }))
    }

    /// The selected parts in the order of their references, in which
    /// [`BoardEditor::lay_out`] takes them.
    fn selected_parts<'p>(&self, project: &'p Project) -> Vec<(Id, &'p Part)> {
        let ids = self.selection.iter().filter_map(|item| item.id());
        let parts = ids.filter_map(|id| Some((id, project.board.parts.get(&id)?)));
        let mut parts: Vec<(Id, &Part)> = parts.collect();
        parts.sort_by(|(_, a), (_, b)| natural_cmp(&a.reference, &b.reference));
        parts
    }

    /// Puts the selected parts themselves in columns and rows or around a
    /// point, in the order of their references. The first one stays where it
    /// is, and so do those that are locked. Tracks go along.
    ///
    /// Where parts turn along, all of them turn as the first one does.
    ///
    /// # Errors
    ///
    /// Returns [`ArrayError::TooFew`] if there are more parts than places.
    pub fn lay_out(&self, project: &Project, array: &Array) -> Result<Option<Step>, ArrayError> {
        let parts = self.selected_parts(project);
        let places = array.count();
        if places < parts.len() {
            return Err(ArrayError::TooFew {
                parts: parts.len(),
                places,
            });
        }
        let Some(&(_, first)) = parts.first() else {
            return Ok(None);
        };
        let shifts = array.shifts(first.at);
        let moves = parts.iter().zip(shifts).skip(1);
        let moves = moves.filter(|((_, part), _)| !part.locked);
        let changes = moves.map(|((id, part), shift)| {
            let turn = match shift {
                Shift::Move(_) => 0,
                Shift::Turn(_, turn) => first.turn + turn + (360_000 - part.turn % 360_000),
            };
            let change = Change::Put {
                from: part.at,
                to: shift.point(first.at),
                turn: turn % 360_000,
            };
            (BoardItem::Object(*id), change)
        });
        Ok(self.change_each("Arrange", project, changes.collect()))
    }
}

fn middle_of(area: Area) -> Point {
    Point {
        x: area.from.x / 2 + area.to.x / 2,
        y: area.from.y / 2 + area.to.y / 2,
    }
}
