//! Repeating what is selected on the board, and putting its parts in order.

use nova_core::{Area, Point};
use nova_layout::{BoardEditor, BoardItem};

use crate::app::{Dialog, NovaApp};
use crate::panels::{Offer, Repeat, Wanted};

/// How far things are apart to begin with.
const APART: i64 = 1_000_000;

impl NovaApp {
    /// Asks how often what is selected is to be there.
    pub(crate) fn ask_to_repeat(&mut self) {
        let (Some(document), Some(page)) = (&self.document, &self.board) else {
            return;
        };
        let board = &document.editor.project().board;
        let items = page.editor.selection().iter();
        let items: Vec<BoardItem> = items.copied().filter(|item| item.id().is_some()).collect();
        if items.is_empty() {
            self.here.message = self.texts.properties.nothing.clone();
            return;
        }
        let is_part = |item: &&BoardItem| item.id().is_some_and(|id| board.parts.contains_key(&id));
        let parts = items.iter().filter(is_part).count();
        let is_all_parts = parts == items.len();
        let edge = board.outline.iter().flat_map(|outline| &outline.corners);
        let edge = Area::around(edge.map(|corner| corner.at));
        // About as many side by side as one below the other.
        let columns = match is_all_parts && parts > 1 {
            true => (1..).find(|columns| columns * columns >= parts),
            false => None,
        };
        let columns = columns.unwrap_or(2);
        self.here.dialog = Some(Dialog::Repeat(Repeat::new(Offer {
            columns,
            rows: match is_all_parts && parts > 1 {
                true => parts.div_ceil(columns),
                false => 1,
            },
            pitch: pitch(&page.editor, &items, is_all_parts),
            center: Some(edge.map(middle_of).unwrap_or_default()),
            parts,
            is_all_parts,
        })));
    }

    /// Repeats what is selected on the board, or puts its parts there.
    pub(crate) fn repeat_on_board(&mut self, wanted: Wanted) -> Result<(), String> {
        let (Some(document), Some(page)) = (&mut self.document, &mut self.board) else {
            return Ok(());
        };
        let Wanted { array, is_moved } = wanted;
        page.act(&mut document.editor, |board, project| {
            let step = match is_moved {
                true => board.lay_out(project, &array),
                false => board.repeat(project, &array),
            };
            step.map_err(|error| error.to_string())
        })
    }
}

/// How far these have to be from each other to be apart, on the grid. If
/// `is_each`, each of them is put somewhere, and otherwise all together.
fn pitch(editor: &BoardEditor, items: &[BoardItem], is_each: bool) -> Point {
    let areas = items
        .iter()
        .filter_map(|item| editor.scene().area_of(*item));
    let areas: Vec<Area> = match is_each {
        true => areas.collect(),
        false => {
            let corners = areas.flat_map(|area| [area.from, area.to]);
            Area::around(corners).into_iter().collect()
        }
    };
    let grid = editor.grid().max(1);
    let largest = |size: fn(&Area) -> i64| {
        let size = areas.iter().map(size).max().unwrap_or_default();
        let steps = size.saturating_add(APART).div_euclid(grid);
        steps.saturating_add(1).saturating_mul(grid)
    };
    Point {
        x: largest(|area| area.to.x.saturating_sub(area.from.x)),
        y: largest(|area| area.to.y.saturating_sub(area.from.y)),
    }
}

fn middle_of(area: Area) -> Point {
    Point {
        x: area.from.x / 2 + area.to.x / 2,
        y: area.from.y / 2 + area.to.y / 2,
    }
}
