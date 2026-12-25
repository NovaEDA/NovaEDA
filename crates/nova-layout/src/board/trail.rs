//! Tracks that go along with the parts and the vias that they end at.

use std::collections::BTreeMap;

use nova_core::{Board, Command, Id, Object, Point, Project, Track};

use super::BoardEditor;
use super::item::Change;
use super::route::{bend, delta};
use crate::Owner;

/// The tracks that come in the place of each that goes along with something.
pub type Trails = BTreeMap<Id, Vec<Track>>;

impl BoardEditor {
    /// Whether tracks go along with what they end at when that is moved or
    /// turned.
    pub fn is_trailing(&self) -> bool {
        self.trailing
    }

    /// Lets tracks go along with what they end at, or stay where they are.
    pub fn set_trailing(&mut self, trailing: bool) {
        self.trailing = trailing;
    }

    /// The tracks that go along if what is selected is moved this far, as
    /// they are then. There are none for one that nothing is left of.
    pub fn trails(&self, project: &Project, by: Point) -> Trails {
        let changes = self.changing().filter_map(|item| item.id());
        let changes = changes.map(|id| (id, Change::Move(by))).collect();
        self.trails_of(&project.board, &changes)
    }

    /// The tracks that go along with each of these changes.
    pub(super) fn trails_of(&self, board: &Board, changes: &BTreeMap<Id, Change>) -> Trails {
        let metal = &self.scene.metal;
        let mut ends: BTreeMap<Id, [Option<Point>; 2]> = BTreeMap::new();
        for anchor in metal.copper.iter().filter(|_| self.trailing) {
            let (Owner::Land(id, _) | Owner::Via(id)) = anchor.owner else {
                continue;
            };
            let change = match changes.get(&id) {
                // On the other side a track could not reach a pad.
                None | Some(Change::Flip(_)) => continue,
                Some(change) => change,
            };
            for number in metal.copper_near(&anchor.blob.area(), 0) {
                let copper = &metal.copper[number];
                let Owner::Track(id) = copper.owner else {
                    continue;
                };
                let is_apart =
                    copper.net != anchor.net || copper.layers.common(anchor.layers).is_empty();
                if is_apart || changes.contains_key(&id) {
                    continue;
                }
                let Some(track) = board.tracks.get(&id) else {
                    continue;
                };
                let ends = ends.entry(id).or_default();
                for (end, at) in ends.iter_mut().zip([track.from, track.to]) {
                    if anchor.blob.distance(at) <= 0.0 {
                        *end = Some(change.point(at));
                    }
                }
            }
        }
        let trails = ends.into_iter().filter_map(|(id, ends)| {
            let track = board.tracks.get(&id)?;
            let led = match ends {
                [None, None] => return None,
                [Some(from), Some(to)] => vec![Track {
                    from,
                    to,
                    ..track.clone()
                }],
                [None, Some(to)] => led(track, track.from, track.to, to),
                [Some(from), None] => led(track, track.to, track.from, from),
            };
            let led = led.into_iter().filter(|track| track.from != track.to);
            Some((id, led.collect()))
        });
        trails.collect()
    }
}

/// What puts tracks in the place of others.
pub(super) fn commands(trails: Trails) -> impl Iterator<Item = Command> {
    trails.into_iter().flat_map(|(id, tracks)| {
        let mut tracks = tracks.into_iter().map(Object::Track);
        let first = match tracks.next() {
            Some(track) => Command::Replace(id, track),
            None => Command::Remove(id),
        };
        let rest = tracks.map(|track| Command::Add(Id::new_v4(), track));
        [first].into_iter().chain(rest).collect::<Vec<_>>()
    })
}

/// Tracks from where one stays to where its other end is now. They leave from
/// there as before, as far as that is along the grid or halfway between.
fn led(track: &Track, stays: Point, was: Point, is: Point) -> Vec<Track> {
    let way = delta(stays, was);
    let is_even = way.x == 0 || way.y == 0 || way.x.abs() == way.y.abs();
    let toward = |to: Point| {
        let Point { x, y } = delta(stays, to);
        (x.signum(), y.signum())
    };
    let bends = [true, false].map(|straight_first| bend(stays, is, straight_first));
    let as_before = bends
        .into_iter()
        .flatten()
        .find(|at| toward(*at) == toward(was));
    let bend = as_before.or(bends[0]).filter(|_| is_even);
    let piece = |from: Point, to: Point| Track {
        from,
        to,
        ..track.clone()
    };
    match bend {
        Some(bend) => vec![piece(stays, bend), piece(bend, is)],
        None => vec![piece(stays, is)],
    }
}
