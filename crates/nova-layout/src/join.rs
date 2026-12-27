//! Putting the board of another design beside this one, and taking a part of a
//! board out.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use nova_core::reference::{FreeReferences, split_reference};
use nova_core::{
    Board, Bundle, BundleNames, Command, Id, NetClass, Object, Part, Point, Project, Rules, snap,
    whole,
};

use crate::board::{Change, changed_object, copper_between};
use crate::update::{BESIDE, GRID, Pairs, Wiring};
use crate::{Filler, Scene};

/// Why the board of another design cannot be put beside this one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JoinError {
    /// It has copper on layers that this board does not have.
    #[error("it needs {needed} layers of copper, and this board has {there}")]
    Layers {
        /// How many layers it needs at least.
        needed: u8,
        /// How many this board has.
        there: u8,
    },
}

/// Finds out what puts the board of another design beside this one.
///
/// The sheets of the other design are in `project` already, and `symbols` says
/// which symbols of the other design are which ones here, both by the IDs that
/// they have in the whole design. Its parts get the references and the nets
/// that the schematic now says, and its copper goes along. All of it is one
/// group with the name `name`. The outline of the other board and what is cut
/// out of it are left out.
///
/// A net gets the class that it has there, unless one here is for it. A board
/// that is empty gets as many layers as the other one needs, and its rules if
/// it has none of its own.
///
/// # Errors
///
/// Returns [`JoinError::Layers`] if the other board needs more layers of copper
/// than this one has.
///
/// # Examples
///
/// ```
/// use std::collections::HashMap;
/// use nova_core::Project;
/// use nova_layout::join_board;
///
/// let (project, other) = (Project::default(), Project::default());
/// let commands = join_board(&project, &other, &HashMap::new(), "Supply");
/// assert!(commands.unwrap().is_empty());
/// ```
pub fn join_board(
    project: &Project,
    other: &Project,
    symbols: &HashMap<Id, Id>,
    name: &str,
) -> Result<Vec<Command>, JoinError> {
    let coming = coming(other);
    let mut objects = objects_of(&coming);
    if objects.is_empty() {
        return Ok(Vec::new());
    }
    check_layers(project, other)?;
    let board = &project.board;
    let mut commands = Vec::new();
    if coming.layers_in_use() > board.layers {
        commands.push(Command::SetLayers(coming.layers));
    }

    let by = way_beside(project, other, coming);
    let mut references = Naming::new(project, other, symbols);
    for (id, object) in &mut objects {
        *object = changed_object(board, object.clone(), Change::Move(by));
        if let Object::Part(part) = object {
            references.name(*id, part);
        }
    }
    let nets = join_nets(project, &mut objects);
    let rules = with_classes(project, other, &nets);
    if rules != board.rules {
        commands.push(Command::SetRules(rules));
    }
    let mut members = BTreeSet::new();
    for (_, object) in objects {
        let id = Id::new_v4();
        members.insert(id);
        commands.push(Command::Add(id, object));
    }
    if members.len() > 1 {
        let name = if name.is_empty() {
            BundleNames::FIRST
        } else {
            name
        };
        let group = Bundle {
            name: BundleNames::new(&board.groups).take(name),
            members,
            ..Bundle::default()
        };
        commands.push(Command::Add(Id::new_v4(), Object::BoardGroup(group)));
    }
    Ok(commands)
}

/// Checks that the board of another design can be put beside this one, before
/// anything is done for it.
///
/// # Errors
///
/// Returns [`JoinError::Layers`] if it needs more layers of copper than this
/// board has, unless nothing is drawn on that.
///
/// # Examples
///
/// ```
/// use nova_core::Project;
///
/// let (project, other) = (Project::default(), Project::default());
/// assert!(nova_layout::check_layers(&project, &other).is_ok());
/// ```
pub fn check_layers(project: &Project, other: &Project) -> Result<(), JoinError> {
    let (needed, there) = (other.board.layers_in_use(), project.board.layers);
    match needed > there && !is_empty(&project.board) {
        true => Err(JoinError::Layers { needed, there }),
        false => Ok(()),
    }
}

/// What of the board of another design is taken.
fn coming(other: &Project) -> Board {
    Board {
        outline: None,
        cuts: BTreeMap::new(),
        groups: BTreeMap::new(),
        exceptions: BTreeMap::new(),
        ..other.board.clone()
    }
}

/// Everything that is on a board and has an ID.
fn objects_of(board: &Board) -> Vec<(Id, Object)> {
    let full = Project {
        board: board.clone(),
        ..Project::default()
    };
    let commands = Command::between(&Project::default(), &full).into_iter();
    let objects = commands.filter_map(|command| match command {
        Command::Add(id, object) => Some((id, object)),
        _ => None,
    });
    objects.collect()
}

/// Whether nothing is drawn on a board.
fn is_empty(board: &Board) -> bool {
    let bare = Board {
        layers: board.layers,
        rules: board.rules.clone(),
        exceptions: board.exceptions.clone(),
        ..Board::default()
    };
    *board == bare
}

