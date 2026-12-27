//! The copper of a board: every piece of it with its net and layers, how the
//! zones are filled, and what is not yet connected.

mod coast;
mod demand;
mod drops;
mod fill;
mod hatch;
mod lengths;
mod links;

use std::collections::{BTreeMap, HashMap};

use nova_core::{
    Area, Board, Contour, Footprint, Id, Ink, Joint, LandKind, Layer, Part, Plane, Project,
    Quantity,
};

use crate::draw::ink_figure;
use crate::letters::{letters_blob, letters_on};
use crate::shape::{Tree, grown};
use crate::{Blob, Figure, Place, drill, land as land_copper};

pub(crate) use coast::Coast;
use demand::Cases;
pub use demand::{By, Demand};
pub(crate) use demand::{Case, Demands, Pair};
pub(crate) use fill::spokes_of;
pub use fill::{Fill, Filler, fill};
pub use lengths::{NetLength, net_lengths};
pub use links::{Air, Links};

/// Which layers of a board something is on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Layers(u32);

impl Layers {
    /// All layers of a board.
    pub fn all(board: &Board) -> Self {
        Layers(u32::MAX >> (32 - u32::from(board.layers.clamp(1, Board::MOST_LAYERS))))
    }

    /// Those from one layer to another one. What the board does not have is
    /// left out.
    pub fn between(board: &Board, from: Layer, to: Layer) -> Self {
        let layers = board.copper().enumerate();
        let within = layers.filter(|(_, layer)| (from..=to).contains(layer));
        Layers(within.fold(0, |bits, (number, _)| bits | 1 << number))
    }

    /// Some of them. What the board does not have is left out.
    pub fn of<'l>(board: &Board, layers: impl IntoIterator<Item = &'l Layer>) -> Self {
        let layers = layers.into_iter().map(|layer| Layers::only(board, *layer));
        Layers(layers.fold(0, |bits, layer| bits | layer.0))
    }

    /// Only this layer, or none if the board does not have it.
    pub fn only(board: &Board, layer: Layer) -> Self {
        Layers::between(board, layer, layer)
    }

    /// Those that both have.
    pub fn common(self, other: Layers) -> Self {
        Layers(self.0 & other.0)
    }

    /// The numbers of the first and of the last one, counted from the front.
    pub fn ends(self) -> Option<(usize, usize)> {
        let last = self.0.checked_ilog2()?;
        Some((self.0.trailing_zeros() as usize, last as usize))
    }

    /// Whether there are none.
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether the layer with this number, counted from the front, is one.
    pub fn has(self, number: usize) -> bool {
        number < 32 && self.0 & 1 << number != 0
    }
}

/// What a piece of copper or a hole belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Owner {
    /// A land of a part, by its place in the footprint.
    Land(Id, usize),
    /// A track.
    Track(Id),
    /// A via.
    Via(Id),
    /// Something drawn in copper.
    Drawing(Id),
    /// A zone.
    Zone(Id),
    /// A hole of a part that has no copper, by its place in the footprint.
    PartHole(Id, usize),
    /// A hole of the board.
    Hole(Id),
}

impl Owner {
    /// The object of the board that it is, or that it is a part of.
    pub fn id(self) -> Id {
        match self {
            Owner::Land(id, _)
            | Owner::Track(id)
            | Owner::Via(id)
            | Owner::Drawing(id)
            | Owner::Zone(id)
            | Owner::PartHole(id, _)
            | Owner::Hole(id) => id,
        }
    }

