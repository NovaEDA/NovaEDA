//! The board of a design being laid out.

mod array;
mod artwork;
mod clipboard;
mod complete;
mod drag;
mod explain;
mod fan;
mod goals;
mod group;
mod item;
mod lanes;
mod line;
mod meander;
mod net;
mod number;
mod pair;
mod push;
mod room;
mod route;
pub(crate) mod scene;
mod swap;
mod tool;
mod trail;
mod tune;
mod twins;
mod walk;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use nova_core::{
    Alike, Area, Arrangement, Board, Bundle, Command, Footprint, Id, Layer, Object, Part, Point,
    Project, arrange, distance, snap, whole,
};

use crate::footprint::is_in_box;
use crate::{Filler, Film};

pub(crate) use item::{Change, changed_object};

pub use array::ArrayError;
pub use drag::Dragged;
pub use explain::Explained;
pub use fan::{FanOut, Fanned};
pub use goals::{LengthGoal, NetRow, Standing};
pub use group::BoardKind;
pub use item::{BoardItem, object_of};
pub use pair::PairRoute;
pub use route::{Route, RouteMode};
pub use scene::{BoardMark, Scene, films_of};
pub use swap::PadId;
use tool::Asked;
pub use tool::{BoardTool, DrawnAs, Preview};
pub use trail::Trails;
pub use tune::Tuning;
pub(crate) use twins::copper_between;
pub use twins::{Twin, copy_layout, twins};

/// The grid that a new editor puts things on, `0.1mm`.
const GRID: i64 = 100_000;

/// A change to a design that is to be made as one step.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// What it is listed as.
    pub name: String,
    /// What it does.
    pub commands: Vec<Command>,
}

/// What laying out a board needs beside the design: what is shown of it, what
/// is selected, and the layer and the grid that are worked on.
///
/// It does not change the design. What the user does gives a [`Step`], which
/// is for the history of the design, and after that [`BoardEditor::follow`]
/// looks at the board again.
#[derive(Debug)]
pub struct BoardEditor {
    /// The state of the design that is shown.
    revision: u64,
    seen: Seen,
    scene: Scene,
    filler: Filler,
    selection: BTreeSet<BoardItem>,
    /// What was made last, which is selected once it is on the board.
    fresh: Vec<BoardItem>,
    clipboard: clipboard::Clipboard,
    tool: BoardTool,
    /// How wide new tracks are, if not as the rules say.
    width: Option<i64>,
    /// Whether tracks go along the grid before they bend, and not after.
    straight_first: bool,
    mode: RouteMode,
    /// Whether tracks go along with what they end at.
    trailing: bool,
    /// The zone that was drawn last.
    last_zone: Option<Id>,
    layer: Layer,
    /// The layers of the board.
    layers: Vec<Layer>,
    grid: i64,
    hidden: BTreeSet<Film>,
    /// The kinds of things that are not picked.
    passed_over: BTreeSet<BoardKind>,
    /// What the selection turns about, kept while it is turned again.
    pivot: Option<Point>,
    /// The net that is shown apart from the others.
    highlight: Option<String>,
    /// What was shown of a route last, as it can take a while to find a way.
    shown: RefCell<Option<(Asked, Preview)>>,
    /// The same of what was dragged last.
    last_drag: RefCell<Option<(drag::Asked, Dragged)>>,
}

/// What the scene was made of.
#[derive(Debug, PartialEq)]
struct Seen {
    board: Board,
    /// The footprints of its parts, as far as there are some.
    footprints: BTreeMap<String, Option<Footprint>>,
}

impl Seen {
    fn new(project: &Project) -> Self {
        let mut footprints = BTreeMap::new();
        for name in names(&project.board) {
            if !footprints.contains_key(name) {
                let footprint = project.libraries.footprint(name).cloned();
                footprints.insert(name.to_string(), footprint);
            }
        }
        Seen {
            board: project.board.clone(),
            footprints,
        }
    }

    /// Whether the same would come of a design.
    fn is_of(&self, project: &Project) -> bool {
        // The names are the same if the boards are.
        self.board == project.board
            && (self.footprints.iter())
                .all(|(name, seen)| project.libraries.footprint(name) == seen.as_ref())
    }
}

