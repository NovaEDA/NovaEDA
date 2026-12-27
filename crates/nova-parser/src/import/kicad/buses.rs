//! The buses of KiCad schematics, which join nets of several sheets.

use std::collections::HashMap;

use nova_core::{Groups, LabelKind, Point, Wire};

use super::names::{plain_name, scoped};
use super::{children, find, word};
use crate::import::build::Room;
use crate::import::build::page::{NewLabel, Page, Reach};
use crate::import::build::schematic::NetName;
use crate::parser::sexpr::Node;

/// The most names that one bus stands for.
const MOST_MEMBERS: usize = 4096;

/// Groups in groups. KiCad has two of them at most.
const DEEPEST: usize = 16;

/// The buses of a sheet. If each use of a sheet becomes a sheet, they are not in
/// the Nova design, but they can say that nets of two sheets are one.
pub(super) struct Buses {
    wires: Vec<(usize, Wire)>,
    /// Names of buses, with where they are attached.
    names: Vec<(Point, Vec<NetName>)>,
    /// What a name in a group stands for, if it is not one net.
    aliases: HashMap<String, Vec<String>>,
    /// Whether the buses are taken over as they are.
    are_drawn: bool,
}

impl Buses {
    pub(super) fn new(items: &[Node], are_drawn: bool) -> Self {
        let aliases = children(items, "bus_alias")
            .filter_map(|(_, rest)| {
                let members = find(rest, "members")?.iter().filter_map(word);
                Some((
                    word(rest.first()?)?.to_string(),
                    members.map(plain_name).collect(),
                ))
            })
            .collect();
        Buses {
            wires: Vec::new(),
            names: Vec::new(),
            aliases,
            are_drawn,
        }
    }

