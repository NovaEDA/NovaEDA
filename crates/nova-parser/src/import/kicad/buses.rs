//! The buses of KiCad schematics, which join nets of several sheets.

use std::collections::HashMap;

use nova_core::{LabelKind, Point, Wire};

use super::names::{plain_name, scoped};
use super::{children, find, word};
use crate::import::build::Room;
use crate::import::build::page::{NewLabel, Page, Reach};
use crate::import::build::schematic::NetName;
use crate::parser::sexpr::Node;

/// The most names that one bus stands for.
const MOST_MEMBERS: usize = 4096;

/// The buses of a sheet. They are not in the Nova design, but they can say
/// that nets of two sheets are one.
pub(super) struct Buses {
    pub(super) wires: Vec<Wire>,
    /// Names of buses, with where they are attached.
    names: Vec<(Point, Vec<NetName>)>,
    /// What a name in a group stands for, if it is not one net.
    aliases: HashMap<String, Vec<String>>,
}

impl Buses {
    pub(super) fn new(items: &[Node]) -> Self {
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
        }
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
        /// Groups in groups. KiCad has two of them at most.
        const DEEPEST: usize = 16;
        if let Some(start) = name.find('{').filter(|_| name.ends_with('}')) {
            let mut all = Vec::new();
            if open.len() == DEEPEST {
                return Ok(Some(all));
            }
            for item in name[start + 1..name.len() - 1].split_whitespace() {
                let own = [item.to_string()];
                let (alias, inside) = match self.aliases.get_key_value(item) {
                    Some((alias, inside)) => (alias.as_str(), inside.as_slice()),
                    None => ("", own.as_slice()),
                };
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
            if start > 0 {
                let prefix = format!("{}.", &name[..start]);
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
    pub(super) fn finish(self, same_nets: &mut Vec<[NetName; 2]>) {
        // Which wires and names are one bus.
        let mut groups: Vec<usize> = (0..self.wires.len()).collect();
        let mut merge = |a: usize, b: usize| {
            let (a, b) = (groups[a], groups[b]);
            groups
                .iter_mut()
                .filter(|group| **group == b)
                .for_each(|group| *group = a);
        };
        for (index, wire) in self.wires.iter().enumerate() {
            for (other_index, other) in self.wires[..index].iter().enumerate() {
                let touches = [wire.from, wire.to].iter().any(|end| other.contains(*end))
                    || [other.from, other.to].iter().any(|end| wire.contains(*end));
                if touches {
                    merge(other_index, index);
                }
            }
        }
        let bus_of = |at: Point| {
            let index = self.wires.iter().position(|wire| wire.contains(at));
            index.map(|index| groups[index])
        };
        for (index, (at, members)) in self.names.iter().enumerate() {
            let first = self.names[..index].iter().find(|(other, _)| {
                other == at || (bus_of(*at).is_some() && bus_of(*other) == bus_of(*at))
            });
            let Some((_, first)) = first else {
                continue;
            };
            // Members are the same by name, and else by their place in the bus.
            let own = |(name, _): &NetName| {
                name.rsplit(['/', '.'])
                    .next()
                    .unwrap_or_default()
                    .to_string()
            };
            let has_names = members
                .iter()
                .all(|member| first.iter().any(|other| own(other) == own(member)));
            for (place, member) in members.iter().enumerate() {
                let other = match has_names {
                    true => first.iter().find(|other| own(other) == own(member)),
                    false => first.get(place),
                };
                if let Some(other) = other {
                    same_nets.push([other.clone(), member.clone()]);
                }
            }
        }
    }
}

/// The name, the lowest and the highest number of a bus such as `D[7..0]`.
fn numbered(name: &str) -> Option<(&str, usize, usize)> {
    let (name, range) = name.strip_suffix(']')?.split_once('[')?;
    let (from, to) = range.split_once("..")?;
    let (from, to): (usize, usize) = (from.trim().parse().ok()?, to.trim().parse().ok()?);
    Some((name, from.min(to), from.max(to)))
}
