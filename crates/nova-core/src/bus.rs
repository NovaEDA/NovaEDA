//! Buses: what their names stand for, and what is on them.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use crate::whole::Whole;
use crate::{Groups, Id, Label, LabelKind, Point, PointIndex, Schematic, Wire};

/// The most nets that one name stands for.
const MOST_MEMBERS: usize = 4096;

/// The most bytes that the names of one bus take together.
const ROOM_OF_NAME: usize = 1 << 20;

/// The most bytes that all buses of a design take together.
const ROOM_OF_ALL: usize = 1 << 27;

/// What a net of a bus takes beside its name.
const ROOM_OF_NET: usize = 64;

/// How deep groups can be in one another.
const DEEPEST: usize = 16;

/// The names of the nets that a bus of this name stands for, or `None` if it is
/// the name of one net.
///
/// - `D[0..7]` stands for `D0` to `D7`, and `D[0..7]_N` for `D0_N` to `D7_N`.
/// - `USB{DP DM}` stands for `USB.DP` and `USB.DM`, and `{SDA SCL}` for `SDA`
///   and `SCL`. A group can have names of buses in it.
///
/// A name that would stand for thousands of nets stands for none.
///
/// # Examples
///
/// ```
/// use nova_core::bus_members;
///
/// assert_eq!(bus_members("D[0..2]").unwrap(), ["D0", "D1", "D2"]);
/// assert_eq!(bus_members("X{A[0..1] B}").unwrap(), ["X.A0", "X.A1", "X.B"]);
/// assert_eq!(bus_members("RESET"), None);
/// ```
pub fn bus_members(name: &str) -> Option<Vec<String>> {
    let mut room = ROOM_OF_NAME;
    let members = members_in(name, DEEPEST, &mut room)?;
    let is_fine = room > 0 && members.len() <= MOST_MEMBERS;
    Some(if is_fine { members } else { Vec::new() })
}

/// Whether a name stands for several nets, as [`bus_members`] tells.
pub(crate) fn is_bus_name(name: &str) -> bool {
    Several::of(name).is_some()
}

/// The two ways to name several nets.
enum Several<'a> {
    /// `prefix[low..high]suffix`
    Range {
        prefix: &'a str,
        low: usize,
        high: usize,
        suffix: &'a str,
    },
    /// `prefix{item item}`
    Group {
        prefix: &'a str,
        items: Vec<&'a str>,
    },
}

impl<'a> Several<'a> {
    fn of(name: &'a str) -> Option<Self> {
        if let Some(inside) = name.strip_suffix('}')
            && let Some((prefix, inside)) = inside.split_once('{')
        {
            // This is how KiCad writes a line over a name.
            if prefix.ends_with('~') {
                return None;
            }
            let items = split_items(inside).filter(|items| !items.is_empty())?;
            return Some(Several::Group { prefix, items });
        }
        let (prefix, rest) = name.split_once('[')?;
        let (range, suffix) = rest.split_once(']')?;
        let (from, to) = range.split_once("..")?;
        let number = |text: &str| {
            let text = text.trim();
            let is_number = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
            // One that is too large is a number too.
            is_number.then(|| text.parse::<usize>().unwrap_or(usize::MAX))
        };
        let (from, to) = (number(from)?, number(to)?);
        Some(Several::Range {
            prefix,
            low: from.min(to),
            high: from.max(to),
            suffix,
        })
    }
}

