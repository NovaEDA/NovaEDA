//! Putting a Nova schematic and its symbols together.

use std::collections::{BTreeMap, HashMap, HashSet};

use nova_core::{
    Build, Entry, FIRST_SHEET, Fields, Group, Id, Label, LabelKind, PlacedSymbol, Point, Project,
    Schematic, Shape, Sheet, SymbolInfo, SymbolLibrary, nets,
};

use super::page::{NewLabel, Page, Place, Reach, Unit};
use super::{Ids, Notes, Room, point, unused};
use crate::import::curves::Spot;

/// A part of the schematic. Its units are on the pages.
#[derive(Debug)]
pub(crate) struct Part {
    pub(crate) id: Id,
    /// The group its symbol goes to, such as the name of its library.
    pub(crate) group: String,
    /// What is known about its symbol, without the drawing. `None` if the
    /// file does not have the symbol.
    pub(crate) info: Option<SymbolInfo>,
    pub(crate) reference: String,
    pub(crate) value: String,
    pub(crate) footprint: Option<String>,
    /// What is said about it, but not about others with that symbol.
    pub(crate) fields: Fields,
    /// What it is called where other blocks lead to it, with their IDs.
    pub(crate) copies: Vec<(Vec<Id>, String)>,
    /// Whether it is fitted, and what is different in variants.
    pub(crate) build: Build,
}

/// A position in the drawing of a symbol of another program, in millimeters
/// and with `y` growing upward.
pub(crate) fn upward_point((x, y): Spot) -> Point {
    point((x, -y))
}

/// What a supply name is drawn as.
pub(crate) fn supply_kind(name: &str) -> LabelKind {
    let name = name.to_ascii_uppercase();
    let ground = ["GND", "VSS", "EARTH", "GROUND"];
    let is_ground = ground.iter().any(|word| name.contains(word)) || name == "0V";
    if is_ground {
        LabelKind::Ground
    } else {
        LabelKind::Power
    }
}

/// The name of a net and how far it reaches.
pub(crate) type NetName = (String, Reach);

/// A schematic as it was read.
pub(crate) struct Drawn {
    pub(crate) parts: Vec<Part>,
    /// What is on each sheet, the first one first.
    pub(crate) pages: Vec<Page>,
    /// Pairs of names that are one net although no label shows it.
    pub(crate) same_nets: Vec<[NetName; 2]>,
}

/// Makes the schematic and the symbol library `library` of a project. It fails
/// if there is too little `room` for the names of the nets.
pub(crate) fn finish_schematic(
    project: &mut Project,
    library: &str,
    drawn: Drawn,
    ids: &mut Ids,
    room: &mut Room,
    notes: &mut Notes,
) -> Result<(), &'static str> {
    let Drawn {
        parts,
        pages,
        mut same_nets,
    } = drawn;
    let labels = lay_out(project, library, parts, pages, room, notes)?;
    let mut schematic = std::mem::take(&mut project.schematic);

    // A name of one sheet is not the global net of that name.
    let global: HashSet<String> = (labels.iter())
        .filter(|(_, label)| label.reach == Reach::Global)
        .map(|(_, label)| label.name.clone())
        .collect();
    let set_apart = |name: &mut String, reach: Reach| {
        if reach != Reach::Global && global.contains(name) {
            name.insert(0, '/');
        }
    };
    let mut reaches: HashMap<String, Reach> = HashMap::new();
    let mut seen = HashSet::new();
    for (page, mut label) in labels {
        set_apart(&mut label.name, label.reach);
        let reach = reaches.entry(label.name.clone()).or_insert(label.reach);
        *reach = (*reach).max(label.reach);
        if seen.insert((page, label.at, label.name.clone())) {
            let new = Label {
                sheet: schematic.sheets[page].id,
                name: label.name,
                // Until the names are settled, all are for every sheet.
                kind: match label.kind {
                    LabelKind::Signal => LabelKind::Global,
                    kind => kind,
                },
                at: label.at,
            };
            schematic.labels.insert(ids.take(None), new);
        }
    }
    for (name, reach) in same_nets.iter_mut().flatten() {
        set_apart(name, *reach);
        // One of the two gives its name to the other.
        if let Some(reach) = reaches.get_mut(name.as_str())
            && *reach != Reach::Global
        {
            *reach = Reach::Link;
        }
    }

    project.schematic = schematic;
    settle_names(project, &reaches, &same_nets, room)?;
    narrow_names(&mut project.schematic, &global);
    Ok(())
}

