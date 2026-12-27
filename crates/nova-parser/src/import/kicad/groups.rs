//! Reading the groups of KiCad sheets and boards.
//!
//! In KiCad a group can be in another one. In Nova it cannot, so all that is in
//! a group and in those inside of it becomes one.

use std::collections::{HashMap, HashSet};

use nova_core::{Bundle, Bundles, Id};

use super::board::id_of;
use super::{find, word};
use crate::import::build::Ids;
use crate::parser::sexpr::Node;

/// The groups that were found, until all that they are of is there.
#[derive(Debug, Default)]
pub(super) struct Found {
    groups: Vec<Group>,
    /// What things became that are several here, such as an arc on a board.
    pieces: HashMap<Id, Vec<Id>>,
}

#[derive(Debug)]
struct Group {
    id: Option<Id>,
    name: String,
    members: Vec<Id>,
}

fn id(text: &str) -> Option<Id> {
    Id::parse_str(text).ok()
}

impl Found {
    /// Reads what is in `(group "Power" (uuid "…") (members "…" "…"))`. Before
    /// KiCad 8, the ID has another name and stands alone.
    pub(super) fn read(&mut self, items: &[Node]) {
        let own = find(items, "id").and_then(|rest| word(rest.first()?));
        let members = find(items, "members").unwrap_or_default().iter();
        self.groups.push(Group {
            id: id_of(items).or(own).and_then(id),
            name: items.first().and_then(word).unwrap_or_default().to_string(),
            members: members.filter_map(|member| id(word(member)?)).collect(),
        });
    }

    /// Notes which IDs something was given, by that in its file.
    pub(super) fn note(&mut self, items: &[Node], given: &[Id]) {
        if let ([_, _, ..], Some(id)) = (given, id_of(items).and_then(id)) {
            self.pieces.insert(id, given.to_vec());
        }
    }

    /// The groups that are in no other one, with all that is there of what is
    /// in them. `sheet` says on which sheet something is, if it is there.
    pub(super) fn finish(self, ids: &mut Ids, sheet: impl Fn(Id) -> Option<Id>) -> Bundles {
        let Found { groups, pieces } = self;
        let inside: HashMap<Id, &Group> = (groups.iter())
            .filter_map(|group| Some((group.id?, group)))
            .collect();
        let inner: HashSet<Id> = (groups.iter())
            .flat_map(|group| group.members.iter().copied())
            .filter(|member| inside.contains_key(member))
            .collect();
        let mut bundles = Bundles::new();
        let mut seen = HashSet::new();
        for group in &groups {
            if group.id.is_some_and(|id| inner.contains(&id)) {
                continue;
            }
            let mut bundle = Bundle {
                name: group.name.clone(),
                ..Bundle::default()
            };
            let mut open: Vec<Id> = group.members.clone();
            while let Some(member) = open.pop() {
                if !seen.insert(member) {
                    continue;
                }
                if let Some(group) = inside.get(&member) {
                    open.extend(&group.members);
                }
                open.extend(pieces.get(&member).into_iter().flatten());
                let Some(sheet) = sheet(member) else {
                    continue;
                };
                if bundle.members.is_empty() {
                    bundle.sheet = sheet;
                }
                if bundle.sheet == sheet {
                    bundle.members.insert(member);
                }
            }
            if !bundle.members.is_empty() {
                bundles.insert(ids.take_id(group.id), bundle);
            }
        }
        bundles
    }
}