/// As [`bus_members`], with groups up to `depth`. Nothing more is put together
/// when there is no `room` left.
fn members_in(name: &str, depth: usize, room: &mut usize) -> Option<Vec<String>> {
    match Several::of(name)? {
        Several::Group { prefix, items } => {
            let mut all = Vec::new();
            for item in items {
                let own = match depth {
                    0 => None,
                    _ => members_in(item, depth - 1, room),
                };
                for member in own.unwrap_or_else(|| vec![item.to_string()]) {
                    *room = room.saturating_sub(prefix.len() + member.len() + 1);
                    if *room == 0 {
                        return Some(Vec::new());
                    }
                    all.push(match prefix {
                        "" => member,
                        prefix => format!("{prefix}.{member}"),
                    });
                }
            }
            Some(all)
        }
        Several::Range {
            prefix,
            low,
            high,
            suffix,
        } => {
            let letters = prefix.len() + suffix.len() + 4;
            *room = room.saturating_sub(letters.saturating_mul((high - low).saturating_add(1)));
            if *room == 0 || high - low >= MOST_MEMBERS {
                return Some(Vec::new());
            }
            let members = (low..=high).map(|index| format!("{prefix}{index}{suffix}"));
            Some(members.collect())
        }
    }
}

/// Splits what is in a group at its blanks, but not within groups in it.
/// `None` if the brackets do not match.
fn split_items(text: &str) -> Option<Vec<&str>> {
    let (mut depth, mut start) = (0_usize, 0);
    let mut items = Vec::new();
    for (at, letter) in text.char_indices() {
        match letter {
            '{' => depth += 1,
            '}' => depth = depth.checked_sub(1)?,
            _ if letter.is_whitespace() && depth == 0 => {
                items.push(&text[start..at]);
                start = at + letter.len_utf8();
            }
            _ => {}
        }
    }
    items.push(&text[start..]);
    items.retain(|item| !item.is_empty());
    (depth == 0).then_some(items)
}

/// Where a name is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Scope {
    /// On every sheet.
    All,
    /// On one sheet.
    Sheet(Id),
    /// On the pins of the block that shows this sheet, and on its ports.
    Port(Id),
}

impl Scope {
    /// The scopes of the names of a label, on its sheet.
    pub(crate) fn of(label: &Label) -> Vec<Scope> {
        match label.kind {
            LabelKind::Signal => vec![Scope::Sheet(label.sheet)],
            LabelKind::Port => vec![Scope::Sheet(label.sheet), Scope::Port(label.sheet)],
            LabelKind::Global | LabelKind::Power | LabelKind::Ground => vec![Scope::All],
        }
    }
}

/// A name that is on a bus.
#[derive(Debug)]
pub(crate) struct BusName {
    /// The label, or the block whose pin it is.
    pub(crate) id: Id,
    /// The name as it is written.
    pub(crate) name: String,
    pub(crate) members: Rc<[String]>,
    pub(crate) scopes: Vec<Scope>,
}

/// Lines of a bus that touch, and what is on them.
#[derive(Debug, Default)]
pub(crate) struct Bus {
    /// The lines.
    pub(crate) lines: Vec<Id>,
    /// Its names: labels first, then pins of blocks.
    pub(crate) names: Vec<BusName>,
    /// The wires that end on it, each with the labels that are on it or on
    /// what it touches.
    pub(crate) wires: Vec<(Id, Vec<Id>)>,
}

/// The nets of names, each name once.
struct Members<'a> {
    known: HashMap<&'a str, Option<Rc<[String]>>>,
    room: usize,
}

impl<'a> Members<'a> {
    /// As [`bus_members`]. When too much was asked for, all names stand for
    /// nothing.
    fn of(&mut self, name: &'a str) -> Option<Rc<[String]>> {
        let is_full = self.room == 0;
        let room = &mut self.room;
        let members = (self.known.entry(name)).or_insert_with(|| {
            if is_full {
                return is_bus_name(name).then(|| Rc::from([]));
            }
            let members = bus_members(name)?;
            let letters: usize = members.iter().map(String::len).sum();
            *room = room.saturating_sub(letters);
            Some(Rc::from(members))
        });
        let members = members.clone()?;
        self.room = (self.room).saturating_sub(members.len() * ROOM_OF_NET);
        Some(match self.room {
            0 => Rc::from([]),
            _ => members,
        })
    }
}

