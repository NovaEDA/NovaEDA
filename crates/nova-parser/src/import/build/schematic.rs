//! Putting a Nova schematic and its symbols together.

use std::collections::{HashMap, HashSet};

use nova_core::{
    Direction, Entry, Group, Id, Label, LabelKind, NoConnect, Pin, PlacedSymbol, Point, Project,
    Schematic, Shape, SymbolInfo, SymbolLibrary, Wire, nets,
};

use super::{Ids, point, unused};
use crate::import::curves::Spot;

/// The space between sheets that are put side by side.
const SHEET_GAP: i64 = 25_400_000;

/// Sheets are moved by multiples of this, so that things stay on the grid.
const SHEET_GRID: i64 = 2_540_000;

/// Where a drawing is put, as for [`PlacedSymbol`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place {
    pub(crate) at: Point,
    /// In millidegrees, a multiple of a quarter turn.
    pub(crate) turn: u32,
    pub(crate) flip: bool,
}

impl Place {
    /// Where a point of the drawing is.
    pub(crate) fn point(&self, point: Point) -> Point {
        let symbol = PlacedSymbol {
            lib: None,
            reference: String::new(),
            value: String::new(),
            footprint: None,
            at: self.at,
            turn: self.turn,
            flip: self.flip,
        };
        symbol.place(point).unwrap_or(self.at)
    }

    /// The drawing as it is on the sheet, measured from `origin`.
    fn shape(&self, shape: &Shape, origin: Point) -> Shape {
        let put = |point: Point| minus(self.point(point), origin);
        match shape {
            Shape::Box { from, to } => Shape::Box {
                from: put(*from),
                to: put(*to),
            },
            Shape::Stroke { from, to } => Shape::Stroke {
                from: put(*from),
                to: put(*to),
            },
            Shape::Pin(pin) => Shape::Pin(Pin {
                at: put(pin.at),
                toward: self.direction(pin.toward),
                ..pin.clone()
            }),
        }
    }

    /// Where a direction of the drawing leads.
    pub(crate) fn direction(&self, direction: Direction) -> Direction {
        let (x, y) = match direction {
            Direction::Right => (1, 0),
            Direction::Left => (-1, 0),
            Direction::Up => (0, -1),
            Direction::Down => (0, 1),
        };
        let still = Place {
            at: Point::default(),
            ..*self
        };
        let toward = still.point(Point { x, y });
        match (toward.x, toward.y) {
            (1, _) => Direction::Right,
            (-1, _) => Direction::Left,
            (_, -1) => Direction::Up,
            _ => Direction::Down,
        }
    }
}

fn minus(a: Point, b: Point) -> Point {
    Point {
        x: a.x.saturating_sub(b.x),
        y: a.y.saturating_sub(b.y),
    }
}

fn plus(a: Point, b: Point) -> Point {
    Point {
        x: a.x.saturating_add(b.x),
        y: a.y.saturating_add(b.y),
    }
}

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
}

/// One unit of a part, drawn on a page.
#[derive(Debug)]
pub(crate) struct Unit {
    /// The index of the part.
    pub(crate) part: usize,
    pub(crate) shapes: Vec<Shape>,
    pub(crate) place: Place,
}

/// How far the name of a label reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Reach {
    /// Everywhere.
    Global,
    /// One sheet, whose name is in front of it.
    Local,
    /// It only links a sheet with another. If the net has a better name, it
    /// gets that.
    Link,
}

#[derive(Debug, Clone)]
pub(crate) struct NewLabel {
    pub(crate) name: String,
    pub(crate) kind: LabelKind,
    pub(crate) at: Point,
    pub(crate) reach: Reach,
}

/// What is on one sheet.
#[derive(Debug, Default)]
pub(crate) struct Page {
    pub(crate) units: Vec<Unit>,
    pub(crate) wires: Vec<(Id, Wire)>,
    pub(crate) labels: Vec<NewLabel>,
    pub(crate) no_connects: Vec<(Id, NoConnect)>,
}