    /// What it is called for the user, such as `R1.2 (GND)` or `track (GND)`.
    pub fn name(self, project: &Project) -> String {
        let board = &project.board;
        let part = |id: Id| board.parts.get(&id);
        let (what, net) = match self {
            Owner::Land(id, at) => {
                let footprint = part(id).and_then(|part| part.footprint.as_deref());
                let footprint = footprint.and_then(|name| project.libraries.footprint(name));
                let land = footprint.and_then(|footprint| footprint.lands.get(at));
                let number = land.map_or("", |land| &land.number);
                let reference = part(id).map_or("", |part| &part.reference);
                let what = match number {
                    "" => format!("a pad of {reference}"),
                    number => format!("{reference}.{number}"),
                };
                (what, part(id).and_then(|part| part.nets.get(number)))
            }
            Owner::PartHole(id, _) => {
                let reference = part(id).map_or("", |part| &part.reference);
                (format!("a hole of {reference}"), None)
            }
            Owner::Track(id) => {
                let net = board.tracks.get(&id).and_then(|track| track.net.as_ref());
                ("track".to_string(), net)
            }
            Owner::Via(id) => {
                let net = board.vias.get(&id).and_then(|via| via.net.as_ref());
                ("via".to_string(), net)
            }
            Owner::Drawing(id) => {
                let drawing = board.drawings.get(&id);
                let net = drawing.and_then(|drawing| drawing.net.as_ref());
                ("copper drawing".to_string(), net)
            }
            Owner::Zone(id) => {
                let net = board.zones.get(&id).and_then(|zone| zone.net.as_ref());
                ("zone".to_string(), net)
            }
            Owner::Hole(_) => ("hole".to_string(), None),
        };
        match net {
            Some(net) => format!("{what} ({net})"),
            None => what,
        }
    }
}

/// A piece of copper, without that of zones.
#[derive(Debug, Clone, PartialEq)]
pub struct Copper {
    /// What it belongs to.
    pub owner: Owner,
    /// The layers it is on.
    pub layers: Layers,
    /// Its net, by the number in [`Metal::nets`].
    pub net: Option<u32>,
    /// Its form.
    pub blob: Blob,
}

/// A hole.
#[derive(Debug, Clone, PartialEq)]
pub struct Bore {
    /// What it belongs to.
    pub owner: Owner,
    /// The layers it goes through.
    pub layers: Layers,
    /// Whether there is copper in it, which connects its layers.
    pub is_plated: bool,
    /// The net of that copper.
    pub net: Option<u32>,
    /// Its form.
    pub blob: Blob,
}

/// All copper of a board but that of zones, and all holes.
#[derive(Debug, Clone, Default)]
pub struct Metal {
    /// The names of the nets.
    pub nets: Vec<String>,
    /// The layers of the board from the front to the back.
    layers: Vec<Layer>,
    /// The copper.
    pub copper: Vec<Copper>,
    /// The holes.
    pub bores: Vec<Bore>,
    /// The teardrops, each with the track that it is a part of. They are where
    /// everything else leaves room for them.
    pub drops: Vec<Copper>,
    /// The numbers of the copper of those tracks.
    drop_tracks: Vec<u32>,
    drop_tree: Tree,
    demands: Demands,
    /// What the rules ask, and which of that is for each piece of copper, each
    /// hole and each zone.
    cases: Vec<Case>,
    copper_cases: Vec<u32>,
    bore_cases: Vec<u32>,
    zone_cases: BTreeMap<Id, u32>,
    /// The most that any two pieces of copper have to stay apart.
    most_clearance: i64,
    copper_tree: Tree,
    bore_tree: Tree,
}

/// Nets by their names, as they are met.
#[derive(Default)]
struct Nets<'p> {
    names: Vec<&'p str>,
    numbers: HashMap<&'p str, u32>,
}

impl<'p> Nets<'p> {
    fn number(&mut self, net: Option<&'p String>) -> Option<u32> {
        let name = net?.as_str();
        let next = self.names.len() as u32;
        let number = *self.numbers.entry(name).or_insert(next);
        if number == next {
            self.names.push(name);
        }
        Some(number)
    }
}

/// The copper and the holes of a board, as they are found.
#[derive(Default)]
struct Found<'p> {
    nets: Nets<'p>,
    copper: Vec<Copper>,
    bores: Vec<Bore>,
}

