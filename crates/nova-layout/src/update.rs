//! Bringing the board up to date with the schematic.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use nova_core::reference::natural_cmp;
use nova_core::{
    Area, Board, Bundle, Caption, Command, Footprint, Id, NetClass, Object, Part, PlacedSymbol,
    Point, Project, SymbolInfo, Text, Whole, nets_of, snap, whole,
};

use crate::{Place, Step, area_of, footprint_marks};

const MM: i64 = 1_000_000;

/// The space between the board and new parts.
pub(crate) const BESIDE: i64 = 5 * MM;

/// The space between new parts.
const APART: i64 = MM;

/// New parts are put on this grid.
pub(crate) const GRID: i64 = 500_000;

/// How high the letters of a new reference are.
const LETTERS: i64 = MM;

/// How nets are named that nobody gave a name, here and in other programs.
const AUTOMATIC: [&str; 4] = ["N_", "N$", "Net-(", "unconnected-("];

/// What bringing the board up to date does and what it does not.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UpdateOptions {
    /// Takes parts away whose symbol is not on the schematic any more. Those
    /// that never had one stay.
    pub removes: bool,
    /// Leaves the footprints of parts that are on the board as they are.
    pub keeps_footprints: bool,
}

/// Something that is not on the board as the schematic says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// The part that it is about, if that is on the board.
    pub part: Option<Id>,
    /// What is to be done, such as `Add R1 (R_0603)`.
    pub what: String,
}

/// What is to be done so that the board fits the schematic.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BoardUpdate {
    /// Everything that changes.
    pub changes: Vec<Change>,
    /// What does not go and why, such as `R1: it has no footprint`.
    pub problems: Vec<String>,
    /// The parts that are new.
    pub added: Vec<Id>,
    /// What does it, unless there is nothing to do.
    pub step: Option<Step>,
}

/// Finds out what the board lacks of the schematic: parts, references,
/// footprints and nets.
///
/// New parts are put beside the board. The others stay where they are. A net
/// without a label keeps the name that it has on the board, and if a net has
/// another name now, the tracks, vias and zones on it go along. A sheet that
/// blocks show has its parts once for each of them.
///
/// # Examples
///
/// ```
/// use nova_core::Project;
/// use nova_layout::{UpdateOptions, update_board};
///
/// let update = update_board(&Project::default(), UpdateOptions::default());
/// assert!(update.step.is_none());
/// ```
pub fn update_board(project: &Project, options: UpdateOptions) -> BoardUpdate {
    let mut update = BoardUpdate::default();
    let parts = &project.board.parts;
    let whole = whole(&project.schematic);
    let pairs = Pairs::new(project, &whole);
    let mut changed: BTreeMap<Id, Part> = parts.clone();
    let mut new = Vec::new();
    for (id, symbol) in &pairs.symbols {
        let named = &symbol.reference;
        let wanted = pairs.footprint_of(symbol);
        let known = wanted.filter(|name| project.libraries.footprint(name).is_some());
        if let (Some(name), None) = (wanted, known) {
            let problem = format!("{named}: no footprint {name:?} in the libraries");
            update.problems.push(problem);
        }
        if let Some(part) = pairs.part_of.get(id) {
            let known = known.filter(|_| !options.keeps_footprints);
            if let Some(now) = changed.get_mut(part) {
                let changes = refresh(now, *id, symbol, known);
                let of_part = |what| Change {
                    part: Some(*part),
                    what,
                };
                update.changes.extend(changes.into_iter().map(of_part));
            }
        } else if let Some(name) = known {
            update.changes.push(Change {
                part: None,
                what: format!("Add {named} ({name})"),
            });
            let part = Part {
                symbol: Some(*id),
                footprint: Some(name.to_string()),
                reference: named.clone(),
                ..Part::default()
            };
            new.push((Id::new_v4(), part));
        } else if wanted.is_none() {
            update
                .problems
                .push(format!("{named}: it has no footprint"));
        }
    }
    if options.removes {
        let symbols = &whole.schematic.symbols;
        changed.retain(|id, part| {
            let is_gone = part.symbol.is_some_and(|id| !symbols.contains_key(&id));
            if is_gone {
                update.changes.push(Change {
                    part: Some(*id),
                    what: format!("Remove {}", part.reference),
                });
            }
            !is_gone
        });
    }

    let wiring = Wiring::new(project, &whole, &pairs);
    wiring.connect(&pairs, &mut changed, &mut new, &mut update.changes);
    let renamed = wiring.renamed(project, &pairs);
    // Parts that are only on the board have pads on these nets too.
    let paired: HashSet<&Id> = pairs.part_of.values().collect();
    for (_, part) in changed.iter_mut().filter(|(id, _)| !paired.contains(id)) {
        for net in part.nets.values_mut() {
            if let Some(after) = renamed.get(net) {
                net.clone_from(after);
            }
        }
    }
    place_beside(project, &mut new);

    let mut commands = Vec::new();
    for (id, part) in parts {
        match changed.remove(id) {
            None => commands.push(Command::Remove(*id)),
            Some(now) if now != *part => {
                commands.push(Command::Replace(*id, Object::Part(now)));
            }
            Some(_) => {}
        }
    }
    let gone: BTreeSet<Id> = commands.iter().filter_map(removed).collect();
    let board = &project.board;
    let groups = Bundle::left_by(&board.groups, &gone, |id| board.has(id), Object::BoardGroup);
    commands.extend(groups);
    commands.extend(rename(&project.board, &renamed, &mut update.changes));
    update.added = new.iter().map(|(id, _)| *id).collect();
    let added = new.into_iter();
    commands.extend(added.map(|(id, part)| Command::Add(id, Object::Part(part))));
    update.step = (!commands.is_empty()).then(|| Step {
        name: "Update the board".to_string(),
        commands,
    });
    update
}

