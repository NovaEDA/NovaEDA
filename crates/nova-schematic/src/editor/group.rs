//! Things on a sheet that go together, and what can be picked at all.

use std::collections::{BTreeSet, HashMap};

use nova_core::{Bundle, BundleNames, Command, Id, Object, Point};

use super::{EditError, Editor};

/// What can be kept from being picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SheetKind {
    /// Parts and their further units.
    Symbol,
    /// Wires and buses.
    Wire,
    /// Names of nets, and what is on none.
    Label,
    /// Blocks that show another sheet.
    Block,
    /// Lines, figures and texts.
    Drawing,
}

impl SheetKind {
    /// Every kind, as they are listed.
    pub const ALL: [SheetKind; 5] = [
        SheetKind::Symbol,
        SheetKind::Wire,
        SheetKind::Label,
        SheetKind::Block,
        SheetKind::Drawing,
    ];
}

impl Editor {
    /// What kind of thing something on the shown sheet is.
    fn kind_of(&self, id: Id) -> SheetKind {
        let page = &self.page;
        if page.symbols.contains_key(&id) || page.units.contains_key(&id) {
            SheetKind::Symbol
        } else if page.wires.contains_key(&id) || page.buses.contains_key(&id) {
            SheetKind::Wire
        } else if page.blocks.contains_key(&id) {
            SheetKind::Block
        } else if page.sketches.contains_key(&id) {
            SheetKind::Drawing
        } else {
            SheetKind::Label
        }
    }

    /// Whether things of a kind can be picked.
    pub fn is_pickable(&self, kind: SheetKind) -> bool {
        !self.passed_over.contains(&kind)
    }

    /// Whether everything can be picked.
    pub fn is_all_pickable(&self) -> bool {
        self.passed_over.is_empty()
    }

    /// Says whether things of a kind can be picked. If not, those that are
    /// selected are so no longer. As a part of a group they still are.
    pub fn set_pickable(&mut self, kind: SheetKind, is_pickable: bool) {
        if is_pickable {
            self.passed_over.remove(&kind);
            return;
        }
        self.passed_over.insert(kind);
        let kept = self.selection.iter().copied();
        let kept: Vec<Id> = kept.filter(|id| self.kind_of(*id) != kind).collect();
        self.select(kept);
    }

    /// Whether something can be picked by itself.
    pub(crate) fn is_picked(&self, id: Id) -> bool {
        self.passed_over.is_empty() || self.is_pickable(self.kind_of(id))
    }

    /// Selects something with the group that it is in, or if that is selected
    /// already, it alone. With `add`, what was selected stays so.
    pub fn pick(&mut self, id: Id, add: bool) {
        let mut selection = Bundle::meant(&self.page.groups, id, &self.selection);
        if add {
            selection.extend(&self.selection);
        }
        self.select(selection);
    }

    /// Selects what [`Editor::hit_box`] finds, with the groups that it is in.
    /// With `add`, what was selected stays so.
    pub fn pick_box(&mut self, a: Point, b: Point, add: bool) {
        let found = self.hit_box(a, b).into_iter().collect();
        let mut selection = Bundle::whole(&self.page.groups, found);
        if add {
            selection.extend(&self.selection);
        }
        self.select(selection);
    }

    /// Selects what is at a point and nothing else, or with `add` puts it to
    /// the selection or takes it from there.
    pub(crate) fn pick_at(&mut self, at: Point, tolerance: i64, add: bool) {
        match self.hit(at, tolerance) {
            Some(id) if add && self.selection.contains(&id) => {
                let gone = Bundle::whole(&self.page.groups, [id].into());
                self.select(&self.selection.clone() - &gone);
            }
            Some(id) => self.pick(id, add),
            None if add => {}
            None => self.select([]),
        }
    }

    /// Whether something is in a group of which something is not among `ids`.
    pub(crate) fn is_of_more(&self, id: Id, ids: &BTreeSet<Id>) -> bool {
        let groups = &self.page.groups;
        Bundle::of(groups, id).is_some_and(|group| {
            let mut others = groups[&group].members.iter();
            others.any(|other| !ids.contains(other) && self.is_shown(*other))
        })
    }

    /// The group that is selected, if it is one and nothing else.
    pub fn group(&self) -> Option<(Id, &Bundle)> {
        let groups = &self.page.groups;
        let id = Bundle::of(groups, *self.selection.first()?)?;
        let group = &groups[&id];
        let there = group.members.iter().filter(|id| self.is_shown(**id));
        there.eq(&self.selection).then_some((id, group))
    }