/// Puts everything but the labels on the sheets of the project, and the symbols
/// into a library. Returns the labels with the numbers of their sheets.
pub(super) fn lay_out(
    project: &mut Project,
    library: &str,
    parts: Vec<Part>,
    mut pages: Vec<Page>,
    room: &mut Room,
    notes: &mut Notes,
) -> Result<Vec<(usize, NewLabel)>, &'static str> {
    let pin_names = pin_names(&parts);
    gather_units(&parts, &pin_names, &mut pages, room, notes)?;
    let mut files = HashSet::new();
    let sheets: Vec<Sheet> = (pages.iter_mut().skip(1))
        .map(|page| {
            let file = Sheet::free_file(&page.name, |file| !files.insert(file.to_lowercase()));
            Sheet::new(std::mem::take(&mut page.name), file)
        })
        .collect();
    let mut schematic = Schematic::default();
    if let (Some(first), Some(page)) = (schematic.sheets.first_mut(), pages.first_mut()) {
        first.name = std::mem::take(&mut page.name);
    }
    schematic.sheets.extend(sheets);

    // The labels, and the units of each part with the number of its sheet.
    let mut labels: Vec<(usize, NewLabel)> = Vec::new();
    let mut units: Vec<Vec<(Vec<Shape>, Place)>> = parts.iter().map(|_| Vec::new()).collect();
    let mut homes = vec![0; parts.len()];
    for (number, page) in pages.into_iter().enumerate() {
        for unit in page.units {
            homes[unit.part] = number;
            units[unit.part].push((unit.shapes, unit.place));
        }
        labels.extend(page.labels.into_iter().map(|label| (number, label)));
        let blocks = page.blocks.into_iter().map(|(id, shown, mut block)| {
            block.file.clone_from(&schematic.sheets[shown].file);
            (id, block)
        });
        let drawing = Schematic {
            blocks: blocks.collect(),
            wires: page.wires.into_iter().collect(),
            buses: page.buses.into_iter().collect(),
            no_connects: page.no_connects.into_iter().collect(),
            sketches: page.sketches.into_iter().collect(),
            ..Schematic::default()
        };
        schematic.add_page(schematic.sheets[number].id, drawing);
    }

    let mut symbols = Symbols::default();
    for (index, (part, units)) in parts.into_iter().zip(units).enumerate() {
        let Some(&(_, first)) = units.first() else {
            continue;
        };
        let (mut shapes, place): (Vec<Shape>, _) = if units.len() == 1 {
            (
                units.into_iter().flat_map(|(shapes, _)| shapes).collect(),
                first,
            )
        } else {
            let put = |(shapes, place): (Vec<Shape>, Place)| {
                let shape = move |shape| place.shape(&shape, first.at);
                shapes.into_iter().map(shape)
            };
            let place = Place {
                at: first.at,
                turn: 0,
                flip: false,
            };
            (units.into_iter().flat_map(put).collect(), place)
        };
        // Nets are named after the parts on them, one for each pin at most.
        let pins = shapes.iter().filter(|shape| matches!(shape, Shape::Pin(_)));
        room.take(pins.count(), part.reference.len())?;
        let more = keep_first_pins(&mut shapes, &pin_names[index], &place);
        labels.extend(more.into_iter().map(|label| (homes[index], label)));
        let lib = part.info.map(|info| {
            let name = symbols.add(&part.group, SymbolInfo { shapes, ..info });
            format!("{library}/{name}")
        });
        for (blocks, reference) in part.copies {
            if let Some((first, rest)) = blocks.split_first()
                && let Some(block) = schematic.blocks.get_mut(first)
            {
                let path = rest.iter().copied().chain([part.id]).collect();
                block.references.insert(path, reference);
            }
        }
        let symbol = PlacedSymbol {
            sheet: schematic.sheets[homes[index]].id,
            lib,
            unit: None,
            reference: part.reference,
            value: part.value,
            footprint: part.footprint,
            fields: part.fields,
            at: place.at,
            turn: place.turn,
            flip: place.flip,
            build: part.build,
            spice: Default::default(),
        };
        schematic.symbols.insert(part.id, symbol);
    }
    project.schematic = schematic;
    if !symbols.groups.is_empty() {
        project.libraries.symbols.push(symbols.finish(library));
    }
    Ok(labels)
}

/// What the pins of each part are called by labels: its reference, or if
/// another part has that too, one with a number.
fn pin_names(parts: &[Part]) -> Vec<String> {
    let mut names = HashSet::new();
    let references = parts.iter().map(|part| part.reference.as_str());
    references.map(|name| unused(&mut names, name)).collect()
}