/// What a command takes away.
fn removed(command: &Command) -> Option<Id> {
    match command {
        Command::Remove(id) => Some(*id),
        _ => None,
    }
}

/// Gives a part what its symbol says, but for its nets. Returns what changes.
fn refresh(part: &mut Part, id: Id, symbol: &PlacedSymbol, footprint: Option<&str>) -> Vec<String> {
    let mut changes = Vec::new();
    if part.symbol != Some(id) {
        part.symbol = Some(id);
        changes.push(format!("Join {} with its symbol", part.reference));
    }
    let named = &symbol.reference;
    if part.reference != *named {
        changes.push(format!("Rename {} to {named}", part.reference));
        part.reference.clone_from(named);
    }
    if let Some(name) = footprint
        && part.footprint.as_deref() != Some(name)
    {
        changes.push(match &part.footprint {
            Some(before) => format!("Change the footprint of {named} from {before} to {name}"),
            None => format!("Give {named} the footprint {name}"),
        });
        part.footprint = Some(name.to_string());
    }
    changes
}

/// The symbols and the parts that stand for them.
pub(crate) struct Pairs<'p> {
    /// The symbols in the order of their references.
    symbols: Vec<(Id, &'p PlacedSymbol)>,
    /// The part of each symbol that has one.
    pub(crate) part_of: HashMap<Id, Id>,
    /// What the libraries say about the symbols.
    known: HashMap<&'p str, Option<SymbolInfo>>,
}

impl<'p> Pairs<'p> {
    pub(crate) fn new(project: &'p Project, whole: &'p Whole) -> Self {
        let schematic = &whole.schematic;
        let mut symbols: Vec<_> = (schematic.symbols.iter())
            .map(|(id, symbol)| (*id, symbol))
            .collect();
        symbols.sort_by(|(_, a), (_, b)| natural_cmp(&a.reference, &b.reference));
        let mut part_of = HashMap::new();
        let mut loose: HashMap<&str, Id> = HashMap::new();
        // Those whose symbol is gone, which can have been made anew.
        let mut left: HashMap<&str, Id> = HashMap::new();
        for (id, part) in &project.board.parts {
            match part.symbol {
                Some(symbol) if schematic.symbols.contains_key(&symbol) => {
                    part_of.entry(symbol).or_insert(*id);
                }
                Some(_) => {
                    left.entry(&part.reference).or_insert(*id);
                }
                None => {
                    loose.entry(&part.reference).or_insert(*id);
                }
            }
        }
        for (id, symbol) in &symbols {
            if !part_of.contains_key(id)
                && let Some(part) = (loose.remove(symbol.reference.as_str()))
                    .or_else(|| left.remove(symbol.reference.as_str()))
            {
                part_of.insert(*id, part);
            }
        }
        let mut known = HashMap::new();
        for lib in symbols
            .iter()
            .filter_map(|(_, symbol)| symbol.lib.as_deref())
        {
            known
                .entry(lib)
                .or_insert_with(|| project.libraries.symbol(lib));
        }
        Pairs {
            symbols,
            part_of,
            known,
        }
    }