impl<'p> Found<'p> {
    fn of(project: &'p Project) -> Self {
        let mut found = Found::default();
        found.add_parts(project);
        found.add_tracks(&project.board);
        found.add_vias(&project.board);
        found.add_drawings(&project.board);
        found.add_holes(&project.board);
        found
    }

    fn add_parts(&mut self, project: &'p Project) {
        let board = &project.board;
        // Many parts share a footprint, which is then looked up once.
        let mut known: HashMap<&str, Option<&Footprint>> = HashMap::new();
        for (id, part) in &board.parts {
            let Some(name) = part.footprint.as_deref() else {
                continue;
            };
            let footprint = known
                .entry(name)
                .or_insert_with(|| project.libraries.footprint(name));
            if let Some(footprint) = footprint {
                self.add_part(board, *id, part, footprint);
            }
        }
    }

    fn add_part(&mut self, board: &Board, id: Id, part: &'p Part, footprint: &Footprint) {
        let place = Place::from(part);
        for (number, land) in footprint.lands.iter().enumerate() {
            let owner = Owner::Land(id, number);
            let net = self.nets.number(part.nets.get(&land.number));
            let layers = match land.kind {
                LandKind::Smd => Layers::only(board, part.side.into()),
                LandKind::Back => Layers::only(board, part.side.other().into()),
                LandKind::Thru => Layers::all(board),
            };
            self.copper.push(Copper {
                owner,
                layers,
                net,
                blob: land_copper(land, &place),
            });
            self.bores.extend(land.drill.map(|size| Bore {
                owner,
                layers: Layers::all(board),
                is_plated: true,
                net,
                blob: drill(land.at, land.turn, size, &place),
            }));
        }
        for (number, hole) in footprint.holes.iter().enumerate() {
            self.bores.push(Bore {
                owner: Owner::PartHole(id, number),
                layers: Layers::all(board),
                is_plated: false,
                net: None,
                blob: drill(hole.at, hole.turn, hole.drill, &place),
            });
        }
    }

    fn add_tracks(&mut self, board: &'p Board) {
        for (id, track) in &board.tracks {
            self.copper.push(Copper {
                owner: Owner::Track(*id),
                layers: Layers::only(board, track.layer),
                net: self.nets.number(track.net.as_ref()),
                blob: Blob::line(track.from, track.to, track.width),
            });
        }
    }

    fn add_vias(&mut self, board: &'p Board) {
        for (id, via) in &board.vias {
            let (owner, net) = (Owner::Via(*id), self.nets.number(via.net.as_ref()));
            let layers = Layers::between(board, via.from, via.to);
            self.copper.push(Copper {
                owner,
                layers,
                net,
                blob: Blob::dot(via.at, via.size / 2),
            });
            self.bores.push(Bore {
                owner,
                layers,
                is_plated: true,
                net,
                blob: Blob::dot(via.at, via.drill / 2),
            });
        }
    }

    fn add_drawings(&mut self, board: &'p Board) {
        for (id, drawing) in &board.drawings {
            let Plane::Copper(layer) = drawing.plane else {
                continue;
            };
            let net = self.nets.number(drawing.net.as_ref());
            let blobs = ink_copper(&drawing.ink, layer);
            self.copper.extend(blobs.map(|blob| Copper {
                owner: Owner::Drawing(*id),
                layers: Layers::only(board, layer),
                net,
                blob,
            }));
        }
    }

    fn add_holes(&mut self, board: &Board) {
        for (id, hole) in &board.holes {
            self.bores.push(Bore {
                owner: Owner::Hole(*id),
                layers: Layers::all(board),
                is_plated: false,
                net: None,
                blob: drill(hole.at, hole.turn, hole.drill, &Place::LIBRARY),
            });
        }
    }
}

