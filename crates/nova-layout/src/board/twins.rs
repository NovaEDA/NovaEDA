//! Blocks that show the same sheet, and laying them out alike.

use std::collections::{BTreeMap, HashMap, HashSet};

use nova_core::reference::natural_cmp;
use nova_core::{Area, Board, Command, Id, Object, Part, Point, Project, id_in, places, whole};

use super::Step;
use super::item::{Change, changed_object};
use crate::draw::FULL_TURN;
use crate::{Place, area_of, footprint_marks};

/// A block, and another one that shows the same sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Twin {
    /// What the block is called, such as `Left/Filter`.
    pub title: String,
    /// What the other one is called.
    pub to_title: String,
    /// The blocks that lead to the sheet, the outermost first.
    pub from: Vec<Id>,
    /// Those that lead to it the other time.
    pub to: Vec<Id>,
}

/// The twins of the blocks that a part of the board is in, those of the
/// innermost one first.
///
/// # Examples
///
/// ```
/// use nova_core::{Id, Project};
/// use nova_layout::twins;
///
/// assert!(twins(&Project::default(), Id::nil()).is_empty());
/// ```
pub fn twins(project: &Project, part: Id) -> Vec<Twin> {
    let whole = whole(&project.schematic);
    let place = || {
        let symbol = project.board.parts.get(&part)?.symbol?;
        whole.place_of(whole.schematic.symbols.get(&symbol)?.sheet)
    };
    let Some(place) = place() else {
        return Vec::new();
    };
    let places = places(&project.schematic);
    let mut twins = Vec::new();
    for depth in (1..=place.path.len()).rev() {
        let own = &place.path[..depth];
        let Some((from, title)) = places.iter().find(|(place, _)| place.path == own) else {
            continue;
        };
        let others = (places.iter())
            .filter(|(place, _)| place.sheet == from.sheet && place.path != from.path);
        twins.extend(others.map(|(to, to_title)| Twin {
            title: title.clone(),
            to_title: to_title.clone(),
            from: from.path.clone(),
            to: to.path.clone(),
        }));
    }
    twins
}

/// Lays out other blocks as the one that a part is in. Its parts go to where
/// they are beside this one, which stays where it is in the other blocks.
/// Those that are locked stay as well.
///
/// The tracks, vias and zones between the parts of the block alone are copied,
/// and those of other nets that are between its parts. What was on the nets of
/// the other blocks alone is taken away. Gives nothing if all of it is so
/// already, or if the other blocks have no parts on the board.
///
/// # Examples
///
/// ```
/// use nova_core::{Id, Project};
/// use nova_layout::copy_layout;
///
/// assert!(copy_layout(&Project::default(), Id::nil(), &[]).is_none());
/// ```
pub fn copy_layout(project: &Project, part: Id, to: &[Twin]) -> Option<Step> {
    let mut commands = Vec::new();
    for twin in to {
        commands.extend(copy(project, part, twin).unwrap_or_default());
    }
    let first = to.first().filter(|_| !commands.is_empty())?;
    let target = match to {
        [only] => only.to_title.clone(),
        _ => format!("{} others", to.len()),
    };
    Some(Step {
        name: format!("Copy the layout of {} to {target}", first.title),
        commands,
    })
}

/// The parts of a block and those that stand for the same symbols in another
/// one, as far as they are on the board.
fn pairs(project: &Project, twin: &Twin) -> Vec<(Id, Option<Id>)> {
    let parts = project.board.parts.iter();
    let of_symbol: HashMap<Id, Id> = parts
        .filter_map(|(id, part)| Some((part.symbol?, *id)))
        .collect();
    let mut on_sheet: HashMap<Id, Vec<Id>> = HashMap::new();
    for (id, symbol) in &project.schematic.symbols {
        on_sheet.entry(symbol.sheet).or_default().push(*id);
    }
    let mut pairs = Vec::new();
    for (place, _) in places(&project.schematic) {
        let Some(rest) = place.path.strip_prefix(twin.from.as_slice()) else {
            continue;
        };
        let other = [twin.to.as_slice(), rest].concat();
        for symbol in on_sheet.get(&place.sheet).into_iter().flatten() {
            if let Some(part) = of_symbol.get(&id_in(&place.path, *symbol)) {
                pairs.push((*part, of_symbol.get(&id_in(&other, *symbol)).copied()));
            }
        }
    }
    pairs
}

/// What brings something from beside one place to beside another one.
fn changes(from: Place, to: Place) -> Vec<Change> {
    let by = Point {
        x: to.at.x.saturating_sub(from.at.x),
        y: to.at.y.saturating_sub(from.at.y),
    };
    let (was, is) = (from.turn % FULL_TURN, to.turn % FULL_TURN);
    let mut changes = vec![Change::Move(by)];
    let angle = if from.side == to.side {
        is + FULL_TURN - was
    } else {
        changes.push(Change::Flip(to.at));
        is + was
    };
    changes.push(Change::Turn(to.at, angle % FULL_TURN));
    changes
}

/// The nets that only these parts are on.
fn nets_of_only<'b>(board: &'b Board, parts: &HashSet<Id>) -> HashSet<&'b str> {
    let nets = |is_of: bool| {
        let all = board.parts.iter();
        let some = all.filter(move |(id, _)| parts.contains(*id) == is_of);
        some.flat_map(|(_, part)| part.nets.values().map(String::as_str))
    };
    let others: HashSet<&str> = nets(false).collect();
    nets(true).filter(|net| !others.contains(net)).collect()
}