/// How far another board goes to be right of this one. Beside an empty one it
/// stays where it is.
fn way_beside(project: &Project, other: &Project, coming: Board) -> Point {
    let area = |project: &Project| Scene::new(project, &mut Filler::default()).area();
    let other = Project {
        board: coming,
        libraries: other.libraries.clone(),
        ..Project::default()
    };
    let by = area(project).zip(area(&other)).map(|(own, new)| Point {
        x: (own.to.x.saturating_add(BESIDE)).saturating_sub(new.from.x),
        y: own.from.y.saturating_sub(new.from.y),
    });
    snap(by.unwrap_or_default(), GRID)
}

/// What the parts of another board are called here.
struct Naming {
    /// The symbols here that parts there stand for, with their references.
    symbols: HashMap<Id, (Id, String)>,
    used: FreeReferences,
}

impl Naming {
    fn new(project: &Project, other: &Project, symbols: &HashMap<Id, Id>) -> Self {
        let here = whole(&project.schematic);
        let here = &here.schematic.symbols;
        let there = whole(&other.schematic);
        // A part can also be joined with its symbol by the reference alone.
        let pairs = Pairs::new(other, &there).part_of.into_iter();
        let known = pairs.filter_map(|(symbol, part)| {
            let symbol = *symbols.get(&symbol)?;
            Some((part, (symbol, here.get(&symbol)?.reference.clone())))
        });
        let parts = project.board.parts.values();
        let parts = parts.map(|part| part.reference.as_str());
        let references = here.values().map(|symbol| symbol.reference.as_str());
        Naming {
            symbols: known.collect(),
            used: FreeReferences::new(references.chain(parts)),
        }
    }

    /// Gives a part its symbol and its reference. One without a symbol is only
    /// on the board, and gets another number if its reference is in use.
    fn name(&mut self, id: Id, part: &mut Part) {
        if let Some((symbol, reference)) = self.symbols.get(&id) {
            part.symbol = Some(*symbol);
            part.reference.clone_from(reference);
            return;
        }
        part.symbol = None;
        if let Some((prefix, _)) = split_reference(&part.reference)
            && !self.used.add(&part.reference)
        {
            part.reference = self.used.take(prefix);
        }
    }
}

/// The net that something is on, or those of a part.
fn nets_on(object: &mut Object) -> Vec<&mut String> {
    match object {
        Object::Part(part) => part.nets.values_mut().collect(),
        Object::Track(track) => track.net.as_mut().into_iter().collect(),
        Object::Via(via) => via.net.as_mut().into_iter().collect(),
        Object::Zone(zone) => zone.net.as_mut().into_iter().collect(),
        Object::Drawing(drawing) => drawing.net.as_mut().into_iter().collect(),
        _ => Vec::new(),
    }
}

/// Puts everything on the nets that the schematic of a design has for it.
/// Returns what the nets are called now, by the names they had.
///
/// A net that the schematic does not know keeps its name if no other one has
/// that here.
fn join_nets(project: &Project, objects: &mut [(Id, Object)]) -> BTreeMap<String, String> {
    // While both boards are together, no net of one is one of the other.
    let apart = |name: &str| format!("\n{name}");
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut after = project.clone();
    for (id, object) in objects.iter_mut() {
        for net in nets_on(object) {
            names.insert(net.clone());
            *net = apart(net);
        }
        if let Object::Part(part) = object {
            after.board.parts.insert(*id, part.clone());
        }
    }
    let whole = whole(&after.schematic);
    let pairs = Pairs::new(&after, &whole);
    let wiring = Wiring::new(&after, &whole, &pairs);
    let known = wiring.renamed(&after, &pairs);

    let board = &project.board;
    let mut used: HashSet<&str> = wiring.names().collect();
    used.extend(
        board
            .parts
            .values()
            .flat_map(|part| part.nets.values())
            .map(String::as_str),
    );
    used.extend(
        board
            .tracks
            .values()
            .filter_map(|track| track.net.as_deref()),
    );
    used.extend(board.vias.values().filter_map(|via| via.net.as_deref()));
    used.extend(board.zones.values().filter_map(|zone| zone.net.as_deref()));
    let shared: HashSet<&str> = (whole.schematic.labels.values())
        .filter(|label| label.kind.is_global())
        .map(|label| label.name.as_str())
        .collect();
    let mut nets: BTreeMap<String, String> = BTreeMap::new();
    let mut given: HashSet<String> = HashSet::new();
    for name in &names {
        let now = known.get(&apart(name)).cloned().unwrap_or_else(|| {
            let is_free = |name: &str| !used.contains(name) && !given.contains(name);
            let numbered = (2..).map(|number: u64| format!("{name}_{number}"));
            let mut all = [name.clone()].into_iter().chain(numbered);
            let is_same = shared.contains(name.as_str());
            let free = all.find(|other| is_same || is_free(other));
            free.unwrap_or_default()
        });
        given.insert(now.clone());
        nets.insert(apart(name), now);
    }

    for (_, object) in objects {
        if let Object::Part(part) = object
            && let Some(symbol) = part.symbol
            && let Some(wanted) = wiring.nets_of(&pairs, symbol)
        {
            part.nets = wanted;
            continue;
        }
        for net in nets_on(object) {
            if let Some(now) = nets.get(net) {
                net.clone_from(now);
            }
        }
    }
    let names = names.into_iter();
    let nets = names.filter_map(|name| Some((nets.remove(&apart(&name))?, name)));
    nets.map(|(now, name)| (name, now)).collect()
}

