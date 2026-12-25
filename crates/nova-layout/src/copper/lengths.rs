//! How long the way is that a signal takes on a net.

use std::collections::BTreeMap;

use nova_core::{Board, Id, Project, distance};

use super::{Metal, Owner};

/// How long the tracks and the vias of a net are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NetLength {
    /// All its tracks, in nanometers.
    pub tracks: i64,
    /// How far its vias lead from one layer to another one, in nanometers.
    pub vias: i64,
}

impl NetLength {
    /// Tracks and vias.
    pub fn total(self) -> i64 {
        self.tracks + self.vias
    }
}

/// How long all nets of the board of a design are that have a track or a via,
/// by their names.
///
/// # Examples
///
/// ```
/// use nova_core::{Id, Point, Project, Track};
///
/// let mut project = Project::default();
/// let track = Track {
///     to: Point { x: 5_000_000, y: 0 },
///     net: Some("CLK".to_string()),
///     ..Track::default()
/// };
/// project.board.tracks.insert(Id::new_v4(), track);
/// assert_eq!(nova_layout::net_lengths(&project)["CLK"].total(), 5_000_000);
/// ```
pub fn net_lengths(project: &Project) -> BTreeMap<String, NetLength> {
    let metal = Metal::new(project);
    let lengths = metal.lengths(project);
    let named = lengths
        .into_iter()
        .map(|(net, length)| (metal.nets[net as usize].clone(), length));
    named.collect()
}

impl Metal {
    /// How long the nets are, by their numbers. Those without tracks and vias
    /// are left out.
    pub fn lengths(&self, project: &Project) -> BTreeMap<u32, NetLength> {
        self.measured(project, |_| true)
    }

    /// How long a net is.
    pub fn length(&self, project: &Project, net: u32) -> NetLength {
        let lengths = self.measured(project, |other| other == net);
        lengths.get(&net).copied().unwrap_or_default()
    }

    fn measured(
        &self,
        project: &Project,
        is_wanted: impl Fn(u32) -> bool,
    ) -> BTreeMap<u32, NetLength> {
        let board = &project.board;
        let mut tracks: BTreeMap<u32, f64> = BTreeMap::new();
        let mut vias: BTreeMap<u32, i64> = BTreeMap::new();
        for (number, copper) in self.copper.iter().enumerate() {
            let Some(net) = copper.net.filter(|net| is_wanted(*net)) else {
                continue;
            };
            match copper.owner {
                Owner::Track(id) => {
                    let track = &board.tracks[&id];
                    *tracks.entry(net).or_default() += distance(track.from, track.to);
                }
                Owner::Via(id) => {
                    *vias.entry(net).or_default() += self.via_height(board, number, id);
                }
                _ => {}
            }
        }
        let mut lengths: BTreeMap<u32, NetLength> = BTreeMap::new();
        for (net, length) in tracks {
            lengths.entry(net).or_default().tracks = length.round() as i64;
        }
        for (net, length) in vias {
            lengths.entry(net).or_default().vias = length;
        }
        lengths
    }

    /// How far a signal goes through a via: from the first to the last layer
    /// where something of its net is at it.
    fn via_height(&self, board: &Board, number: usize, id: Id) -> i64 {
        let via = &self.copper[number];
        let mut used: Option<(usize, usize)> = None;
        for other in self.copper_near(&via.blob.area(), 0) {
            let other = &self.copper[other];
            let layers = other.layers.common(via.layers);
            // What goes through all layers itself says nothing.
            let is_through = layers == via.layers && layers.ends().is_some_and(|(a, b)| a != b);
            if other.owner == Owner::Via(id) || other.net != via.net || is_through {
                continue;
            }
            if let Some((first, last)) = layers.ends()
                && other.blob.gap(&via.blob).width <= 0.0
            {
                let (known_first, known_last) = used.unwrap_or((first, last));
                used = Some((known_first.min(first), known_last.max(last)));
            }
        }
        let steps = i64::from(board.layers.max(2)) - 1;
        let crossed = used.map_or(0, |(first, last)| (last - first) as i64);
        board.rules.making.thickness * crossed / steps
    }
}