/// The names of the footprints of all parts.
fn names(board: &Board) -> impl Iterator<Item = &str> {
    let parts = board.parts.values();
    parts.filter_map(|part| part.footprint.as_deref())
}

impl BoardEditor {
    /// Looks at the board of a design. `revision` is the state that it is in.
    pub fn new(project: &Project, revision: u64) -> Self {
        let mut filler = Filler::default();
        BoardEditor {
            revision,
            seen: Seen::new(project),
            scene: Scene::new(project, &mut filler),
            filler,
            selection: BTreeSet::new(),
            fresh: Vec::new(),
            clipboard: clipboard::Clipboard::default(),
            tool: BoardTool::Select,
            width: None,
            straight_first: true,
            mode: RouteMode::default(),
            trailing: true,
            last_zone: None,
            layer: Layer::Top,
            layers: project.board.copper().collect(),
            grid: GRID,
            hidden: BTreeSet::new(),
            passed_over: BTreeSet::new(),
            pivot: None,
            highlight: None,
            shown: RefCell::default(),
            last_drag: RefCell::default(),
        }
    }

    /// Looks at the design again if it is in another state now.
    pub fn follow(&mut self, project: &Project, revision: u64) {
        if self.revision == revision {
            return;
        }
        self.revision = revision;
        // What is said about the checks is not drawn.
        let (seen, board) = (&mut self.seen.board, &project.board);
        seen.exceptions.clone_from(&board.exceptions);
        seen.rules.levels.clone_from(&board.rules.levels);
        if self.seen.is_of(project) {
            return;
        }
        self.seen = Seen::new(project);
        self.scene = Scene::new(project, &mut self.filler);
        self.shown.take();
        self.last_drag.take();
        self.layers = project.board.copper().collect();
        if !self.layers.contains(&self.layer) {
            self.layer = Layer::Top;
        }
        // What is not there any more cannot stay selected.
        self.selection.retain(|item| self.scene.has(*item));
        if !self.fresh.is_empty() {
            let fresh = std::mem::take(&mut self.fresh);
            self.select(fresh);
        }
        // Nor can a route go on from it.
        self.take_route();
    }

    /// The state of the design that is shown.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// What is shown.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// The layer of copper that is worked on.
    pub fn layer(&self) -> Layer {
        self.layer
    }

    /// Works on another layer, if the board has it, and shows it.
    pub fn set_layer(&mut self, layer: Layer) {
        if self.layers.contains(&layer) {
            self.layer = layer;
            self.hidden.remove(&Film::Copper(layer));
        }
    }

    /// The layers of copper from the front to the back.
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    /// The films in the order in which they are drawn, without the hidden ones.
    pub fn films(&self) -> impl Iterator<Item = Film> {
        let films = films_of(self.layers.iter().copied(), self.layer);
        films.into_iter().filter(|film| self.is_shown(*film))
    }

    /// Whether what is on a film is shown.
    pub fn is_shown(&self, film: Film) -> bool {
        !self.hidden.contains(&film.shown_with())
    }

    /// Shows or hides what is on a film.
    pub fn show(&mut self, film: Film, is_shown: bool) {
        match is_shown {
            true => self.hidden.remove(&film.shown_with()),
            false => self.hidden.insert(film.shown_with()),
        };
        self.selection.retain(|item| {
            let mut marks = self.scene.marks_of(*item);
            marks.any(|mark| !self.hidden.contains(&mark.mark.film.shown_with()))
        });
    }

    /// The grid that things are put on, in nanometers.
    pub fn grid(&self) -> i64 {
        self.grid
    }

    /// Puts things on another grid from now on.
    pub fn set_grid(&mut self, grid: i64) {
        self.grid = grid.max(1);
    }

    /// What is selected.
    pub fn selection(&self) -> &BTreeSet<BoardItem> {
        &self.selection
    }

    /// Selects these items and no others.
    pub fn select(&mut self, items: impl IntoIterator<Item = BoardItem>) {
        let items = items.into_iter().filter(|item| self.scene.has(*item));
        self.selection = items.collect();
        self.pivot = None;
    }

