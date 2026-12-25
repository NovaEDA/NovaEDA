//! Putting a schematic together whose sheets are in one another.
//!
//! Each sheet is there once, however often it is used, and its labels keep
//! their names. Only labels that are not in the file are named here.

use std::collections::{BTreeMap, HashMap, HashSet};

use nova_core::{Id, Label, LabelKind, Net, Project, Schematic, Whole, nets_of, whole};

use super::page::{NewLabel, Page, Reach};
use super::schematic::{Part, lay_out, supply_kind};
use super::{FLAG, Ids, Notes, Room};

/// What a label is there for that is not in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    /// To join places on one sheet.
    Here,
    /// To join places on several sheets, each of which is used once.
    Across,
    /// To say that a net has a supply.
    Supply,
}

/// Makes the schematic and the symbol library `library` of a project. It fails
/// if there is too little `room` for it.
pub(crate) fn finish_blocks(
    project: &mut Project,
    library: &str,
    parts: Vec<Part>,
    pages: Vec<Page>,
    ids: &mut Ids,
    room: &mut Room,
    notes: &mut Notes,
) -> Result<(), &'static str> {
    let labels = lay_out(project, library, parts, pages, room, notes)?;
    let (links, labels): (Vec<_>, Vec<_>) =
        (labels.into_iter()).partition(|(_, label)| label.reach == Reach::Link);

    let mut seen = HashSet::new();
    for (page, label) in labels {
        let kind = match label.reach {
            Reach::Global if label.kind == LabelKind::Signal => LabelKind::Global,
            Reach::Global => label.kind,
            // Nothing leads to a port of the first sheet.
            Reach::Port if page > 0 => LabelKind::Port,
            _ => LabelKind::Signal,
        };
        if seen.insert((page, label.at, label.name.clone(), kind)) {
            add_label(&mut project.schematic, page, label, kind, ids);
        }
    }

    // Where each name leads: to one sheet, or if there is `None`, to several.
    let mut places: HashMap<String, Option<usize>> = HashMap::new();
    for (page, label) in &links {
        let place = places.entry(label.name.clone()).or_insert(Some(*page));
        *place = place.filter(|known| known == page);
    }
    let mut added: Vec<(Id, Link)> = Vec::new();
    for (page, label) in links {
        let link = match (label.kind, places[&label.name]) {
            (LabelKind::Power | LabelKind::Ground, _) => Link::Supply,
            (_, None) => Link::Across,
            (_, Some(_)) => Link::Here,
        };
        let kind = match link {
            Link::Across => LabelKind::Global,
            Link::Here | Link::Supply => LabelKind::Signal,
        };
        let id = add_label(&mut project.schematic, page, label, kind, ids);
        added.push((id, link));
    }
    if !added.is_empty() {
        name_links(project, &added, room, notes)?;
    }
    Ok(())
}

fn add_label(
    schematic: &mut Schematic,
    page: usize,
    label: NewLabel,
    kind: LabelKind,
    ids: &mut Ids,
) -> Id {
    let id = ids.take(None);
    let label = Label {
        sheet: schematic.sheets[page].id,
        name: label.name,
        kind,
        at: label.at,
    };
    schematic.labels.insert(id, label);
    id
}

/// The nets that the labels of a design are on.
struct Found<'a> {
    whole: &'a Whole<'a>,
    /// The number of the net of each label of the whole design.
    net_of: HashMap<Id, usize>,
    /// The numbers of the uses of each sheet.
    uses: HashMap<Id, Vec<usize>>,
}

impl<'a> Found<'a> {
    fn new(whole: &'a Whole<'a>, nets: &[Net]) -> Self {
        let labels = nets.iter().enumerate();
        let mut uses: HashMap<Id, Vec<usize>> = HashMap::new();
        for (number, place) in whole.places.iter().enumerate() {
            uses.entry(place.sheet).or_default().push(number);
        }
        Found {
            whole,
            net_of: labels
                .flat_map(|(number, net)| net.labels.iter().map(move |id| (*id, number)))
                .collect(),
            uses,
        }
    }

    /// The net of a label for each use of its sheet.
    fn nets(&self, id: Id, label: &Label, room: &mut Room) -> Result<Vec<usize>, &'static str> {
        let uses = self.uses.get(&label.sheet).map_or(&[][..], Vec::as_slice);
        room.take(uses.len(), size_of::<usize>())?;
        let nets = uses.iter().filter_map(|number| {
            let path = &self.whole.places[*number].path;
            self.net_of.get(&nova_core::id_in(path, id)).copied()
        });
        Ok(nets.collect())
    }
}

/// How good a name is for a net, the least first: those for all sheets, then
/// signals, then ports. Then by the number of blocks it is in.
type Rank<'a> = (u8, usize, usize, &'a str);

fn rank(kind: LabelKind) -> u8 {
    match kind {
        LabelKind::Global | LabelKind::Power | LabelKind::Ground => 0,
        LabelKind::Signal => 1,
        LabelKind::Port => 2,
    }
}

