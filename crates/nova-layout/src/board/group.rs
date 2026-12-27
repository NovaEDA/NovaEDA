//! Things on a board that go together, and what can be picked at all.

use std::collections::BTreeSet;

use nova_core::{Bundle, BundleNames, Command, Id, Object, Point, Project};

use super::{BoardEditor, BoardItem, Step};

/// What can be kept from being picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BoardKind {
    /// Parts that can be moved.
    Part,
    /// Parts that are locked.
    LockedPart,
    /// References of parts.
    Reference,
    /// Tracks.
    Track,
    /// Vias.
    Via,
    /// Areas of copper.
    Zone,
    /// Areas that something has to stay out of.
    Keepout,
    /// Holes that belong to no part.
    Hole,
    /// Lines, figures and texts.
    Drawing,
    /// Sizes that are written.
    Dimension,
    /// Lines that the board is cut along.
    Edge,
}

impl BoardKind {
    /// Every kind, as they are listed.
    pub const ALL: [BoardKind; 11] = [
        BoardKind::Part,
        BoardKind::LockedPart,
        BoardKind::Reference,
        BoardKind::Track,
        BoardKind::Via,
        BoardKind::Zone,
        BoardKind::Keepout,
        BoardKind::Hole,
        BoardKind::Drawing,
        BoardKind::Dimension,
        BoardKind::Edge,
    ];
}

/// Copies of groups, each with a name and the numbers of what is in it.
pub(super) type Copied = Vec<(String, Vec<usize>)>;

impl BoardEditor {
    /// What kind of thing an item is.
    fn kind_of(&self, item: BoardItem) -> BoardKind {
        let board = &self.seen.board;
        let id = match item {
            BoardItem::Outline => return BoardKind::Edge,
            BoardItem::Caption(_) => return BoardKind::Reference,
            BoardItem::Object(id) => id,
        };
        match board.parts.get(&id) {
            Some(part) if part.locked => BoardKind::LockedPart,
            Some(_) => BoardKind::Part,
            _ if board.tracks.contains_key(&id) => BoardKind::Track,
            _ if board.vias.contains_key(&id) => BoardKind::Via,
            _ if board.zones.contains_key(&id) => BoardKind::Zone,
            _ if board.keepouts.contains_key(&id) => BoardKind::Keepout,
            _ if board.holes.contains_key(&id) => BoardKind::Hole,
            _ if board.dimensions.contains_key(&id) => BoardKind::Dimension,
            _ if board.cuts.contains_key(&id) => BoardKind::Edge,
            _ => BoardKind::Drawing,
        }
    }

    /// Whether things of a kind can be picked.
    pub fn is_pickable(&self, kind: BoardKind) -> bool {
        !self.passed_over.contains(&kind)
    }

    /// Whether everything can be picked.
    pub fn is_all_pickable(&self) -> bool {
        self.passed_over.is_empty()
    }

    /// Says whether things of a kind can be picked. If not, those that are
    /// selected are so no longer. As a part of a group they still are.
    pub fn set_pickable(&mut self, kind: BoardKind, is_pickable: bool) {
        if is_pickable {
            self.passed_over.remove(&kind);
            return;
        }
        self.passed_over.insert(kind);
        let kept = self.selection.iter().copied();
        let kept: Vec<BoardItem> = kept.filter(|item| self.kind_of(*item) != kind).collect();
        self.select(kept);
    }

    /// Whether an item can be picked by itself.
    pub(super) fn is_picked(&self, item: BoardItem) -> bool {
        self.passed_over.is_empty() || self.is_pickable(self.kind_of(item))
    }

    /// What is selected of what can be in a group.
    fn selected_ids(&self) -> BTreeSet<Id> {
        self.selection.iter().filter_map(|item| item.id()).collect()
    }

    /// What picking an item means: all of the group that it is in. Of a group
    /// that is selected already, it is the item alone.
    pub(super) fn meant(&self, item: BoardItem) -> BTreeSet<BoardItem> {
        let Some(id) = item.id() else {
            return [item].into();
        };
        let ids = self.selected_ids();
        // With the outline or a reference, more than a group is selected.
        let selected = match ids.len() == self.selection.len() {
            true => ids,
            false => BTreeSet::new(),
        };
        let meant = Bundle::meant(&self.seen.board.groups, id, &selected);
        meant.into_iter().map(BoardItem::Object).collect()
    }

    /// Selects an item with the group that it is in. With `add`, what was
    /// selected stays so.
    pub fn pick(&mut self, item: BoardItem, add: bool) {
        let mut selection = self.meant(item);
        if add {
            selection.extend(self.selection.iter().copied());
        }
        self.select(selection);
    }