impl Page {
    /// The corners of the area everything is in.
    fn bounds(&self) -> Option<(Point, Point)> {
        let shapes = self.units.iter().flat_map(|unit| {
            (unit.shapes.iter()).flat_map(|shape| match shape {
                Shape::Box { from, to } | Shape::Stroke { from, to } => {
                    [unit.place.point(*from), unit.place.point(*to)]
                }
                Shape::Pin(pin) => [unit.place.point(pin.at); 2],
            })
        });
        let units = self.units.iter().map(|unit| unit.place.at);
        let wires = (self.wires.iter()).flat_map(|(_, wire)| [wire.from, wire.to]);
        let labels = self.labels.iter().map(|label| label.at);
        let marks = self.no_connects.iter().map(|(_, mark)| mark.at);
        let mut all = (shapes.chain(units).chain(wires))
            .chain(labels)
            .chain(marks);
        let first = all.next()?;
        Some(all.fold((first, first), |(low, high), point| {
            let low = Point {
                x: low.x.min(point.x),
                y: low.y.min(point.y),
            };
            let high = Point {
                x: high.x.max(point.x),
                y: high.y.max(point.y),
            };
            (low, high)
        }))
    }

    /// Puts another page to the right of everything on this one.
    pub(crate) fn add_beside(&mut self, mut other: Page) {
        if let (Some((low, high)), Some((other_low, _))) = (self.bounds(), other.bounds()) {
            other.shift(Point {
                x: on_grid(high.x.saturating_add(SHEET_GAP), other_low.x),
                y: on_grid(low.y, other_low.y),
            });
        }
        self.add(other);
    }

    /// Puts another page below everything on this one.
    pub(crate) fn add_below(&mut self, mut other: Page) {
        if let (Some((low, high)), Some((other_low, _))) = (self.bounds(), other.bounds()) {
            other.shift(Point {
                x: on_grid(low.x, other_low.x),
                y: on_grid(high.y.saturating_add(SHEET_GAP), other_low.y),
            });
        }
        self.add(other);
    }

    fn add(&mut self, other: Page) {
        self.units.extend(other.units);
        self.wires.extend(other.wires);
        self.labels.extend(other.labels);
        self.no_connects.extend(other.no_connects);
    }

    fn shift(&mut self, by: Point) {
        for unit in &mut self.units {
            unit.place.at = plus(unit.place.at, by);
        }
        for (_, wire) in &mut self.wires {
            wire.from = plus(wire.from, by);
            wire.to = plus(wire.to, by);
        }
        for label in &mut self.labels {
            label.at = plus(label.at, by);
        }
        for (_, mark) in &mut self.no_connects {
            mark.at = plus(mark.at, by);
        }
    }

    /// Divides wires where a junction joins two that only cross. Where
    /// something ends on a wire, it is joined without that.
    pub(crate) fn join_at(&mut self, junctions: &[Point], ids: &mut Ids) {
        let mut ends: HashSet<(i64, i64)> = (self.wires.iter())
            .flat_map(|(_, wire)| [wire.from, wire.to])
            .map(|end| (end.x, end.y))
            .collect();
        for &at in junctions {
            if ends.contains(&(at.x, at.y)) {
                continue;
            }
            let Some(index) = self.wires.iter().position(|(_, wire)| wire.contains(at)) else {
                continue;
            };
            let to = std::mem::replace(&mut self.wires[index].1.to, at);
            self.wires.push((ids.take(None), Wire { from: at, to }));
            ends.insert((at.x, at.y));
        }
    }
}

/// A position in the drawing of a symbol of another program, in millimeters
/// and with `y` growing upward.
pub(crate) fn upward_point((x, y): Spot) -> Point {
    point((x, -y))
}