/// A label that is put on a pin, only to join it to where the pin is too.
fn pin_label(name: &str, number: &str, at: Point) -> NewLabel {
    NewLabel {
        name: format!("{name}.{number}"),
        kind: LabelKind::Signal,
        at,
        reach: Reach::Link,
    }
}

/// Moves the units of parts that are on several sheets to the sheet of the
/// first one, as a Nova symbol is on one sheet. Labels join their pins to where
/// they were.
fn gather_units(
    parts: &[Part],
    pin_names: &[String],
    pages: &mut [Page],
    room: &mut Room,
    notes: &mut Notes,
) -> Result<(), &'static str> {
    let mut homes: HashMap<usize, usize> = HashMap::new();
    let mut moved: BTreeMap<usize, Page> = BTreeMap::new();
    for (number, page) in pages.iter_mut().enumerate() {
        let is_away = |unit: &mut Unit| *homes.entry(unit.part).or_insert(number) != number;
        let away: Vec<Unit> = page.units.extract_if(.., is_away).collect();
        for unit in away {
            let name = &pin_names[unit.part];
            let mut labels = Vec::new();
            for shape in &unit.shapes {
                if let Shape::Pin(pin) = shape {
                    room.take(2, size_of::<NewLabel>() + name.len() + pin.number.len())?;
                    labels.push(pin_label(name, &pin.number, unit.place.point(pin.at)));
                }
            }
            page.labels.extend(labels.iter().cloned());
            let reference = &parts[unit.part].reference;
            notes.say(format!(
                "the units of {reference} are on several sheets; they are together on one sheet \
                 now, and labels lead to where they were"
            ));
            let home = homes[&unit.part];
            moved.entry(home).or_default().add_beside(Page {
                units: vec![unit],
                labels,
                ..Page::default()
            });
        }
    }
    for (home, units) in moved {
        pages[home].add_below(units);
    }
    Ok(())
}

/// Leaves only the first pin of each number. Pins of one number are one pin,
/// so where the others are, a label joins them to it. Returns the labels.
fn keep_first_pins(shapes: &mut Vec<Shape>, name: &str, place: &Place) -> Vec<NewLabel> {
    let mut labels = Vec::new();
    let mut first: HashMap<String, Point> = HashMap::new();
    shapes.retain(|shape| {
        let Shape::Pin(pin) = shape else {
            return true;
        };
        let Some(&at) = first.get(&pin.number) else {
            first.insert(pin.number.clone(), pin.at);
            return true;
        };
        if at != pin.at {
            let label = |at| pin_label(name, &pin.number, place.point(at));
            labels.extend([label(at), label(pin.at)]);
        }
        false
    });
    labels
}

/// The symbols that are used, each once.
#[derive(Debug, Default)]
struct Symbols {
    groups: Vec<(String, Vec<SymbolInfo>)>,
    /// Where the symbols that were given a name are, by group and that name.
    known: HashMap<(String, String), Vec<usize>>,
    names: HashMap<String, HashSet<String>>,
}

impl Symbols {
    /// Adds a symbol, unless the same is there. Returns its path. A different
    /// one of the same name gets a number.
    fn add(&mut self, group: &str, mut info: SymbolInfo) -> String {
        let group = match group.replace('/', "_") {
            name if name.is_empty() => "symbols".to_string(),
            name => name,
        };
        info.name = info.name.replace('/', "_");
        if !self.groups.iter().any(|(name, _)| *name == group) {
            self.groups.push((group.clone(), Vec::new()));
        }
        let Some((_, members)) = self.groups.iter_mut().find(|(name, _)| *name == group) else {
            return String::new();
        };
        let known = (self.known)
            .entry((group.clone(), info.name.clone()))
            .or_default();
        for &index in known.iter() {
            let member = &members[index];
            let wanted = std::mem::replace(&mut info.name, member.name.clone());
            if *member == info {
                return format!("{group}/{}", member.name);
            }
            info.name = wanted;
        }
        info.name = unused(self.names.entry(group.clone()).or_default(), &info.name);
        let path = format!("{group}/{}", info.name);
        known.push(members.len());
        members.push(info);
        path
    }

    fn finish(self, name: &str) -> SymbolLibrary {
        let entries = (self.groups.into_iter())
            .map(|(name, members)| {
                let info = SymbolInfo {
                    name,
                    ..SymbolInfo::default()
                };
                let entries = members.into_iter().map(Entry::Symbol).collect();
                Entry::Group(Group { info, entries })
            })
            .collect();
        SymbolLibrary {
            name: name.to_string(),
            entries,
        }
    }
}