/// The tracks, vias and zones that are on a net, with it and their points.
fn copper(board: &Board) -> Vec<(Id, &str, Object, Vec<Point>)> {
    let tracks = board.tracks.iter().filter_map(|(id, track)| {
        let points = vec![track.from, track.to];
        Some((
            *id,
            track.net.as_deref()?,
            Object::Track(track.clone()),
            points,
        ))
    });
    let vias = board.vias.iter().filter_map(|(id, via)| {
        Some((
            *id,
            via.net.as_deref()?,
            Object::Via(via.clone()),
            vec![via.at],
        ))
    });
    let zones = board.zones.iter().filter_map(|(id, zone)| {
        let points = zone.contour.points();
        Some((
            *id,
            zone.net.as_deref()?,
            Object::Zone(zone.clone()),
            points,
        ))
    });
    tracks.chain(vias).chain(zones).collect()
}

fn on_net(mut object: Object, net: &str) -> Object {
    let net = Some(net.to_string());
    match &mut object {
        Object::Track(track) => track.net = net,
        Object::Via(via) => via.net = net,
        Object::Zone(zone) => zone.net = net,
        _ => {}
    }
    object
}

/// The box around the bodies of parts.
fn area_around(project: &Project, parts: &HashSet<Id>) -> Option<Area> {
    let areas = parts.iter().filter_map(|id| {
        let part = &project.board.parts[id];
        let footprint = project.libraries.footprint(part.footprint.as_deref()?)?;
        area_of(&footprint_marks(footprint, &Place::from(part)))
    });
    Area::around(areas.flat_map(|area| [area.from, area.to]))
}

/// What is only between some parts.
struct Between<'b> {
    /// The nets that only these parts are on.
    nets: HashSet<&'b str>,
    area: Option<Area>,
}

impl<'b> Between<'b> {
    fn new(project: &'b Project, parts: &HashSet<Id>) -> Self {
        Between {
            nets: nets_of_only(&project.board, parts),
            area: area_around(project, parts),
        }
    }

    /// Whether copper on a net is, with all of its points.
    fn has(&self, net: &str, points: &[Point]) -> bool {
        let is_in = |area: &Area, at: &Point| {
            (area.from.x..=area.to.x).contains(&at.x) && (area.from.y..=area.to.y).contains(&at.y)
        };
        let is_near = |area: Area| points.iter().all(|at| is_in(&area, at));
        self.nets.contains(net) || self.area.is_some_and(is_near)
    }
}

/// The tracks, vias and zones between some parts of a board: those on nets that
/// only these are on, and those of other nets that are among them.
pub(crate) fn copper_between(project: &Project, parts: &HashSet<Id>) -> Vec<(Id, Object)> {
    let between = Between::new(project, parts);
    let copper = copper(&project.board).into_iter();
    let copper = copper.filter(|(_, net, _, points)| between.has(net, points));
    copper.map(|(id, _, object, _)| (id, object)).collect()
}

/// What lays out one block as another one.
fn copy(project: &Project, part: Id, twin: &Twin) -> Option<Vec<Command>> {
    let board = &project.board;
    let pairs = pairs(project, twin);
    let both: Vec<(Id, Id)> = (pairs.iter())
        .filter_map(|(from, to)| Some((*from, (*to)?)))
        .collect();
    let leading = both.iter().find(|(from, _)| *from == part);
    let (from, to) = leading.or_else(|| {
        let name = |(from, _): &(Id, Id)| &board.parts[from].reference;
        both.iter().min_by(|a, b| natural_cmp(name(a), name(b)))
    })?;
    let changes = changes((&board.parts[from]).into(), (&board.parts[to]).into());
    let moved = |object: Object| {
        let changes = changes.iter();
        changes.fold(object, |object, change| {
            changed_object(board, object, *change)
        })
    };

    let mut commands = Vec::new();
    let mut nets: BTreeMap<&str, &str> = BTreeMap::new();
    for (from, to) in &both {
        let (from, before) = (&board.parts[from], &board.parts[to]);
        for (land, net) in &from.nets {
            if let Some(other) = before.nets.get(land) {
                nets.entry(net).or_insert(other);
            }
        }
        let Object::Part(place) = moved(Object::Part(from.clone())) else {
            continue;
        };
        let after = Part {
            at: place.at,
            turn: place.turn,
            side: place.side,
            caption: place.caption,
            ..before.clone()
        };
        if !before.locked && after != *before {
            commands.push(Command::Replace(*to, Object::Part(after)));
        }
    }

    let own: HashSet<Id> = pairs.iter().map(|(from, _)| *from).collect();
    let others: HashSet<Id> = both.iter().map(|(_, to)| *to).collect();
    let between = Between::new(project, &own);
    let copper = copper(board);
    let mut there: HashMap<&str, Vec<(Id, &Object)>> = HashMap::new();
    for (id, net, object, _) in &copper {
        there.entry(net).or_default().push((*id, object));
    }
    let mut added = Vec::new();
    for (_, net, object, points) in &copper {
        let Some(other) = nets.get(net) else {
            continue;
        };
        if !between.has(net, points) {
            continue;
        }
        let wanted = moved(on_net(object.clone(), other));
        let known = there.entry(other).or_default();
        match known.iter().position(|(_, object)| **object == wanted) {
            Some(same) => drop(known.swap_remove(same)),
            None => added.push(Command::Add(Id::new_v4(), wanted)),
        }
    }
    let mut left: Vec<Id> = (nets_of_only(board, &others).into_iter())
        .flat_map(|net| there.remove(net).unwrap_or_default())
        .map(|(id, _)| id)
        .collect();
    left.sort_unstable();
    commands.extend(left.into_iter().map(Command::Remove));
    commands.extend(added);
    Some(commands)
}