/// A tree of the areas of these forms.
fn tree_of<'b>(blobs: impl Iterator<Item = &'b Blob>) -> Tree {
    let areas: Vec<Area> = blobs.map(Blob::area).collect();
    Tree::new(&areas)
}

impl Metal {
    /// The copper and the holes of the board of a design. Parts whose
    /// footprint no library has bring none.
    pub fn new(project: &Project) -> Self {
        let board = &project.board;
        let Found {
            mut nets,
            copper,
            bores,
        } = Found::of(project);
        let zones: Vec<_> = (board.zones.iter())
            .map(|(id, zone)| (*id, zone, nets.number(zone.net.as_ref())))
            .collect();

        let demands = Demands::new(board, &nets.names);
        let mut cases = Cases::new(&demands, project, &nets.names);
        let copper_cases = (copper.iter())
            .map(|copper| cases.number(copper.owner, copper.net, &copper.blob, copper.layers))
            .collect();
        let bore_cases = (bores.iter())
            .map(|bore| cases.number(bore.owner, bore.net, &bore.blob, bore.layers))
            .collect();
        let zone_cases = zones.into_iter().map(|(id, zone, net)| {
            let (around, layers) = (zone.contour.points(), Layers::of(board, &zone.layers));
            let case = cases.number(Owner::Zone(id), net, &Blob::polygon(around), layers);
            (id, case)
        });
        let zone_cases = zone_cases.collect();
        let cases = cases.all;
        let most_clearance = (cases.iter())
            .map(|case| demands.clearance_of(case))
            .chain([Quantity::Clearance, Quantity::PairGap].map(|quantity| demands.most(quantity)))
            .fold(0, i64::max);
        let mut metal = Metal {
            cases,
            copper_cases,
            bore_cases,
            zone_cases,
            most_clearance,
            demands,
            layers: board.copper().collect(),
            nets: nets.names.into_iter().map(String::from).collect(),
            copper_tree: tree_of(copper.iter().map(|copper| &copper.blob)),
            bore_tree: tree_of(bores.iter().map(|bore| &bore.blob)),
            copper,
            bores,
            drops: Vec::new(),
            drop_tracks: Vec::new(),
            drop_tree: Tree::default(),
        };
        metal.add_drops(board);
        metal
    }

    /// The number of a net.
    pub fn net(&self, name: &str) -> Option<u32> {
        let number = self.nets.iter().position(|net| net == name);
        number.map(|number| number as u32)
    }

    /// The number of a layer, counted from the front.
    pub fn layer_number(&self, layer: Layer) -> usize {
        let number = self.layers.iter().position(|known| *known == layer);
        number.unwrap_or(usize::MAX)
    }

    /// The rules of the board.
    pub(crate) fn demands(&self) -> &Demands {
        &self.demands
    }

    /// What the rules ask about a piece of copper, by its number.
    pub(crate) fn copper_case(&self, number: usize) -> &Case {
        &self.cases[self.copper_cases[number] as usize]
    }

    /// What the rules ask about a hole, by its number.
    pub(crate) fn bore_case(&self, number: usize) -> &Case {
        &self.cases[self.bore_cases[number] as usize]
    }

    /// What the rules ask about a zone.
    pub(crate) fn zone_case(&self, zone: Id) -> &Case {
        &self.cases[self.zone_cases[&zone] as usize]
    }

    /// The most that any two pieces of copper have to stay apart.
    pub fn most_clearance(&self) -> i64 {
        self.most_clearance
    }

    /// The numbers of the copper whose surroundings, up to `beyond`, touch an
    /// area.
    pub fn copper_near(&self, area: &Area, beyond: i64) -> Vec<usize> {
        in_area(&self.copper_tree, area, beyond)
    }

    /// The numbers of the copper that may be within `beyond` of a blob.
    pub(crate) fn copper_by(&self, blob: &Blob, beyond: i64) -> Vec<usize> {
        near(&self.copper_tree, blob, beyond)
    }