    fn info(&self, symbol: &PlacedSymbol) -> Option<&SymbolInfo> {
        self.known.get(symbol.lib.as_deref()?)?.as_ref()
    }

    /// The footprint that a symbol is to have on the board.
    fn footprint_of<'s>(&'s self, symbol: &'s PlacedSymbol) -> Option<&'s str> {
        let own = symbol.footprint.as_deref();
        own.or_else(|| self.info(symbol)?.footprint.as_deref())
    }
}

/// The nets that the schematic wants on the board.
pub(crate) struct Wiring {
    /// The net of each pin that is on one, by the symbol and the number.
    nets: HashMap<Id, BTreeMap<String, String>>,
}

impl Wiring {
    pub(crate) fn new(project: &Project, whole: &Whole, pairs: &Pairs) -> Self {
        let parts = &project.board.parts;
        let before = |symbol: Id, number: &str| {
            let part = &parts[pairs.part_of.get(&symbol)?];
            part.nets.get(number).map(String::as_str)
        };
        // A pin that nothing touches is on no net.
        let mut wanted = nets_of(whole, &project.libraries);
        wanted.retain(|net| net.pins.len() > 1 || !(net.pins.is_empty() || net.labels.is_empty()));

        let mut taken: HashSet<&str> = (wanted.iter())
            .filter(|net| !net.labels.is_empty())
            .map(|net| net.name.as_str())
            .collect();
        // Those without a label keep the name that most of their pads have.
        let mut offers = Vec::new();
        for (number, net) in wanted.iter().enumerate() {
            if !net.labels.is_empty() {
                continue;
            }
            let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
            let names = net.pins.iter();
            for name in names.filter_map(|pin| before(pin.symbol, &pin.number)) {
                if is_automatic(name) {
                    *counts.entry(name).or_default() += 1;
                }
            }
            let counts = counts.into_iter();
            offers.extend(counts.map(|(name, count)| (Reverse(count), number, name)));
        }
        offers.sort_unstable();
        let mut names: HashMap<usize, String> = HashMap::new();
        for (_, number, name) in offers {
            if !names.contains_key(&number) && taken.insert(name) {
                names.insert(number, name.to_string());
            }
        }
        let mut taken: HashSet<String> = taken.into_iter().map(str::to_string).collect();

        let mut nets: HashMap<Id, BTreeMap<String, String>> = HashMap::new();
        for (number, net) in wanted.iter().enumerate() {
            let name = names.remove(&number).unwrap_or_else(|| {
                let mut name = net.name.clone();
                let mut more = 1;
                while net.labels.is_empty() && !taken.insert(name.clone()) {
                    more += 1;
                    name = format!("{}_{more}", net.name);
                }
                name
            });
            for pin in &net.pins {
                let of_symbol = nets.entry(pin.symbol).or_default();
                let place = of_symbol.entry(pin.number.clone());
                place.or_insert_with(|| name.clone());
            }
        }
        Wiring { nets }
    }