/// Adds a line over the spots of the drawing of a symbol.
pub(crate) fn add_strokes(shapes: &mut Vec<Shape>, spots: impl IntoIterator<Item = Spot>) {
    let mut last = None;
    for next in spots.into_iter().map(upward_point) {
        if let Some(from) = last
            && from != next
        {
            shapes.push(Shape::Stroke { from, to: next });
        }
        last = Some(next);
    }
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

/// How far to move something from `from` to get to `to` or just beyond it, in
/// whole steps of the grid.
fn on_grid(to: i64, from: i64) -> i64 {
    from.saturating_sub(to).div_euclid(SHEET_GRID) * -SHEET_GRID
}

/// Puts the pages side by side in rows. The first one stays where it is.
fn arrange(pages: Vec<Page>) -> Page {
    let columns = (pages.len() as f64).sqrt().ceil() as usize;
    let mut all = Page::default();
    let mut pages = pages.into_iter();
    while let Some(mut row) = pages.next() {
        for page in pages.by_ref().take(columns - 1) {
            row.add_beside(page);
        }
        all.add_below(row);
    }
    all
}

/// The name of a net and how far it reaches.
pub(crate) type NetName = (String, Reach);

/// Makes the schematic and the symbol library `library` of a project.
/// `same_nets` are pairs of names that are one net although no label shows it.
pub(crate) fn finish_schematic(
    project: &mut Project,
    library: &str,
    parts: Vec<Part>,
    pages: Vec<Page>,
    mut same_nets: Vec<[NetName; 2]>,
    ids: &mut Ids,
) {
    let page = arrange(pages);
    let mut labels = page.labels;
    let mut units: Vec<Vec<(Vec<Shape>, Place)>> = parts.iter().map(|_| Vec::new()).collect();
    for unit in page.units {
        units[unit.part].push((unit.shapes, unit.place));
    }

    let mut schematic = Schematic::default();
    let mut symbols = Symbols::default();
    for (part, units) in parts.into_iter().zip(units) {
        let Some(&(_, first)) = units.first() else {
            continue;
        };
        let (mut shapes, place) = if units.len() == 1 {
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
        keep_first_pins(&mut shapes, &part.reference, &place, &mut labels);
        let lib = part.info.map(|info| {
            let name = symbols.add(&part.group, SymbolInfo { shapes, ..info });
            format!("{library}/{name}")
        });
        let symbol = PlacedSymbol {
            lib,
            reference: part.reference,
            value: part.value,
            footprint: part.footprint,
            at: place.at,
            turn: place.turn,
            flip: place.flip,
        };
        schematic.symbols.insert(part.id, symbol);
    }
    schematic.wires = page.wires.into_iter().collect();
    schematic.no_connects = page.no_connects.into_iter().collect();

    // A name of one sheet is not the global net of that name.
    let global: HashSet<String> = (labels.iter())
        .filter(|label| label.reach == Reach::Global)
        .map(|label| label.name.clone())
        .collect();
    let set_apart = |name: &mut String, reach: Reach| {
        if reach != Reach::Global && global.contains(name) {
            name.insert(0, '/');
        }
    };
    let mut reaches: HashMap<String, Reach> = HashMap::new();
    let mut seen = HashSet::new();
    for mut label in labels {
        set_apart(&mut label.name, label.reach);
        let reach = reaches.entry(label.name.clone()).or_insert(label.reach);
        *reach = (*reach).max(label.reach);
        if seen.insert((label.at, label.name.clone())) {
            let new = Label {
                name: label.name,
                kind: label.kind,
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
    if !symbols.groups.is_empty() {
        project.libraries.symbols.push(symbols.finish(library));
    }
    settle_names(project, &reaches, &same_nets);
}

/// Leaves only the first pin of each number. Pins of one number are one pin,
/// so where the others are, a label joins them to it.
fn keep_first_pins(
    shapes: &mut Vec<Shape>,
    reference: &str,
    place: &Place,
    labels: &mut Vec<NewLabel>,
) {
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
            let label = |at| NewLabel {
                name: format!("{reference}.{}", pin.number),
                kind: LabelKind::Signal,
                at: place.point(at),
                reach: Reach::Link,
            };
            labels.extend([label(at), label(pin.at)]);
        }
        false
    });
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
) {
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
            renamed.insert(names[item].to_string(), names[best].to_string());
        }
    }
    let mut seen = HashSet::new();
    project.schematic.labels.retain(|_, label| {
        if let Some(name) = renamed.get(&label.name) {
            label.name.clone_from(name);
            if label.kind != LabelKind::Signal {
                label.kind = supply_kind(name);
            }
        }
        seen.insert((label.at, label.name.clone()))
    });
}
