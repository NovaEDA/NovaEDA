//! Copying what is selected on a board.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use nova_core::reference::{FreeReferences, split_reference};
use nova_core::{Area, Command, Id, Object, Part, Point, Project, snap, whole};

use super::group::{Copied, regrouped};
use super::item::{Change, changed_object, object_name};
use super::{BoardEditor, BoardItem, BoardTool, Step, object_of};

/// The least space between something and its duplicate beside it.
const APART: i64 = 1_000_000;

/// What was copied, and the area that it took.
#[derive(Debug, Clone, Default)]
pub(super) struct Clipboard {
    pub(super) objects: Vec<Object>,
    pub(super) area: Area,
    /// Which of them went together.
    pub(super) groups: Copied,
}

impl BoardEditor {
    /// Copies what is selected, and returns how many things that are. A
    /// reference is copied with its part only, and the outline, of which a
    /// board has one, not at all.
    pub fn copy(&mut self) -> usize {
        self.keep(self.taken(self.selection.iter().copied()))
    }

    /// Copies what is selected and takes it away, but for the parts that are
    /// locked.
    pub fn cut(&mut self, project: &Project) -> Option<Step> {
        let items: Vec<BoardItem> = self.changing().collect();
        let taken = self.taken(items.iter().copied());
        let name = named("Cut", &taken.objects);
        let ids = items.into_iter().filter_map(BoardItem::id);
        let ids = ids.filter(|id| object_of(&project.board, *id).is_some());
        let ids: BTreeSet<Id> = ids.collect();
        let mut commands = self.leaving(project, &ids);
        commands.extend(ids.into_iter().map(Command::Remove));
        (self.keep(taken) > 0).then_some(Step { name, commands })
    }

    /// Puts what was copied down with its top left at `at`, as near as the
    /// grid allows, and selects it.
    ///
    /// Copper stays on its net. A part stands for its symbol again if no other
    /// one on the board does, as after [`BoardEditor::cut`]. If one does, the
    /// new part is of the board alone, as the schematic has only one: it gets
    /// a reference of its own and keeps the nets of its lands.
    pub fn paste(&mut self, project: &Project, at: Point) -> Option<Step> {
        let taken = self.clipboard.clone();
        let by = Point {
            x: at.x.saturating_sub(taken.area.from.x),
            y: at.y.saturating_sub(taken.area.from.y),
        };
        self.add_copies("Paste", project, taken, snap(by, self.grid))
    }

    /// Adds a copy of what is selected to the right of it, and selects the
    /// copy, as [`BoardEditor::paste`] does. What was copied before stays so.
    pub fn duplicate(&mut self, project: &Project) -> Option<Step> {
        let taken = self.taken(self.selection.iter().copied());
        let width = taken.area.to.x.saturating_sub(taken.area.from.x);
        let grid = self.grid.max(1);
        let steps = width.saturating_add(APART).div_euclid(grid) + 1;
        let by = Point {
            x: steps.saturating_mul(grid),
            y: 0,
        };
        self.add_copies("Duplicate", project, taken, by)
    }

    /// Some items as they would be copied.
    pub(super) fn taken(&self, items: impl Iterator<Item = BoardItem>) -> Clipboard {
        let taken = items.filter_map(|item| {
            let id = item.id()?;
            Some((id, object_of(&self.seen.board, id)?))
        });
        // In the order of the IDs, by which those of a group are found.
        let taken: BTreeMap<Id, Object> = taken.collect();
        let (ids, objects): (Vec<Id>, Vec<Object>) = taken.into_iter().unzip();
        let areas = ids.iter();
        let areas = areas.filter_map(|id| self.scene.area_of(BoardItem::Object(*id)));
        let area = Area::around(areas.flat_map(|area| [area.from, area.to]));
        Clipboard {
            objects,
            area: area.unwrap_or_default(),
            groups: self.copied_groups(&ids),
        }
    }

    /// Makes something what is pasted from now on, unless it is nothing.
    fn keep(&mut self, taken: Clipboard) -> usize {
        let count = taken.objects.len();
        if count > 0 {
            self.clipboard = taken;
        }
        count
    }

    fn add_copies(
        &mut self,
        verb: &str,
        project: &Project,
        taken: Clipboard,
        by: Point,
    ) -> Option<Step> {
        let Clipboard {
            objects, groups, ..
        } = taken;
        if objects.is_empty() {
            return None;
        }
        let moved = |object| changed_object(&project.board, object, Change::Move(by));
        let copies = numbered(project, objects.into_iter().map(moved));
        let name = named(verb, &copies);
        let (ids, mut commands) = added(copies);
        commands.extend(regrouped(project, &groups, &ids, ids.len()));
        // They are likely to be moved next.
        self.tool = BoardTool::Select;
        self.fresh = ids;
        Some(Step { name, commands })
    }
}

/// Copies whose parts can be put beside those that are there.
pub(super) fn numbered(project: &Project, copies: impl Iterator<Item = Object>) -> Vec<Object> {
    let mut parts = Parts::of(project);
    let copies = copies.map(|mut object| {
        if let Object::Part(part) = &mut object {
            parts.add(part);
        }
        object
    });
    copies.collect()
}

/// What adds these, and what they are then.
pub(super) fn added(objects: Vec<Object>) -> (Vec<BoardItem>, Vec<Command>) {
    let added = objects.into_iter().map(|object| {
        let id = Id::new_v4();
        (BoardItem::Object(id), Command::Add(id, object))
    });
    added.unzip()
}

/// Such as `Cut R1` or `Cut 3 items`.
pub(super) fn named(verb: &str, objects: &[Object]) -> String {
    match objects {
        [only] => format!("{verb} {}", object_name(only)),
        _ => format!("{verb} {} items", objects.len()),
    }
}

/// The symbols that parts stand for, and the references that are in use.
struct Parts {
    symbols: HashSet<Id>,
    references: FreeReferences,
}

impl Parts {
    fn of(project: &Project) -> Self {
        let (parts, whole) = (&project.board.parts, whole(&project.schematic));
        let symbols = whole.schematic.symbols.values();
        let references = symbols.map(|symbol| symbol.reference.as_str());
        let references = references.chain(parts.values().map(|part| part.reference.as_str()));
        Parts {
            symbols: parts.values().filter_map(|part| part.symbol).collect(),
            references: FreeReferences::new(references),
        }
    }

    /// Makes a copied part one that can be put beside the others.
    fn add(&mut self, part: &mut Part) {
        part.locked = false;
        if part
            .symbol
            .is_some_and(|symbol| self.symbols.insert(symbol))
        {
            return;
        }
        part.symbol = None;
        if !self.references.add(&part.reference) {
            let old = &part.reference;
            let prefix = split_reference(old);
            let prefix = prefix.map_or(old.trim_end_matches('?'), |(prefix, _)| prefix);
            part.reference = self.references.take(prefix);
        }
    }
}