    /// Makes what is selected a group of its own. What was in others leaves
    /// them. Returns whether there is a new group.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if the group cannot be added.
    pub fn make_group(&mut self) -> Result<bool, EditError> {
        if self.selection.len() < 2 || self.group().is_some() {
            return Ok(false);
        }
        let mut commands = self.leaving(&self.selection);
        let mut names = BundleNames::new(&self.project.schematic.groups);
        let group = Bundle {
            sheet: self.place.sheet,
            name: names.take(BundleNames::FIRST),
            members: self.selection.clone(),
        };
        let name = format!("Group {} items", group.members.len());
        commands.push(Command::Add(Id::new_v4(), Object::Group(group)));
        self.execute(name, commands)?;
        Ok(true)
    }

    /// Takes what is selected out of its groups. A group of which nothing stays
    /// is gone. Returns whether anything was in one.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Command`] if a group cannot be changed.
    pub fn ungroup(&mut self) -> Result<bool, EditError> {
        let commands = self.leaving(&self.selection);
        if commands.is_empty() {
            return Ok(false);
        }
        self.execute("Ungroup", commands)?;
        Ok(true)
    }

    /// Gives a group another name.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::Missing`] if there is no such group.
    pub fn rename_group(&mut self, id: Id, name: &str) -> Result<(), EditError> {
        let group = self.project.schematic.groups.get(&id);
        let mut group = group.ok_or(EditError::Missing)?.clone();
        let name = name.trim();
        if group.name == name {
            return Ok(());
        }
        group.name = name.to_string();
        let commands = vec![Command::Replace(id, Object::Group(group))];
        self.execute(format!("Rename group to {name}"), commands)
    }

    /// The commands that take things out of their groups.
    fn leaving(&self, ids: &BTreeSet<Id>) -> Vec<Command> {
        let schematic = &self.project.schematic;
        let is_there = |id| schematic.sheet_of(id).is_some();
        Bundle::left_by(&schematic.groups, ids, is_there, Object::Group)
    }

    /// What becomes of the groups when these things go away. `heirs` are
    /// further units, each with the symbol that takes its place.
    pub(super) fn without(&self, ids: &BTreeSet<Id>, heirs: &HashMap<Id, Id>) -> Vec<Command> {
        let schematic = &self.project.schematic;
        let groups = schematic.groups.iter().filter(|(id, _)| !ids.contains(id));
        let commands = groups.filter_map(|(id, group)| {
            let staying = group.members.iter().filter(|id| !ids.contains(id));
            let members = staying.map(|id| *heirs.get(id).unwrap_or(id));
            let members: BTreeSet<Id> = members.collect();
            if members == group.members {
                return None;
            }
            let is_there = |id: &Id| schematic.sheet_of(*id).is_some();
            if !members.iter().any(is_there) {
                return Some(Command::Remove(*id));
            }
            let group = Bundle {
                members,
                ..group.clone()
            };
            Some(Command::Replace(*id, Object::Group(group)))
        });
        commands.collect()
    }

    /// What becomes of the groups when these things go to another sheet: those
    /// that are wholly among them go along, and the others stay without them.
    pub(super) fn resettled(&self, ids: &BTreeSet<Id>, sheet: Id) -> Vec<Command> {
        let mut leaving = ids.clone();
        let mut commands = Vec::new();
        for (id, group) in &self.page.groups {
            let mut there = group.members.iter().filter(|id| self.is_shown(**id));
            if there.clone().next().is_some() && there.all(|id| ids.contains(id)) {
                leaving = &leaving - &group.members;
                let mut group = group.clone();
                group.sheet = sheet;
                commands.push(Command::Replace(*id, Object::Group(group)));
            }
        }
        commands.extend(self.leaving(&leaving));
        commands
    }

    /// The groups that are wholly selected, as they would be copied. `own` says
    /// what the copy of each thing is known by.
    pub(super) fn copied_groups(&self, own: &HashMap<Id, Id>) -> Vec<Bundle> {
        let groups = self.page.groups.values().filter_map(|group| {
            let there = group.members.iter().filter(|id| self.is_shown(**id));
            let members = there.map(|id| own.get(id).copied());
            let members: BTreeSet<Id> = members.collect::<Option<_>>()?;
            (!members.is_empty()).then(|| Bundle {
                members,
                ..group.clone()
            })
        });
        groups.collect()
    }

    /// The commands that make copies the groups that the originals were. `new`
    /// says what each of those has become.
    pub(super) fn regrouped(&self, groups: Vec<Bundle>, new: &HashMap<Id, Id>) -> Vec<Command> {
        let mut names = BundleNames::new(&self.project.schematic.groups);
        let commands = groups.into_iter().map(|group| {
            let members = group.members.iter().filter_map(|id| new.get(id).copied());
            let group = Bundle {
                sheet: self.place.sheet,
                name: names.take(&group.name),
                members: members.collect(),
            };
            Command::Add(Id::new_v4(), Object::Group(group))
        });
        commands.collect()
    }
}