    /// Selects everything that is shown and can be picked.
    pub fn select_all(&mut self) {
        let items = self.scene.items();
        let items = items.filter(|item| self.is_seen(*item) && self.is_picked(*item));
        self.selection = items.collect();
        self.pivot = None;
    }

    /// Whether anything of an item is shown.
    fn is_seen(&self, item: BoardItem) -> bool {
        let mut marks = self.scene.marks_of(item);
        marks.any(|mark| self.is_shown(mark.mark.film))
    }

    /// Selects what is at a point and nothing else, or with `add` puts it to
    /// the selection or takes it from there.
    fn pick_at(&mut self, at: Point, reach: i64, add: bool) {
        match self.hit(at, reach) {
            Some(item) if add && self.selection.contains(&item) => {
                let groups = &self.seen.board.groups;
                let gone = Bundle::whole(groups, item.id().into_iter().collect());
                let kept = self.selection.iter().copied();
                let kept = kept.filter(|other| {
                    *other != item && other.id().is_none_or(|id| !gone.contains(&id))
                });
                self.select(kept.collect::<Vec<_>>());
            }
            Some(item) => self.pick(item, add),
            None if add => {}
            None => self.select([]),
        }
    }

    /// The item within `reach` of a point that is most likely meant: something
    /// small before something large, copper on the layer that is worked on
    /// before that of others, and lines around areas last.
    pub fn hit(&self, point: Point, reach: i64) -> Option<BoardItem> {
        let near = self.scene.near(point, reach).filter_map(|mark| {
            let film = mark.mark.film;
            let is_off = !self.is_shown(film) || !self.is_picked(mark.item);
            if matches!(film, Film::Number(_)) || is_off {
                return None;
            }
            let away = mark.mark.distance(point);
            let is_part = self.scene.is_part(mark.item);
            let rank = match film {
                _ if matches!(mark.item, BoardItem::Caption(_)) => 0,
                Film::Courtyard(_) => return None,
                Film::Copper(_) | Film::Thru | Film::Drill if is_part => 1,
                Film::Thru | Film::Drill => 0,
                Film::Copper(layer) if layer == self.layer => 2,
                Film::Copper(_) => 3,
                _ if is_part => 4,
                Film::Ink(_) | Film::Note => 3,
                _ => 6,
            };
            let size = size_of(mark.area);
            (away <= reach as f64).then_some(((away > 0.0, rank, size), mark.item))
        });
        let bodies = self.scene.bodies_at(point).filter_map(|(item, body)| {
            let is_seen = self.is_seen(*item) && self.is_picked(*item);
            is_seen.then_some(((false, 5, size_of(body.area())), *item))
        });
        near.chain(bodies).min().map(|(_, item)| item)
    }

    /// The items in the rectangle from `a` to `b`: those wholly inside, or,
    /// if `b` is left of `a`, those the rectangle touches. A group that is not
    /// wholly inside is not either.
    pub fn hit_box(&self, a: Point, b: Point) -> Vec<BoardItem> {
        let is_in = |item: &BoardItem| {
            let area = self.scene.area_of(*item);
            area.is_some_and(|area| is_in_box(area, a, b))
        };
        let inside: BTreeSet<BoardItem> = self.scene.items().filter(is_in).collect();
        let is_whole = |item: &BoardItem| b.x < a.x || !self.is_of_more(*item, &inside);
        let can_pick = |item: &BoardItem| self.is_seen(*item) && self.is_picked(*item);
        let items = inside.iter().copied();
        items
            .filter(|item| can_pick(item) && is_whole(item))
            .collect()
    }

    /// Moves what is selected, by whole steps of the grid.
    pub fn move_selection(&self, project: &Project, by: Point) -> Option<Step> {
        let by = snap(by, self.grid);
        if by == Point::default() {
            return None;
        }
        self.change("Move", project, Change::Move(by))
    }