/// The buses of a design.
#[derive(Debug, Default)]
pub(crate) struct Buses {
    pub(crate) buses: Vec<Bus>,
    /// Whether there are too many nets on them. Some names then stand for
    /// nothing.
    pub(crate) is_cut: bool,
    /// Labels for several nets that are on no bus.
    pub(crate) strays: Vec<Id>,
    /// Labels for one net that are on a bus.
    pub(crate) singles: Vec<Id>,
}

/// What is on a sheet that matters for its buses.
#[derive(Default)]
struct Page {
    /// The lines that stand for buses.
    lines: Vec<(Id, Wire)>,
    wires: Vec<(Id, Wire)>,
    /// The labels for one net.
    singles: Vec<(Id, Point)>,
    /// Those for several nets, and such pins of blocks.
    names: Vec<(Point, BusName)>,
}

impl Page {
    /// All sheets with a bus, by their IDs, and whether there are too many nets
    /// on them.
    fn all(whole: &Whole) -> (BTreeMap<Id, Page>, bool) {
        let schematic = &*whole.schematic;
        let mut pages: BTreeMap<Id, Page> = BTreeMap::new();
        let mut known = Members {
            known: HashMap::new(),
            room: ROOM_OF_ALL,
        };
        for (id, label) in &schematic.labels {
            let page = pages.entry(label.sheet).or_default();
            match known.of(&label.name) {
                Some(members) => page.names.push((
                    label.at,
                    BusName {
                        id: *id,
                        name: label.name.clone(),
                        members,
                        scopes: Scope::of(label),
                    },
                )),
                None => page.singles.push((*id, label.at)),
            }
        }
        for (id, block) in &schematic.blocks {
            let page = pages.entry(block.sheet).or_default();
            let scopes: Vec<Scope> = (whole.shown_by(*id).into_iter()).map(Scope::Port).collect();
            for pin in &block.pins {
                if let Some(members) = known.of(&pin.name) {
                    let name = BusName {
                        id: *id,
                        name: pin.name.clone(),
                        members,
                        scopes: scopes.clone(),
                    };
                    page.names.push((pin.at, name));
                }
            }
        }
        for (id, line) in &schematic.buses {
            let page = pages.entry(line.sheet).or_default();
            page.lines.push((*id, *line));
        }
        // Without lines there is nothing for the wires to be on.
        pages.retain(|_, page| !page.lines.is_empty() || !page.names.is_empty());
        for (id, wire) in &schematic.wires {
            if let Some(page) = pages.get_mut(&wire.sheet) {
                page.wires.push((*id, *wire));
            }
        }
        (pages, known.room == 0)
    }

    /// Makes buses of the lines, as far as they touch, and gives them their
    /// names. Returns the number of the bus of each line.
    fn buses(&mut self, schematic: &Schematic, found: &mut Buses) -> Vec<usize> {
        // The lines are numbered first, then the names.
        let count = self.lines.len();
        let mut groups = Groups::new(count + self.names.len());
        let lines: Vec<(usize, Wire)> = (self.lines.iter().enumerate())
            .map(|(number, (_, line))| (number, *line))
            .collect();
        let names = self.names.iter().enumerate();
        groups.join_touching(&lines, names.map(|(number, (at, _))| (*at, count + number)));
        let mut numbers: HashMap<usize, usize> = HashMap::new();
        let mut bus_of = Vec::with_capacity(count);
        for (number, (id, _)) in self.lines.iter().enumerate() {
            let bus = *numbers.entry(groups.of(number)).or_insert_with(|| {
                found.buses.push(Bus::default());
                found.buses.len() - 1
            });
            found.buses[bus].lines.push(*id);
            bus_of.push(bus);
        }
        // Names can touch each other without a line.
        let mut alone: BTreeMap<usize, Vec<BusName>> = BTreeMap::new();
        for (number, (_, name)) in self.names.drain(..).enumerate() {
            let group = groups.of(count + number);
            match numbers.get(&group) {
                Some(bus) => found.buses[*bus].names.push(name),
                None => alone.entry(group).or_default().push(name),
            }
        }
        for names in alone.into_values() {
            let is_label = |name: &BusName| schematic.labels.contains_key(&name.id);
            if names.iter().all(is_label) {
                found.strays.extend(names.iter().map(|name| name.id));
            }
            // A port leads to the blocks also without a line.
            if names.len() > 1 || names.iter().any(|name| name.scopes.len() > 1) {
                found.buses.push(Bus {
                    names,
                    ..Bus::default()
                });
            }
        }
        bus_of
    }

