//! Groups of things that go together.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::{Command, Id, Object};

/// A group: things on a sheet or on a board that are picked and moved as one,
/// such as all that belongs to a power supply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bundle {
    /// The sheet it is on. A board is one page, so there it is always
    /// [`FIRST_SHEET`](crate::FIRST_SHEET).
    pub sheet: Id,
    /// What it is called. It may be empty.
    pub name: String,
    /// What is in it. An ID of something that is not there any more does not
    /// count.
    pub members: BTreeSet<Id>,
}

/// All groups of a design or a board.
pub type Bundles = BTreeMap<Id, Bundle>;

impl Bundle {
    /// The group that something is in. If that are several, which only comes
    /// from joining the work of two people, it is the first.
    pub fn of(groups: &Bundles, id: Id) -> Option<Id> {
        let mut groups = groups.iter();
        let found = groups.find(|(_, group)| group.members.contains(&id));
        found.map(|(group, _)| *group)
    }

    /// The same things, with all that is in a group with one of them.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Bundle, Bundles, Id};
    ///
    /// let [a, b, c] = [1, 2, 3].map(Id::from_u128);
    /// let group = Bundle { members: [a, b].into(), ..Bundle::default() };
    /// let groups = Bundles::from([(Id::nil(), group)]);
    /// assert_eq!(Bundle::whole(&groups, [a, c].into()), [a, b, c].into());
    /// ```
    pub fn whole(groups: &Bundles, mut ids: BTreeSet<Id>) -> BTreeSet<Id> {
        let is_met = |group: &&Bundle| !group.members.is_disjoint(&ids);
        let met = groups.values().filter(is_met);
        let members: Vec<Id> = met
            .flat_map(|group| group.members.iter().copied())
            .collect();
        ids.extend(members);
        ids
    }

    /// What is meant by picking one thing: the group that it is in. If that is
    /// selected already, or some of it, it is the thing alone.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Bundle, Bundles, Id};
    ///
    /// let [a, b] = [1, 2].map(Id::from_u128);
    /// let group = Bundle { members: [a, b].into(), ..Bundle::default() };
    /// let groups = Bundles::from([(Id::nil(), group)]);
    /// let first = Bundle::meant(&groups, a, &[].into());
    /// assert_eq!(first, [a, b].into());
    /// assert_eq!(Bundle::meant(&groups, a, &first), [a].into());
    /// ```
    pub fn meant(groups: &Bundles, id: Id, selected: &BTreeSet<Id>) -> BTreeSet<Id> {
        let group = Bundle::of(groups, id).map(|group| &groups[&group]);
        let is_inside =
            |group: &&Bundle| !selected.is_empty() && selected.is_subset(&group.members);
        match group.filter(|group| !is_inside(group)) {
            Some(group) => group.members.clone(),
            None => [id].into(),
        }
    }

    /// The commands that take things out of their groups. `is_there` says
    /// what the design has, and a group goes that nothing of it stays in.
    /// `object` is what a group is there: on a sheet or on the board.
    pub fn left_by(
        groups: &Bundles,
        ids: &BTreeSet<Id>,
        is_there: impl Fn(Id) -> bool,
        object: fn(Bundle) -> Object,
    ) -> Vec<Command> {
        let left = groups.iter();
        let left = left.filter(|(_, group)| !group.members.is_disjoint(ids));
        let commands = left.map(|(id, group)| {
            let stays = |member: &&Id| !ids.contains(member) && is_there(**member);
            let members: BTreeSet<Id> = group.members.iter().filter(stays).copied().collect();
            match members.is_empty() {
                true => Command::Remove(*id),
                false => {
                    let group = Bundle {
                        members,
                        ..group.clone()
                    };
                    Command::Replace(*id, object(group))
                }
            }
        });
        commands.collect()
    }
}

/// Hands out names for new groups, none of them twice.
#[derive(Debug, Default)]
pub struct BundleNames {
    used: HashSet<String>,
    /// The last number that was given to each beginning of a name.
    last: HashMap<String, u64>,
}

impl BundleNames {
    /// The name that a group gets first.
    pub const FIRST: &str = "Group 1";

    /// Names beside those that some groups have.
    pub fn new(groups: &Bundles) -> Self {
        BundleNames {
            used: groups.values().map(|group| group.name.clone()).collect(),
            last: HashMap::new(),
        }
    }

    /// The name, or if a group has it, the same with the next free number. No
    /// name stays none.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::BundleNames;
    ///
    /// let mut names = BundleNames::default();
    /// let names = ["Group 1", "Group 1", "Power", "Power"].map(|name| names.take(name));
    /// assert_eq!(names, ["Group 1", "Group 2", "Power", "Power 2"]);
    /// ```
    pub fn take(&mut self, name: &str) -> String {
        if name.is_empty() || self.used.insert(name.to_string()) {
            return name.to_string();
        }
        let start = name.trim_end_matches(|letter: char| letter.is_ascii_digit());
        // A number too large to count on from is a part of the name.
        let (start, number) = match name[start.len()..].parse::<u32>() {
            Ok(number) => (start, u64::from(number)),
            Err(_) => (name, 1),
        };
        let start = start.trim_end().to_string();
        let last = self.last.entry(start.clone()).or_insert(number);
        loop {
            *last += 1;
            let name = format!("{start} {last}");
            if self.used.insert(name.clone()) {
                return name;
            }
        }
    }
}