    /// The name of a net or a bus as Nova writes it, which has no other names
    /// for groups. `None` if it stands for nothing.
    pub(super) fn plain(
        &self,
        name: &str,
        room: &mut Room,
    ) -> Result<Option<String>, &'static str> {
        let mut left = MOST_MEMBERS;
        self.plain_in(name, &mut Vec::new(), &mut left, room)
    }

    fn plain_in<'b>(
        &'b self,
        name: &str,
        open: &mut Vec<&'b str>,
        left: &mut usize,
        room: &mut Room,
    ) -> Result<Option<String>, &'static str> {
        room.take_texts([name])?;
        let Some((prefix, inside)) = group(name) else {
            return Ok(Some(name.to_string()));
        };
        if open.len() == DEEPEST {
            return Ok(None);
        }
        let mut all: Vec<String> = Vec::new();
        for item in inside.split_whitespace() {
            let own = [item.to_string()];
            let (alias, inside) = self.inside(item, &own);
            if !alias.is_empty() && open.contains(&alias) {
                // It stands for itself, which adds nothing.
                continue;
            }
            open.push(alias);
            for item in inside {
                if *left == 0 {
                    break;
                }
                *left -= 1;
                all.extend(self.plain_in(item, open, left, room)?);
            }
            open.pop();
        }
        Ok((!all.is_empty()).then(|| format!("{prefix}{{{}}}", all.join(" "))))
    }

    /// The name of the group that an item of another one stands for, with what
    /// is in it. An item for itself has no name.
    fn inside<'b: 'o, 'o>(&'b self, item: &str, own: &'o [String]) -> (&'b str, &'o [String]) {
        match self.aliases.get_key_value(item) {
            Some((alias, inside)) => (alias.as_str(), inside.as_slice()),
            None => ("", own),
        }
    }

    /// Adds a piece of a bus.
    pub(super) fn add(&mut self, wire: Wire) {
        self.wires.push((self.wires.len(), wire));
    }

    /// Adds a label to the page, or, if it names several nets, a bus.
    pub(super) fn label_or_bus(
        &mut self,
        text: &str,
        scope: &str,
        reach: Reach,
        at: Point,
        page: &mut Page,
        room: &mut Room,
    ) -> Result<(), &'static str> {
        let full = |name: &str| match reach {
            Reach::Global => name.to_string(),
            _ => scoped(scope, name),
        };
        room.take(1, scope.len())?;
        if self.are_drawn {
            let name = self.plain(text, room)?;
            page.labels.extend(name.map(|name| NewLabel {
                name,
                kind: LabelKind::Signal,
                at,
                reach,
                id: None,
            }));
            return Ok(());
        }
        match self.members(text, room)? {
            Some(members) => {
                room.take(members.len(), scope.len())?;
                let members = members.iter().map(|name| (full(name), reach)).collect();
                self.names.push((at, members));
            }
            None => page.labels.push(NewLabel {
                name: full(text),
                kind: LabelKind::Signal,
                at,
                reach,
                id: None,
            }),
        }
        Ok(())
    }

    /// The nets that the name of a bus stands for: `D[0..7]`, or a group such
    /// as `USB{DP DM}`. `None` if it is the name of one net.
    fn members(&self, name: &str, room: &mut Room) -> Result<Option<Vec<String>>, &'static str> {
        let mut left = MOST_MEMBERS;
        self.members_in(name, &mut Vec::new(), &mut left, room)
    }

    /// `open` are the groups that `name` is in, by the name of their alias.
    /// `left` is how many names may still be looked at.
    fn members_in<'b>(
        &'b self,
        name: &str,
        open: &mut Vec<&'b str>,
        left: &mut usize,
        room: &mut Room,
    ) -> Result<Option<Vec<String>>, &'static str> {
        if let Some((prefix, inside)) = group(name) {
            let mut all = Vec::new();
            if open.len() == DEEPEST {
                return Ok(Some(all));
            }
            for item in inside.split_whitespace() {
                let own = [item.to_string()];
                let (alias, inside) = self.inside(item, &own);
                if !alias.is_empty() && open.contains(&alias) {
                    // It stands for itself, which adds nothing.
                    continue;
                }
                open.push(alias);
                for item in inside {
                    if *left == 0 {
                        break;
                    }
                    *left -= 1;
                    match self.members_in(item, open, left, room)? {
                        Some(members) => all.extend(members),
                        None => {
                            room.take_texts([item.as_str()])?;
                            all.push(item.clone());
                        }
                    }
                }
                open.pop();
            }
            if !prefix.is_empty() {
                let prefix = format!("{prefix}.");
                room.take(all.len(), prefix.len())?;
                all.iter_mut().for_each(|name| name.insert_str(0, &prefix));
            }
            return Ok(Some(all));
        }
        let Some((name, low, high)) = numbered(name) else {
            return Ok(None);
        };
        if high - low >= *left {
            return Ok(Some(Vec::new()));
        }
        *left -= high - low;
        room.take(high - low + 1, size_of::<String>() + name.len())?;
        Ok(Some(
            (low..=high).map(|index| format!("{name}{index}")).collect(),
        ))
    }

    /// Adds which names are one net because their buses are joined.
    pub(super) fn finish(
        self,
        same_nets: &mut Vec<[NetName; 2]>,
        room: &mut Room,
    ) -> Result<(), &'static str> {
        // The wires are numbered first, then the names.
        let first_name = self.wires.len();
        let mut groups = Groups::new(first_name + self.names.len());
        let places = self.names.iter().enumerate();
        groups.join_touching(
            &self.wires,
            places.map(|(index, (at, _))| (*at, first_name + index)),
        );
        // The members of the first name of each bus, also by their own names.
        let mut buses: HashMap<usize, (&[NetName], HashMap<&str, &NetName>)> = HashMap::new();
        for (index, (_, members)) in self.names.iter().enumerate() {
            let Some((first, by_name)) = buses.get(&groups.of(first_name + index)) else {
                let mut by_name = HashMap::new();
                for member in members {
                    by_name.entry(own_name(member)).or_insert(member);
                }
                buses.insert(groups.of(first_name + index), (members, by_name));
                continue;
            };
            // Members are the same by name, and else by their place in the bus.
            let has_names = (members.iter()).all(|member| by_name.contains_key(own_name(member)));
            for (place, member) in members.iter().enumerate() {
                let other = match has_names {
                    true => by_name.get(own_name(member)).copied(),
                    false => first.get(place),
                };
                if let Some(other) = other {
                    room.take_texts([other.0.as_str(), &member.0])?;
                    same_nets.push([other.clone(), member.clone()]);
                }
            }
        }
        Ok(())
    }
}

/// What is in front of and in the brackets of a group such as `USB{DP DM}`.
fn group(name: &str) -> Option<(&str, &str)> {
    name.strip_suffix('}')?.split_once('{')
}

/// The name, the lowest and the highest number of a bus such as `D[7..0]`.
fn numbered(name: &str) -> Option<(&str, usize, usize)> {
    let (name, range) = name.strip_suffix(']')?.split_once('[')?;
    let (from, to) = range.split_once("..")?;
    let (from, to): (usize, usize) = (from.trim().parse().ok()?, to.trim().parse().ok()?);
    Some((name, from.min(to), from.max(to)))
}

/// The name of a net without the sheets and buses it is in.
fn own_name((name, _): &NetName) -> &str {
    name.rsplit(['/', '.']).next().unwrap_or_default()
}