    /// Finds the wires that end on each bus, with their labels. `bus_of` is the
    /// number of the bus of each line.
    fn wires(&self, bus_of: &[usize], found: &mut Buses) {
        // The labels of each wire, by what touches.
        let count = self.wires.len();
        let mut groups = Groups::new(count + self.singles.len());
        let wires: Vec<(usize, Wire)> = (self.wires.iter().enumerate())
            .map(|(number, (_, wire))| (number, *wire))
            .collect();
        let singles = self.singles.iter().enumerate();
        let singles = singles.map(|(number, (_, at))| (*at, count + number));
        let lines: Vec<Wire> = self.lines.iter().map(|(_, line)| *line).collect();
        groups.join_beside(&wires, &lines, singles);
        let mut names_of: HashMap<usize, Vec<Id>> = HashMap::new();
        for (number, (id, _)) in self.singles.iter().enumerate() {
            let group = names_of.entry(groups.of(count + number)).or_default();
            group.push(*id);
        }

        let ends = (wires.iter()).flat_map(|(at, wire)| [(wire.from, *at), (wire.to, *at)]);
        let ends = PointIndex::new(ends);
        let labels = PointIndex::new(self.singles.iter().map(|(id, at)| (*at, *id)));
        let mut on_bus: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for ((_, line), bus) in self.lines.iter().zip(bus_of) {
            let on_line = ends.on(line).map(|(_, wire)| wire);
            on_bus.entry(*bus).or_default().extend(on_line);
            let on_line = labels.on(line).map(|(_, label)| label);
            found.singles.extend(on_line);
        }
        for (bus, wires) in on_bus {
            let wires = wires.into_iter().map(|wire| {
                let labels = names_of.get(&groups.of(wire)).cloned();
                (self.wires[wire].0, labels.unwrap_or_default())
            });
            found.buses[bus].wires = wires.collect();
        }
    }
}

impl Buses {
    /// Finds the buses of a design.
    pub(crate) fn of(whole: &Whole) -> Self {
        let (pages, is_cut) = Page::all(whole);
        let mut found = Buses {
            is_cut,
            ..Buses::default()
        };
        for mut page in pages.into_values() {
            let bus_of = page.buses(&whole.schematic, &mut found);
            page.wires(&bus_of, &mut found);
        }
        found.singles.sort_unstable();
        found.singles.dedup();
        found
    }
}

/// Two names of one bus, and the nets that are the same by them.
#[derive(Debug)]
pub(crate) struct SameBus<'a> {
    /// The name beside the first one of the bus.
    pub(crate) other: &'a BusName,
    /// Whether the nets go together by their names.
    pub(crate) is_by_name: bool,
    /// The nets: by the first name, and by the other.
    pub(crate) nets: Vec<(&'a str, &'a str)>,
}

impl Bus {
    /// Which nets are the same by the names of this bus: the first name with
    /// each of the others. They go together by name if all are known, and else
    /// by their place.
    pub(crate) fn pairs(&self) -> Vec<SameBus<'_>> {
        let Some((first, others)) = self.names.split_first() else {
            return Vec::new();
        };
        let known: HashSet<&str> = first.members.iter().map(String::as_str).collect();
        let mut pairs = Vec::new();
        for other in others {
            let members = other.members.iter().map(String::as_str);
            let is_by_name = members.clone().all(|member| known.contains(member));
            let nets = match is_by_name {
                true => members.map(|member| (member, member)).collect(),
                false => (first.members.iter().map(String::as_str))
                    .zip(members)
                    .collect(),
            };
            pairs.push(SameBus {
                other,
                is_by_name,
                nets,
            });
        }
        pairs
    }
}