    /// The names of all nets that a pin is on.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.nets
            .values()
            .flat_map(BTreeMap::values)
            .map(String::as_str)
    }

    /// The nets of the pins of a symbol, by their numbers. Without its pins,
    /// nothing is known about them.
    pub(crate) fn nets_of(&self, pairs: &Pairs, symbol: Id) -> Option<BTreeMap<String, String>> {
        let (_, placed) = pairs.symbols.iter().find(|(id, _)| *id == symbol)?;
        pairs.info(placed)?;
        Some(self.nets.get(&symbol).cloned().unwrap_or_default())
    }

    /// Puts the lands of the parts on their nets.
    fn connect(
        &self,
        pairs: &Pairs,
        parts: &mut BTreeMap<Id, Part>,
        new: &mut [(Id, Part)],
        changes: &mut Vec<Change>,
    ) {
        for (_, part) in new {
            let nets = part.symbol.and_then(|id| self.nets.get(&id));
            part.nets = nets.cloned().unwrap_or_default();
        }
        let mut lands: HashMap<String, usize> = HashMap::new();
        for net in parts.values().flat_map(|part| part.nets.values()) {
            *lands.entry(net.clone()).or_default() += 1;
        }
        for (id, symbol) in &pairs.symbols {
            let own = pairs.part_of.get(id).copied();
            let part = own.and_then(|part| parts.get_mut(&part));
            // Without its pins, nothing is known about the nets of a symbol.
            let (Some(part), Some(_)) = (part, pairs.info(symbol)) else {
                continue;
            };
            let mut nets = self.nets.get(id).cloned().unwrap_or_default();
            for (land, before) in &part.nets {
                let is_alone = lands[before] == 1 && is_automatic(before);
                if !nets.contains_key(land) && is_alone {
                    nets.insert(land.clone(), before.clone());
                }
            }
            let mut numbers: Vec<&String> = part.nets.keys().chain(nets.keys()).collect();
            numbers.sort_by(|a, b| natural_cmp(a, b));
            numbers.dedup();
            for number in numbers {
                let land = format!("{}.{number}", part.reference);
                let what = match (part.nets.get(number), nets.get(number)) {
                    (before, after) if before == after => continue,
                    (Some(before), Some(after)) => {
                        format!("Change the net of {land} from {before} to {after}")
                    }
                    (Some(before), None) => format!("Take {land} out of the net {before}"),
                    (None, after) => {
                        let after = after.map_or("", String::as_str);
                        format!("Put {land} on the net {after}")
                    }
                };
                changes.push(Change { part: own, what });
            }
            part.nets = nets;
        }
    }

    /// The nets of the board that have another name now, with that.
    pub(crate) fn renamed(&self, project: &Project, pairs: &Pairs) -> BTreeMap<String, String> {
        let left: HashSet<&String> = self.nets.values().flat_map(BTreeMap::values).collect();
        let mut counts: BTreeMap<&String, BTreeMap<&String, usize>> = BTreeMap::new();
        for (symbol, part) in &pairs.part_of {
            let Some(nets) = self.nets.get(symbol) else {
                continue;
            };
            for (land, before) in &project.board.parts[part].nets {
                if let Some(after) = nets.get(land)
                    && !left.contains(before)
                {
                    *counts.entry(before).or_default().entry(after).or_default() += 1;
                }
            }
        }
        let counts = counts.into_iter().filter_map(|(before, after)| {
            let most = (after.into_iter()).max_by_key(|(name, count)| (*count, Reverse(*name)))?;
            Some((before.clone(), most.0.clone()))
        });
        counts.collect()
    }
}

/// What gives copper and rules the new names of their nets.
fn rename(
    board: &Board,
    renamed: &BTreeMap<String, String>,
    changes: &mut Vec<Change>,
) -> Vec<Command> {
    let mut commands = Vec::new();
    for (before, after) in renamed {
        let first = commands.len();
        let is_on = |net: &Option<String>| net.as_ref() == Some(before);
        let net = Some(after.clone());
        let mut replace = |id: &Id, object| commands.push(Command::Replace(*id, object));
        for (id, track) in board.tracks.iter().filter(|(_, track)| is_on(&track.net)) {
            let (mut track, net) = (track.clone(), net.clone());
            track.net = net;
            replace(id, Object::Track(track));
        }
        for (id, via) in board.vias.iter().filter(|(_, via)| is_on(&via.net)) {
            let (mut via, net) = (via.clone(), net.clone());
            via.net = net;
            replace(id, Object::Via(via));
        }
        for (id, zone) in board.zones.iter().filter(|(_, zone)| is_on(&zone.net)) {
            let (mut zone, net) = (zone.clone(), net.clone());
            zone.net = net;
            replace(id, Object::Zone(zone));
        }
        let drawings = board.drawings.iter();
        for (id, drawing) in drawings.filter(|(_, drawing)| is_on(&drawing.net)) {
            let (mut drawing, net) = (drawing.clone(), net.clone());
            drawing.net = net;
            replace(id, Object::Drawing(drawing));
        }
        let what = match commands.len() - first {
            0 => continue,
            1 => format!("Rename the net {before} to {after} on 1 thing"),
            count => format!("Rename the net {before} to {after} on {count} things"),
        };
        changes.push(Change { part: None, what });
    }
    let mut rules = board.rules.clone();
    for (before, after) in renamed {
        let is_known = |class: &NetClass| class.nets.contains(after);
        if !rules.classes.iter().any(is_known) {
            let names = rules.classes.iter_mut().flat_map(|class| &mut class.nets);
            for name in names.filter(|name| *name == before) {
                name.clone_from(after);
            }
        }
    }
    if rules != board.rules {
        commands.push(Command::SetRules(rules));
    }
    commands
}