/// Gives the labels that are not in the file the name that their net has
/// without them, so that nothing is joined or parted by it.
fn name_links(
    project: &mut Project,
    links: &[(Id, Link)],
    room: &mut Room,
    notes: &mut Notes,
) -> Result<(), &'static str> {
    let whole = whole(&project.schematic);
    if whole.is_cut {
        return Err("the design is too large, as it uses the same sheets too often");
    }
    let nets = nets_of(&whole, &project.libraries);
    let found = Found::new(&whole, &nets);
    let added: HashSet<Id> = links.iter().map(|(id, _)| *id).collect();
    let labels = &project.schematic.labels;

    let known = Known::new(&found, labels, &added, links, room)?;
    let mut names: HashMap<Id, Option<(String, LabelKind)>> = HashMap::new();
    for (id, link) in links {
        let label = &labels[id];
        let on = found.nets(*id, label, room)?;
        let first = on.first().copied();
        // A name for all sheets must not be that of another net.
        let is_free = |name: &String| {
            let net = known.global.get(name.as_str()).copied();
            net.is_none() || net == first
        };
        let full_name = first.and_then(|net| known.full_name(net, &whole));
        let full_name = full_name.filter(is_free);
        let new = match link {
            Link::Here => known.here.get(&(label.sheet, on)).map(|(kind, name)| {
                let kind = match kind {
                    0 => LabelKind::Global,
                    _ => LabelKind::Signal,
                };
                (name.to_string(), kind)
            }),
            Link::Across => full_name.map(|name| (name, LabelKind::Global)),
            Link::Supply if on.iter().any(|net| Some(*net) != first) => {
                notes.left_out(FLAG);
                names.insert(*id, None);
                continue;
            }
            Link::Supply => {
                let own = first.and_then(|net| known.across.get(&net));
                let name = full_name.or(own.map(|name| name.to_string()));
                let name = name.unwrap_or_else(|| label.name.clone());
                let kind = supply_kind(&name);
                Some((name, kind))
            }
        };
        if let Some((name, kind)) = new {
            room.take(1, name.len())?;
            names.insert(*id, Some((name, kind)));
        }
    }
    rename(&mut project.schematic.labels, links, &added, names);
    Ok(())
}

/// The names that nets have without the labels that are not in the file.
struct Known<'a> {
    /// The best label on each sheet that is on these nets.
    here: HashMap<(Id, Vec<usize>), (u8, &'a str)>,
    /// The best label of each net.
    best: HashMap<usize, Rank<'a>>,
    /// The net of each name for all sheets.
    global: HashMap<&'a str, usize>,
    /// The first name of nets whose only names are of links.
    across: BTreeMap<usize, &'a str>,
}

impl<'a> Known<'a> {
    fn new(
        found: &Found,
        labels: &'a BTreeMap<Id, Label>,
        added: &HashSet<Id>,
        links: &[(Id, Link)],
        room: &mut Room,
    ) -> Result<Self, &'static str> {
        let mut names = Known {
            here: HashMap::new(),
            best: HashMap::new(),
            global: HashMap::new(),
            across: BTreeMap::new(),
        };
        for (id, label) in labels.iter().filter(|(id, _)| !added.contains(id)) {
            let on = found.nets(*id, label, room)?;
            let kind = rank(label.kind);
            for (net, number) in on.iter().zip(&found.uses[&label.sheet]) {
                let own = match kind {
                    0 => (kind, 0, 0, label.name.as_str()),
                    _ => {
                        let depth = found.whole.places[*number].path.len();
                        (kind, depth, *number, label.name.as_str())
                    }
                };
                let known = names.best.entry(*net).or_insert(own);
                *known = own.min(*known);
                if kind == 0 {
                    names.global.insert(&label.name, *net);
                }
            }
            let own = (kind, label.name.as_str());
            let known = names.here.entry((label.sheet, on)).or_insert(own);
            *known = own.min(*known);
        }
        for (id, _) in links.iter().filter(|(_, link)| *link == Link::Across) {
            let label = &labels[id];
            for net in found.nets(*id, label, room)? {
                let known = names.across.entry(net).or_insert(&label.name);
                *known = (*known).min(&label.name);
            }
        }
        Ok(names)
    }

    /// The name of a net in the whole design.
    fn full_name(&self, net: usize, whole: &Whole) -> Option<String> {
        let &(kind, _, number, name) = self.best.get(&net)?;
        let sheet = whole.schematic.sheets.get(number)?;
        Some(match kind {
            0 => name.to_string(),
            _ if number == 0 => name.to_string(),
            _ => format!("{}/{name}", sheet.title()),
        })
    }
}

/// Gives the labels of links their names, and removes those without one and
/// those that say the same as another at their place.
fn rename(
    labels: &mut BTreeMap<Id, Label>,
    links: &[(Id, Link)],
    added: &HashSet<Id>,
    mut names: HashMap<Id, Option<(String, LabelKind)>>,
) {
    let saying = |label: &Label| {
        let is_global = rank(label.kind) == 0;
        (label.sheet, label.at, label.name.clone(), is_global)
    };
    let kept = labels.iter().filter(|(id, _)| !added.contains(id));
    let mut seen: HashSet<_> = kept.map(|(_, label)| saying(label)).collect();
    for (id, link) in links {
        match names.remove(id) {
            Some(None) => {
                labels.remove(id);
                continue;
            }
            Some(Some((name, kind))) => {
                if let Some(label) = labels.get_mut(id) {
                    (label.name, label.kind) = (name, kind);
                }
            }
            None => {}
        }
        // One that says that there is a supply does so also beside others.
        if !seen.insert(saying(&labels[id])) && *link != Link::Supply {
            labels.remove(id);
        }
    }
}