/// The rules of this board, with the classes that nets have on the other one.
fn with_classes(project: &Project, other: &Project, nets: &BTreeMap<String, String>) -> Rules {
    let (own, new) = (&project.board, &other.board.rules);
    let mut rules = own.rules.clone();
    if is_empty(own) && rules == Rules::default() {
        rules = Rules {
            classes: Vec::new(),
            ..new.clone()
        };
    }
    for (before, now) in nets {
        let Some(class) = new.class_of(before) else {
            continue;
        };
        if rules.class_of(now).is_some() {
            continue;
        }
        if !rules.classes.iter().any(|known| known.name == class.name) {
            rules.classes.push(NetClass {
                nets: Vec::new(),
                ..class.clone()
            });
        }
        rules.set_class(now, Some(&class.name));
    }
    rules
}

/// The board of a part of a design. `symbols` are those that are in it, by the
/// IDs that they have in the whole design, each with the one that it has in the
/// part.
///
/// It has their parts, the copper that is only between these, and what else is
/// in a group with one of them. It has the layers and the rules of the whole
/// board, but no outline.
///
/// # Examples
///
/// ```
/// use std::collections::HashMap;
/// use nova_core::Project;
/// use nova_layout::board_of;
///
/// let board = board_of(&Project::default(), &HashMap::new());
/// assert!(board.parts.is_empty() && board.outline.is_none());
/// ```
pub fn board_of(project: &Project, symbols: &HashMap<Id, Id>) -> Board {
    let board = &project.board;
    let mut part = Board {
        layers: board.layers,
        rules: board.rules.clone(),
        ..Board::default()
    };
    for (id, known) in &board.parts {
        if let Some(symbol) = known.symbol.and_then(|symbol| symbols.get(&symbol)) {
            let symbol = Some(*symbol);
            let known = known.clone();
            part.parts.insert(*id, Part { symbol, ..known });
        }
    }
    let own: HashSet<Id> = part.parts.keys().copied().collect();
    let mut taken: BTreeMap<Id, Object> = copper_between(project, &own).into_iter().collect();
    let with_them: BTreeSet<Id> = own.iter().copied().collect();
    let with_them = Bundle::whole(&board.groups, with_them);
    let others = objects_of(&coming(project)).into_iter();
    taken.extend(
        others.filter(|(id, object)| with_them.contains(id) && !matches!(object, Object::Part(_))),
    );

    let mut design = Project {
        board: part,
        ..Project::default()
    };
    let mut commands: Vec<Command> = taken
        .into_iter()
        .map(|(id, object)| Command::Add(id, object))
        .collect();
    let all: BTreeSet<Id> = own
        .iter()
        .chain(commands.iter().filter_map(added))
        .copied()
        .collect();
    for (id, group) in &board.groups {
        let members: BTreeSet<Id> = group.members.intersection(&all).copied().collect();
        if members.len() > 1 {
            let group = Bundle {
                members,
                ..group.clone()
            };
            commands.push(Command::Add(*id, Object::BoardGroup(group)));
        }
    }
    for command in &commands {
        // All of them have IDs of their own on the board that they are from.
        let _ = command.apply(&mut design);
    }
    let mut part = design.board;
    let mut objects = objects_of(&part);
    let nets = objects.iter_mut().flat_map(|(_, object)| nets_on(object));
    let nets: BTreeSet<String> = nets.map(|net| net.clone()).collect();
    keep_classes(&mut part.rules, &nets);
    part
}

/// What a command adds.
fn added(command: &Command) -> Option<&Id> {
    match command {
        Command::Add(id, _) => Some(id),
        _ => None,
    }
}

/// Leaves only the classes that are for some of these nets.
fn keep_classes(rules: &mut Rules, nets: &BTreeSet<String>) {
    let known = nets.iter();
    let known = known.filter_map(|net| Some((net, rules.class_of(net)?.name.clone())));
    let known: Vec<(&String, String)> = known.collect();
    for class in &mut rules.classes {
        let own = known.iter().filter(|(_, name)| *name == class.name);
        class.nets = own.map(|(net, _)| net.to_string()).collect();
    }
    rules.classes.retain(|class| !class.nets.is_empty());
}