/// Gives nets that are linked over sheets one name.
///
/// All labels of a net that only link get the name of the net's best label.
/// As that is on the net too, and every other label keeps its name, nothing
/// is joined or parted by this.
fn settle_names(
    project: &mut Project,
    reaches: &HashMap<String, Reach>,
    same_nets: &[[NetName; 2]],
    room: &mut Room,
) -> Result<(), &'static str> {
    let found = nets(project);
    // Names that are one net, as a forest.
    let mut numbers: HashMap<&str, usize> = HashMap::new();
    let mut names: Vec<&str> = Vec::new();
    let mut parents: Vec<usize> = Vec::new();
    let labels = &project.schematic.labels;
    let mut add = |name| {
        *numbers.entry(name).or_insert_with(|| {
            names.push(name);
            parents.push(parents.len());
            parents.len() - 1
        })
    };
    let mut pairs = Vec::new();
    for net in &found {
        let mut own = net.labels.iter().map(|id| add(labels[id].name.as_str()));
        if let Some(first) = own.next() {
            pairs.extend(own.map(|other| (first, other)));
        }
    }
    for [(a, _), (b, _)] in same_nets {
        pairs.push((add(a), add(b)));
    }
    fn root(parents: &mut [usize], mut item: usize) -> usize {
        while parents[item] != item {
            parents[item] = parents[parents[item]];
            item = parents[item];
        }
        item
    }
    for (a, b) in pairs {
        let (a, b) = (root(&mut parents, a), root(&mut parents, b));
        parents[b] = a;
    }

    // The best name of each net that some label has.
    let rank = |name: &str| {
        let reach = reaches.get(name).copied();
        reach.map(|reach| (reach, name.matches('/').count()))
    };
    let mut best: HashMap<usize, usize> = HashMap::new();
    for item in 0..names.len() {
        let Some(own) = rank(names[item]) else {
            continue;
        };
        let best = best.entry(root(&mut parents, item)).or_insert(item);
        if Some((own, names[item])) < rank(names[*best]).map(|rank| (rank, names[*best])) {
            *best = item;
        }
    }
    let mut renamed: HashMap<String, String> = HashMap::new();
    for item in 0..names.len() {
        if reaches.get(names[item]) == Some(&Reach::Link)
            && let Some(&best) = best.get(&root(&mut parents, item))
            && best != item
        {
            room.take(1, names[best].len())?;
            renamed.insert(names[item].to_string(), names[best].to_string());
        }
    }
    for label in project.schematic.labels.values() {
        room.take(1, renamed.get(&label.name).map_or(0, String::len))?;
    }
    let mut seen = HashSet::new();
    project.schematic.labels.retain(|_, label| {
        if let Some(name) = renamed.get(&label.name) {
            label.name.clone_from(name);
            if matches!(label.kind, LabelKind::Power | LabelKind::Ground) {
                label.kind = supply_kind(name);
            }
        }
        seen.insert((label.sheet, label.at, label.name.clone()))
    });
    Ok(())
}

/// Makes names that are on one sheet only names of that sheet. In front of
/// them is not the name of the sheet then. `global` stay for all sheets.
fn narrow_names(schematic: &mut Schematic, global: &HashSet<String>) {
    // The sheet of each name, or `None` if it has to be for all of them.
    let mut places: HashMap<&str, Option<Id>> = HashMap::new();
    for label in schematic.labels.values() {
        let is_free = label.kind == LabelKind::Global && !global.contains(&label.name);
        let own = is_free.then_some(label.sheet);
        let place = places.entry(&label.name).or_insert(own);
        if *place != own {
            *place = None;
        }
    }
    let mut taken: HashSet<(Id, String)> = (schematic.labels.values())
        .map(|label| (label.sheet, label.name.clone()))
        .collect();
    let mut narrow: HashMap<String, String> = HashMap::new();
    for (name, place) in places {
        let Some(sheet) = place else {
            continue;
        };
        let title = schematic
            .sheet(sheet)
            .filter(|sheet| sheet.id != FIRST_SHEET);
        let short = title.and_then(|sheet| name.strip_prefix(&sheet.name)?.strip_prefix('/'));
        let short =
            short.filter(|short| !short.is_empty() && taken.insert((sheet, short.to_string())));
        narrow.insert(name.to_string(), short.unwrap_or(name).to_string());
    }
    for label in schematic.labels.values_mut() {
        if let Some(short) = narrow.get(&label.name) {
            label.name.clone_from(short);
            label.kind = LabelKind::Signal;
        }
    }
}