    /// Selects what [`BoardEditor::hit_box`] finds, with the groups that it is
    /// in. With `add`, what was selected stays so.
    pub fn pick_box(&mut self, a: Point, b: Point, add: bool) {
        let found = self.hit_box(a, b);
        let ids = found.iter().filter_map(|item| item.id()).collect();
        let whole = Bundle::whole(&self.seen.board.groups, ids);
        let whole = whole.into_iter().map(BoardItem::Object);
        let mut selection: BTreeSet<BoardItem> = found.iter().copied().chain(whole).collect();
        if add {
            selection.extend(self.selection.iter().copied());
        }
        self.select(selection);
    }

    /// Whether an item is in a group of which something is not among `items`.
    pub(super) fn is_of_more(&self, item: BoardItem, items: &BTreeSet<BoardItem>) -> bool {
        let groups = &self.seen.board.groups;
        let group = item.id().and_then(|id| Bundle::of(groups, id));
        group.is_some_and(|group| {
            let mut others = groups[&group]
                .members
                .iter()
                .map(|id| BoardItem::Object(*id));
            others.any(|other| !items.contains(&other) && self.scene.has(other))
        })
    }

    /// The group that is selected, if it is one and nothing else.
    pub fn group(&self) -> Option<(Id, &Bundle)> {
        let ids = self.selected_ids();
        let groups = &self.seen.board.groups;
        let id = Bundle::of(groups, *ids.first()?)?;
        let group = &groups[&id];
        let members = group.members.iter();
        let there = members.filter(|id| self.scene.has(BoardItem::Object(**id)));
        let is_all = ids.len() == self.selection.len() && there.eq(&ids);
        is_all.then_some((id, group))
    }

    /// Makes what is selected a group of its own. What was in others leaves
    /// them.
    pub fn make_group(&self, project: &Project) -> Option<Step> {
        let members = self.selected_ids();
        if members.len() < 2 || self.group().is_some() {
            return None;
        }
        let groups = &project.board.groups;
        let mut commands = self.leaving(project, &members);
        let group = Bundle {
            name: BundleNames::new(groups).take(BundleNames::FIRST),
            members,
            ..Bundle::default()
        };
        let name = format!("Group {} items", group.members.len());
        commands.push(Command::Add(Id::new_v4(), Object::BoardGroup(group)));
        Some(Step { name, commands })
    }

    /// Takes what is selected out of its groups. A group of which nothing stays
    /// is gone.
    pub fn ungroup(&self, project: &Project) -> Option<Step> {
        let commands = self.leaving(project, &self.selected_ids());
        let name = "Ungroup".to_string();
        (!commands.is_empty()).then_some(Step { name, commands })
    }

    /// Gives a group another name.
    pub fn rename_group(&self, project: &Project, id: Id, name: &str) -> Option<Step> {
        let mut group = project.board.groups.get(&id)?.clone();
        let name = name.trim();
        if group.name == name {
            return None;
        }
        group.name = name.to_string();
        Some(Step {
            name: format!("Rename group to {name}"),
            commands: vec![Command::Replace(id, Object::BoardGroup(group))],
        })
    }

    /// The commands that take things out of their groups.
    pub(super) fn leaving(&self, project: &Project, ids: &BTreeSet<Id>) -> Vec<Command> {
        let board = &project.board;
        Bundle::left_by(&board.groups, ids, |id| board.has(id), Object::BoardGroup)
    }

    /// The groups that are wholly among some things, as they would be copied.
    pub(super) fn copied_groups(&self, ids: &[Id]) -> Copied {
        let board = &self.seen.board;
        let groups = board.groups.values().filter_map(|group| {
            let members = group.members.iter().filter(|id| board.has(**id));
            let numbers = members.map(|id| ids.binary_search(id).ok());
            let numbers: Vec<usize> = numbers.collect::<Option<_>>()?;
            (!numbers.is_empty()).then(|| (group.name.clone(), numbers))
        });
        groups.collect()
    }
}

/// What makes copies the groups that the originals were. `items` are the
/// copies, `count` of each time.
pub(super) fn regrouped(
    project: &Project,
    groups: &Copied,
    items: &[BoardItem],
    count: usize,
) -> Vec<Command> {
    let mut names = BundleNames::new(&project.board.groups);
    let times = items.chunks(count.max(1)).flat_map(|items| {
        let ids = |numbers: &[usize]| -> BTreeSet<Id> {
            let items = numbers.iter().filter_map(|number| items.get(*number));
            items.filter_map(|item| item.id()).collect()
        };
        groups
            .iter()
            .map(move |(name, numbers)| (name, ids(numbers)))
    });
    let commands = times.map(|(name, members)| {
        let group = Bundle {
            name: names.take(name),
            members,
            ..Bundle::default()
        };
        Command::Add(Id::new_v4(), Object::BoardGroup(group))
    });
    commands.collect()
}