    /// The numbers of the holes that may be within `beyond` of a blob.
    pub(crate) fn bores_by(&self, blob: &Blob, beyond: i64) -> Vec<usize> {
        near(&self.bore_tree, blob, beyond)
    }

    /// The numbers of the holes whose surroundings, up to `beyond`, touch an
    /// area.
    pub fn bores_near(&self, area: &Area, beyond: i64) -> Vec<usize> {
        in_area(&self.bore_tree, area, beyond)
    }
}

fn in_area(tree: &Tree, area: &Area, beyond: i64) -> Vec<usize> {
    let mut found = Vec::new();
    tree.near(&grown(*area, beyond), |number| found.push(number));
    // So that nothing depends on how the tree was made.
    found.sort_unstable();
    found
}

/// The numbers of what may be within `beyond` of a blob.
pub(crate) fn near(tree: &Tree, blob: &Blob, beyond: i64) -> Vec<usize> {
    let [from, to] = blob.core[..] else {
        return in_area(tree, &blob.area(), beyond);
    };
    let mut found = Vec::new();
    let beyond = beyond.saturating_add(blob.radius);
    tree.near_line(from, to, beyond, |number| found.push(number));
    found.sort_unstable();
    found
}

/// Whether two pieces of copper are to be connected.
pub(crate) fn is_same_net(a: Option<u32>, b: Option<u32>) -> bool {
    a.is_some() && a == b
}

/// What is drawn in copper. A text counts as all of the rectangle around it.
fn ink_copper(ink: &Ink, layer: Layer) -> impl Iterator<Item = Blob> {
    let blobs = match ink_figure(ink, &Place::LIBRARY) {
        Figure::Letters { text, width, .. } => {
            let side = layer.side().unwrap_or_default();
            vec![letters_blob(&text, width, side)]
        }
        figure => figure_blobs(&figure),
    };
    blobs.into_iter()
}

/// What a figure is made of.
pub(crate) fn figure_blobs(figure: &Figure) -> Vec<Blob> {
    match figure {
        Figure::Blob(blob) => vec![blob.clone()],
        Figure::Path {
            points,
            closed,
            filled,
            width,
        } => {
            if *filled {
                return vec![Blob {
                    core: points.clone(),
                    radius: width / 2,
                }];
            }
            let back = points.last().copied().zip(points.first().copied());
            let lines = points.windows(2).map(|ends| (ends[0], ends[1]));
            let lines = lines.chain(back.filter(|_| *closed));
            lines
                .map(|(from, to)| Blob::line(from, to, *width))
                .collect()
        }
        Figure::Text(text) => vec![Blob::polygon(text.corners().to_vec())],
        Figure::Letters { text, width, side } => {
            let lines = letters_on(text, *side);
            (lines.iter().flat_map(|line| line.windows(2)))
                .map(|ends| Blob::line(ends[0], ends[1], *width))
                .collect()
        }
    }
}

/// The straight lines that a board is cut along.
pub(crate) fn edge_lines(board: &Board) -> Vec<(Option<Id>, Blob)> {
    let lines = board.edges().flat_map(|(id, contour)| {
        sides_of(contour).map(move |(from, to)| (id, Blob::line(from, to, 0)))
    });
    lines.collect()
}

/// The straight lines around a contour.
pub(crate) fn sides_of(
    contour: &Contour,
) -> impl Iterator<Item = (nova_core::Point, nova_core::Point)> + use<> {
    let points = contour.points();
    let count = if points.len() < 2 { 0 } else { points.len() };
    (0..count).map(move |at| (points[at], points[(at + 1) % points.len()]))
}

/// How a zone goes to a land, which a rule can say otherwise.
pub(crate) fn joint_of(joint: Joint, owner: Owner) -> Joint {
    match owner {
        Owner::Land(..) => joint,
        // Nothing is soldered to the others.
        _ => Joint::Solid,
    }
}