    /// Lines up what is selected, or spreads it evenly. References go with
    /// their parts.
    pub fn arrange(&self, project: &Project, how: Arrangement) -> Option<Step> {
        // What is held is what the others are lined up with.
        let of_part = |item: &BoardItem| matches!(item, BoardItem::Caption(_));
        let items = self.selection.iter().filter(|item| !of_part(item));
        let framed = items.filter_map(|item| Some((*item, self.scene.area_of(*item)?)));
        let (items, areas): (Vec<BoardItem>, Vec<Area>) = framed.unzip();
        let mut moves = arrange(&areas, how);
        let held = items.iter().position(|item| self.is_held(*item));
        let is_spread = how.least() > 2;
        if let Some(held) = held.filter(|_| !is_spread) {
            let by = moves[held];
            for point in &mut moves {
                *point = Point {
                    x: point.x.saturating_sub(by.x),
                    y: point.y.saturating_sub(by.y),
                };
            }
        }
        let moves = items.into_iter().zip(moves);
        let moves = moves.filter(|(item, by)| *by != Point::default() && !self.is_held(*item));
        let changes = moves.map(|(item, by)| (item, Change::Move(by)));
        self.change_each(how.verb(), project, changes.collect())
    }

    /// Selects everything that has the same value, footprint or net as
    /// something that is selected.
    pub fn select_alike(&mut self, project: &Project, how: Alike) {
        let board = &project.board;
        let whole = whole(&project.schematic);
        let of = |id: Id| {
            let part = board.parts.get(&id);
            let symbol = || whole.schematic.symbols.get(&part?.symbol?);
            match how {
                Alike::Value => symbol().map(|symbol| &symbol.value),
                Alike::Footprint => part?.footprint.as_ref(),
                Alike::Net => (board.tracks.get(&id).and_then(|track| track.net.as_ref()))
                    .or_else(|| board.vias.get(&id)?.net.as_ref())
                    .or_else(|| board.zones.get(&id)?.net.as_ref()),
            }
        };
        let selected = self.selection.iter().filter_map(|item| of(item.id()?));
        let meant: BTreeSet<&String> = selected.collect();
        let ids = (board.parts.keys())
            .chain(board.tracks.keys())
            .chain(board.vias.keys())
            .chain(board.zones.keys());
        let alike = ids.filter(|id| of(**id).is_some_and(|word| meant.contains(word)));
        let alike = alike.map(|id| BoardItem::Object(*id));
        let alike: Vec<BoardItem> = alike.chain(self.selection.iter().copied()).collect();
        self.select(alike);
    }

    /// Whether an item is a part that is locked, and stays where it is.
    pub fn is_held(&self, item: BoardItem) -> bool {
        match item {
            BoardItem::Object(id) => {
                let part = self.seen.board.parts.get(&id);
                part.is_some_and(|part| part.locked)
            }
            _ => false,
        }
    }

    /// Whether something is selected, but nothing that can be moved.
    pub fn is_all_held(&self) -> bool {
        !self.selection.is_empty() && self.changing().next().is_none()
    }

    /// Locks the selected parts, or lets them go if all of them are locked.
    pub fn toggle_lock(&self, project: &Project) -> Option<Step> {
        let parts = self.selection.iter().filter_map(|item| match item {
            BoardItem::Object(id) => Some((*id, project.board.parts.get(id)?)),
            _ => None,
        });
        let parts: Vec<(Id, &Part)> = parts.collect();
        let locked = !parts.iter().all(|(_, part)| part.locked);
        let verb = if locked { "Lock" } else { "Unlock" };
        let what = match parts[..] {
            [] => return None,
            [(_, only)] => only.reference.clone(),
            _ => format!("{} parts", parts.len()),
        };
        let changed = parts.into_iter().filter(|(_, part)| part.locked != locked);
        let commands = changed.map(|(id, part)| {
            let part = Part {
                locked,
                ..part.clone()
            };
            Command::Replace(id, Object::Part(part))
        });
        Some(Step {
            name: format!("{verb} {what}"),
            commands: commands.collect(),
        })
    }

    /// Where something near a point is that can be measured from: the middle
    /// of a land, a via or a hole, the end of a track, or a corner of the
    /// board. Without one it is the point of the grid.
    pub fn spot(&self, project: &Project, at: Point, reach: i64) -> Point {
        let board = &project.board;
        let lines = board.outline.iter().chain(board.cuts.values());
        let corners = lines.flat_map(|line| line.corners.iter().map(|corner| corner.at));
        let holes = board.holes.values().map(|hole| hole.at);
        let near = corners.chain(holes).map(|spot| (distance(spot, at), spot));
        let near = near.filter(|(away, _)| *away <= reach as f64);
        match near.min_by(|a, b| a.0.total_cmp(&b.0)) {
            Some((_, spot)) => spot,
            None => self.target(at, reach, |_| true).at,
        }
    }