fn is_automatic(net: &str) -> bool {
    AUTOMATIC.iter().any(|start| net.starts_with(start))
}

/// Where the reference of a part is printed to begin with: above it.
pub fn caption_of(project: &Project, part: &Part) -> Caption {
    let name = part.footprint.as_deref();
    let footprint = name.and_then(|name| project.libraries.footprint(name));
    let marks = footprint.map(|footprint| footprint_marks(footprint, &Place::LIBRARY));
    caption_above(marks.and_then(|marks| area_of(&marks)).unwrap_or_default())
}

fn caption_above(area: Area) -> Caption {
    Caption {
        at: Point {
            x: area.from.x / 2 + area.to.x / 2,
            y: area.from.y - LETTERS,
        },
        size: LETTERS,
        turn: 0,
    }
}

/// Puts parts right of the board, in rows, each with its reference above it.
fn place_beside(project: &Project, parts: &mut [(Id, Part)]) {
    let libraries = &project.libraries;
    let mut known: HashMap<&str, Option<&Footprint>> = HashMap::new();
    let mut area = |part: &Part, footprint: Option<&'_ str>| -> Option<Area> {
        let name = footprint?;
        let (name, footprint) = match known.get_key_value(name) {
            Some((name, footprint)) => (*name, *footprint),
            None => {
                let footprint = libraries.footprint(name);
                (footprint?.name.as_str(), footprint)
            }
        };
        known.insert(name, footprint);
        area_of(&footprint_marks(footprint?, &Place::from(part)))
    };
    let board = &project.board;
    let mut taken: Vec<Area> = (board.parts.values())
        .filter_map(|part| area(part, part.footprint.as_deref()))
        .collect();
    let edges = board.edges().flat_map(|(_, contour)| contour.points());
    taken.extend(Area::around(edges));
    let taken = Area::around(taken.iter().flat_map(|area| [area.from, area.to]));
    let start = taken.map_or(Point::default(), |area| Point {
        x: area.to.x.saturating_add(BESIDE),
        y: area.from.y,
    });

    let sizes: Vec<Area> = (parts.iter_mut())
        .map(|(_, part)| {
            let own = area(part, part.footprint.as_deref()).unwrap_or_default();
            let caption = caption_above(own);
            part.caption = Some(caption);
            let text = Text {
                text: part.reference.clone(),
                at: caption.at,
                size: caption.size,
                ..Text::default()
            };
            let corners = text.corners().into_iter().chain([own.from, own.to]);
            Area::around(corners).unwrap_or_default()
        })
        .collect();
    let width = |area: &Area| area.to.x - area.from.x + APART;
    let height = |area: &Area| area.to.y - area.from.y + APART;
    let room: f64 = (sizes.iter())
        .map(|area| width(area) as f64 * height(area) as f64)
        .sum();
    let widest = room.sqrt() as i64;
    let (mut at, mut row) = (start, 0);
    for ((_, part), area) in parts.iter_mut().zip(&sizes) {
        if at.x > start.x && at.x + width(area) > start.x + widest {
            at.x = start.x;
            at.y += row;
            row = 0;
        }
        let origin = Point {
            x: at.x - area.from.x,
            y: at.y - area.from.y,
        };
        part.at = snap(origin, GRID);
        at.x += width(area);
        row = row.max(height(area));
    }
}