    /// Turns what is selected by a quarter counter-clockwise.
    pub fn rotate(&mut self, project: &Project) -> Option<Step> {
        let pivot = self.pivot(project);
        self.pivot = Some(pivot);
        self.change("Rotate", project, Change::Turn(pivot, 90_000))
    }

    /// Brings what is selected to the other side of the board.
    pub fn flip(&mut self, project: &Project) -> Option<Step> {
        let pivot = self.pivot(project);
        self.pivot = Some(pivot);
        self.change("Flip", project, Change::Flip(pivot))
    }

    /// Takes away what is selected.
    pub fn delete_selection(&self, project: &Project) -> Option<Step> {
        let board = &project.board;
        let commands = self
            .changing()
            .filter_map(|item| item::removed(board, item));
        let ids = self.changing().filter_map(BoardItem::id).collect();
        let commands = commands.chain(self.leaving(project, &ids));
        self.step("Delete", project, commands.collect())
    }

    /// Changes the values of an item, which `command` does.
    pub fn set(&self, project: &Project, item: BoardItem, command: Command) -> Option<Step> {
        let is_there = self.scene.has(item);
        is_there.then(|| Step {
            name: format!("Change {}", item::name(&project.board, item)),
            commands: vec![command],
        })
    }

    fn change(&self, verb: &str, project: &Project, change: Change) -> Option<Step> {
        let changes = self.changing().map(|item| (item, change));
        self.change_each(verb, project, changes.collect())
    }

    /// Changes each item in its own way. Tracks go along with them.
    fn change_each(
        &self,
        verb: &str,
        project: &Project,
        changes: Vec<(BoardItem, Change)>,
    ) -> Option<Step> {
        let board = &project.board;
        let moved = changes.iter();
        let moved = moved.filter_map(|(item, change)| Some((item.id()?, *change)));
        let trails = self.trails_of(board, &moved.collect());
        let changed = changes.into_iter();
        let changed = changed.filter_map(|(item, change)| item::changed(board, item, change));
        let commands = changed.chain(trail::commands(trails));
        self.step(verb, project, commands.collect())
    }

    /// What is selected, without what is locked and the references that go with
    /// their parts.
    fn changing(&self) -> impl Iterator<Item = BoardItem> {
        self.selection.iter().copied().filter(|item| match item {
            BoardItem::Caption(id) => !self.selection.contains(&BoardItem::Object(*id)),
            _ => !self.is_held(*item),
        })
    }

    /// Such as `Move R1` or `Delete 3 items`.
    fn step(&self, verb: &str, project: &Project, commands: Vec<Command>) -> Option<Step> {
        if commands.is_empty() {
            return None;
        }
        let mut items = self.changing();
        let what = match (items.next(), items.next()) {
            (Some(only), None) => item::name(&project.board, only),
            _ => format!("{} items", self.changing().count()),
        };
        Some(Step {
            name: format!("{verb} {what}"),
            commands,
        })
    }

    /// What the selection turns about: where a part alone is, or else the
    /// middle, on the grid.
    fn pivot(&self, project: &Project) -> Point {
        if let Some(pivot) = self.pivot {
            return pivot;
        }
        let mut items = self.changing();
        if let (Some(BoardItem::Object(id)), None) = (items.next(), items.next())
            && let Some(part) = project.board.parts.get(&id)
        {
            return part.at;
        }
        let areas = self.selection.iter();
        let areas = areas.filter_map(|item| self.scene.area_of(*item));
        let area = Area::around(areas.flat_map(|area| [area.from, area.to]));
        let Area { from, to } = area.unwrap_or_default();
        let middle = Point {
            x: from.x / 2 + to.x / 2,
            y: from.y / 2 + to.y / 2,
        };
        snap(middle, self.grid)
    }
}

/// How large a rectangle looks.
fn size_of(area: Area) -> i64 {
    (area.to.x - area.from.x).saturating_add(area.to.y - area.from.y)
}
