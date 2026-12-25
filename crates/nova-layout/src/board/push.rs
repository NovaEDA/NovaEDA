//! Moving tracks and vias out of the way of others.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use nova_core::{Command, Id, Object, Point, Project, Track, Via};

use super::BoardEditor;
use super::line::{Line, Link, Piece, Yard, long};
use super::room::{Form, Loose, Moved, Planned, Whom};
use super::route::{delta, hurdles_of, lines};
use super::trail::{self, Trails};
use super::walk::{Leg, Walk, heading, span_in};
use crate::Owner;

/// How many tracks and vias are moved before it is given up.
const MOST_MOVES: usize = 150;

/// How many ways are tried for one track.
const MOST_TRIES: usize = 1_500;

/// How many ways are tried for a track and all that it pushes aside.
pub(super) const ALL_TRIES: usize = 10_000;

/// The tracks and vias that were moved out of the way, and where they are now.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Shoved {
    pub tracks: Trails,
    pub vias: BTreeMap<Id, Via>,
}

impl Shoved {
    /// Those that are not any more where the board has them.
    pub(super) fn gone(&self) -> impl Iterator<Item = Id> {
        self.tracks.keys().chain(self.vias.keys()).copied()
    }

    /// What moves them on the board.
    pub(super) fn commands(self) -> impl Iterator<Item = Command> {
        let vias = self.vias.into_iter();
        let vias = vias.map(|(id, via)| Command::Replace(id, Object::Via(via)));
        trail::commands(self.tracks).chain(vias)
    }
}

/// Those that cannot be moved out of the way.
type Stuck = BTreeSet<Id>;

/// Makes room for new copper.
struct Shove<'a> {
    yard: Yard<'a>,
    /// The number of the next piece that is loose.
    next: usize,
    /// What others may have to make room for.
    queue: VecDeque<Planned>,
    moves: usize,
    /// How many ways can still be tried.
    left: &'a Cell<usize>,
}

impl BoardEditor {
    /// Moves tracks and vias out of the way of new copper on a board where some
    /// may have been moved before. `left` is how many ways can be tried for that.
    ///
    /// # Errors
    ///
    /// Returns those that cannot be moved, which it has to go around.
    pub(super) fn shoved(
        &self,
        project: &Project,
        new: Vec<(Form, Planned)>,
        moved: &Moved,
        left: &Cell<usize>,
    ) -> Result<Shoved, Stuck> {
        let mut shove = Shove {
            next: moved.loose.len(),
            yard: Yard {
                editor: self,
                project,
                moved: moved.clone(),
            },
            queue: new.iter().map(|(_, planned)| planned.clone()).collect(),
            moves: 0,
            left,
        };
        for (form, planned) in new {
            // What it is connected to stays, so that it still is.
            let joined = shove.yard.touching(&planned, &planned.blob);
            let joined = joined.into_iter().filter_map(|touch| touch.piece);
            let owners = joined.filter_map(|piece| shove.yard.owner(piece));
            let stuck: Vec<Id> = owners.map(Owner::id).collect();
            shove.yard.moved.stuck.extend(stuck);
            shove.add(None, form, planned, true);
        }
        shove.make_room()?;
        Ok(shove.done())
    }

    /// The board with these moved.
    pub(super) fn moved(&self, project: &Project, shoved: &Shoved) -> Moved {
        let scene = &self.scene;
        let tracks = shoved.tracks.iter().flat_map(|(id, tracks)| {
            tracks.iter().map(|track| {
                let planned = scene.planned_track(project, track);
                (Owner::Track(*id), Form::Track(track.clone()), planned)
            })
        });
        let vias = shoved.vias.iter().map(|(id, via)| {
            let planned = scene.planned_via(project, via);
            (Owner::Via(*id), Form::Via(via.clone()), planned)
        });
        let loose = tracks.chain(vias);
        let loose = loose.map(|(owner, form, planned)| {
            // It can be moved again.
            Loose::new(scene, Some(owner), form, planned, false)
        });
        Moved {
            gone: shoved.gone().collect(),
            loose: loose.enumerate().collect(),
            stuck: BTreeSet::new(),
        }
    }
}

impl Shove<'_> {
    fn add(&mut self, owner: Option<Owner>, form: Form, planned: Planned, is_settled: bool) {
        let loose = Loose::new(&self.yard.editor.scene, owner, form, planned, is_settled);
        self.yard.moved.loose.insert(self.next, loose);
        self.next += 1;
    }

    /// Moves whatever is in the way until nothing is.
    fn make_room(&mut self) -> Result<(), Stuck> {
        while let Some(new) = self.queue.pop_front() {
            let is_there = |loose: &Loose| loose.planned.blob == new.blob;
            if !self.yard.moved.loose.values().any(is_there) {
                // It was moved itself since then.
                continue;
            }
            while let Some(piece) = self.in_the_way(&new) {
                self.moves += 1;
                let id = self.yard.owner(piece).map(Owner::id);
                if self.moves > MOST_MOVES || self.left.get() == 0 {
                    return Err(id.into_iter().collect());
                }
                match self.yard.owner(piece) {
                    Some(Owner::Via(id)) => self.push_via(piece, id)?,
                    _ => self.push_track(piece)?,
                }
            }
        }
        Ok(())
    }

    /// Something that new copper is too near to and that can still be moved,
    /// vias first, as their tracks go with them.
    fn in_the_way(&self, new: &Planned) -> Option<Piece> {
        let blockers = self.yard.ground(Whom::All).blockers(new).into_iter();
        let pieces = blockers.filter_map(|blocker| {
            let owner = blocker.movable()?;
            let is_settled = |at: usize| self.yard.moved.loose[&at].is_settled;
            let is_free = !self.yard.moved.stuck.contains(&owner.id());
            (is_free && !blocker.loose.is_some_and(is_settled)).then(|| {
                let piece = blocker.loose.map_or(Piece::Placed(owner), Piece::Loose);
                (matches!(owner, Owner::Track(_)), piece)
            })
        });
        pieces.min().map(|(_, piece)| piece)
    }

    /// The parts of a line that are too near to what stays where it is. Each
    /// has a bit more on both sides, so that there is room to turn.
    fn parts_in_the_way(&self, line: &Line) -> Vec<(i64, i64)> {
        let ground = self.yard.ground(Whom::Settled);
        let mut parts: Vec<[i64; 4]> = Vec::new();
        for link in &line.links {
            let Track { from, to, .. } = link.track;
            let planned = self
                .yard
                .editor
                .scene
                .planned_track(self.yard.project, &link.track);
            for blocker in ground.blockers(&planned) {
                for (_, hurdle) in blocker.hurdles(&planned, 0) {
                    let Some((first, last)) = span_in(&hurdle, from, to) else {
                        continue;
                    };
                    let far = link.long() as f64;
                    let first = link.start + (first * far).floor() as i64;
                    let last = link.start + (last * far).ceil() as i64;
                    parts.push([first - blocker.away, first, last, last + blocker.away]);
                }
            }
        }
        parts.sort_unstable();
        let mut merged: Vec<[i64; 4]> = Vec::new();
        for part in parts {
            match merged.last_mut() {
                Some(before) if part[0] <= before[3] => {
                    before[1] = before[1].min(part[1]);
                    before[2] = before[2].max(part[2]);
                    before[3] = before[3].max(part[3]);
                }
                _ => merged.push(part),
            }
        }
        // What is connected to the line stays connected.
        let parts = merged.into_iter().map(|[from, first, last, to]| {
            let pins = line.pins.iter().copied();
            let before = pins.clone().filter(|pin| *pin <= first).max();
            let after = pins.filter(|pin| *pin >= last).min();
            (
                from.max(before.unwrap_or(0)).max(0),
                to.min(after.unwrap_or(i64::MAX)).min(line.end()),
            )
        });
        parts.collect()
    }

    /// Whether something is connected to a line between two places of it.
    fn is_pinned(line: &Line, from: i64, to: i64) -> bool {
        line.pins.iter().any(|pin| (from + 1..to).contains(pin))
    }

    /// Leads the line of a track around what it is too near to.
    fn push_track(&mut self, piece: Piece) -> Result<(), Stuck> {
        let own = || -> Stuck { self.yard.owner(piece).map(Owner::id).into_iter().collect() };
        let line = self.yard.line(piece, None).ok_or_else(own)?;
        let stuck: Stuck = (line.pieces())
            .filter_map(|piece| Some(self.yard.owner(piece)?.id()))
            .collect();
        let Some(link) = line.links.iter().find(|link| link.piece == piece) else {
            return Err(stuck);
        };
        let mut parts = self.parts_in_the_way(&line).into_iter();
        let part = parts.find(|(from, to)| *from <= link.end() && *to >= link.start);
        let Some((from, to)) = part else {
            return Err(stuck);
        };
        if Self::is_pinned(&line, from, to) {
            return Err(stuck);
        }
        let begin = line.at(from);
        self.lead(&line, begin, from, to).ok_or(stuck)
    }

    /// Puts a via where there is room, and its tracks with it.
    fn push_via(&mut self, piece: Piece, id: Id) -> Result<(), Stuck> {
        let stuck = Stuck::from([id]);
        let via = match piece {
            Piece::Loose(at) => match self.yard.moved.loose.get(&at).map(|loose| &loose.form) {
                Some(Form::Via(via)) => Some(via.clone()),
                _ => None,
            },
            Piece::Placed(_) => self.yard.project.board.vias.get(&id).cloned(),
        };
        let Some(via) = via else {
            return Err(stuck);
        };
        let planned = self.yard.editor.scene.planned_via(self.yard.project, &via);
        // The tracks that end at it.
        let mut ends = Vec::new();
        for touch in self.yard.touching(&planned, &planned.blob) {
            if touch.piece == Some(piece) {
                continue;
            }
            let (Some(own), Some(track)) = (touch.piece, touch.track) else {
                return Err(stuck);
            };
            let on = [track.from, track.to].map(|end| planned.blob.distance(end) <= 0.0);
            match on {
                [true, false] => ends.push((own, track.from)),
                [false, true] => ends.push((own, track.to)),
                _ => return Err(stuck),
            }
        }
        let at = |at: Point| Via { at, ..via.clone() };
        let place = {
            let ground = self.yard.ground(Whom::Firm);
            let probe = |points: &[Point]| {
                let planned = self
                    .yard
                    .editor
                    .scene
                    .planned_via(self.yard.project, &at(points[0]));
                hurdles_of(&ground, &[planned], points[0], 0)
            };
            Walk::new(&probe).nearest(via.at)
        };
        let Some(place) = place else {
            return Err(stuck);
        };
        let way = long(via.at, place);
        let planned = self
            .yard
            .editor
            .scene
            .planned_via(self.yard.project, &at(place));
        match piece {
            Piece::Loose(at) => {
                self.yard.moved.loose.remove(&at);
            }
            Piece::Placed(_) => {
                self.yard.moved.gone.insert(id);
            }
        }
        self.queue.push_back(planned.clone());
        self.add(Some(Owner::Via(id)), Form::Via(at(place)), planned, true);
        for (piece, end) in ends {
            let line = self
                .yard
                .line(piece, Some(end))
                .ok_or_else(|| stuck.clone())?;
            let line = match line.links.last() {
                Some(last) if last.track.to == end => line.turned(),
                _ => line,
            };
            // It turns where there is room for that, but before something else
            // is connected to it.
            let mut to = (2 * way + via.size / 2).min(line.end());
            for (first, last) in self.parts_in_the_way(&line) {
                if first <= to {
                    to = to.max(last);
                }
            }
            let pin = line.pins.iter().copied().find(|pin| *pin > 0);
            let to = to.min(pin.unwrap_or(i64::MAX));
            self.lead(&line, place, 0, to)
                .ok_or_else(|| stuck.clone())?;
        }
        Ok(())
    }

    /// Replaces a part of a line, which begins at a point now, by the shortest
    /// way there is.
    fn lead(&mut self, line: &Line, begin: Point, from: i64, to: i64) -> Option<()> {
        let (first, last) = (line.link_at(from, false), line.link_at(to, true));
        let last = last.max(first);
        let links = line.links.get(first..=last)?;
        let like = links.iter().map(|link| &link.track);
        let like = like.max_by_key(|track| track.width)?.clone();
        let end = line.at(to);
        let way = |link: &Link| heading(link.track.from, link.track.to);
        let legs = {
            let ground = self.yard.ground(Whom::Firm);
            let probe = |points: &[Point]| {
                let planned = lines(points).into_iter().map(|line| Planned {
                    blob: line.inflated(like.width / 2),
                    ..self
                        .yard
                        .editor
                        .scene
                        .planned_track(self.yard.project, &like)
                });
                hurdles_of(&ground, &planned.collect::<Vec<_>>(), points[0], 0)
            };
            let mut walk = Walk::new(&probe);
            walk.most = MOST_TRIES.min(self.left.get());
            walk.straight_first = self.yard.editor.straight_first;
            if begin == line.at(from) && from > 0 {
                walk.heading = way(&line.links[line.link_at(from, true)]);
            }
            if to < line.end() {
                walk.ending = way(&line.links[line.link_at(to, false)]);
            }
            let legs = walk.find(begin, end);
            self.left.set(self.left.get().saturating_sub(walk.tries));
            legs?
        };
        let mut points = vec![begin];
        for Leg { bend, to } in legs {
            points.extend(bend);
            points.push(to);
        }
        points.dedup();
        let owner = self.yard.owner(line.links[first].piece)?;
        let links = links.to_vec();
        // What is left of the first and of the last track.
        let ends = [
            (&links[0], line.links[first].track.from, line.at(from)),
            (&links[links.len() - 1], end, line.links[last].track.to),
        ];
        let mut rests = Vec::new();
        for (link, from, to) in ends {
            let is_settled = match link.piece {
                Piece::Loose(at) => self.yard.moved.loose[&at].is_settled,
                Piece::Placed(_) => false,
            };
            let track = Track {
                from,
                to,
                ..link.track.clone()
            };
            rests.push((self.yard.owner(link.piece)?, track, is_settled));
        }
        for link in &links {
            match link.piece {
                Piece::Loose(at) => {
                    self.yard.moved.loose.remove(&at);
                }
                Piece::Placed(owner) => {
                    self.yard.moved.gone.insert(owner.id());
                }
            }
        }
        let new = points.windows(2).map(|ends| Track {
            from: ends[0],
            to: ends[1],
            ..like.clone()
        });
        let new: Vec<_> = new.map(|track| (owner, track, true)).collect();
        for (number, (owner, track, is_settled)) in new.into_iter().chain(rests).enumerate() {
            if track.from == track.to {
                continue;
            }
            let planned = self
                .yard
                .editor
                .scene
                .planned_track(self.yard.project, &track);
            if number + 1 < points.len() {
                self.queue.push_back(planned.clone());
            }
            self.add(Some(owner), Form::Track(track), planned, is_settled);
        }
        Some(())
    }

    /// Everything that was moved. Tracks that go straight on are one.
    fn done(self) -> Shoved {
        let mut shoved = Shoved::default();
        let board = &self.yard.project.board;
        for id in &self.yard.moved.gone {
            if board.tracks.contains_key(id) {
                shoved.tracks.insert(*id, Vec::new());
            }
        }
        for loose in self.yard.moved.loose.into_values() {
            match (loose.owner, loose.form) {
                (Some(owner), Form::Track(track)) => {
                    shoved.tracks.entry(owner.id()).or_default().push(track);
                }
                (Some(owner), Form::Via(via)) => {
                    shoved.vias.insert(owner.id(), via);
                }
                (None, _) => {}
            }
        }
        for tracks in shoved.tracks.values_mut() {
            joined(tracks);
        }
        (shoved.tracks).retain(|id, tracks| !is_same(board.tracks.get(id), tracks));
        shoved
            .vias
            .retain(|id, via| board.vias.get(id) != Some(&*via));
        shoved
    }
}

/// Whether a track is still what it was, if only from its other end.
pub(super) fn is_same(before: Option<&Track>, now: &[Track]) -> bool {
    let (Some(before), [now]) = (before, now) else {
        return false;
    };
    let turned = Track {
        from: now.to,
        to: now.from,
        ..now.clone()
    };
    before == now || *before == turned
}

/// Makes one track of any two that go straight on from each other.
fn joined(tracks: &mut Vec<Track>) {
    let mut first = 0;
    while first < tracks.len() {
        let own = tracks[first].clone();
        let turned = Track {
            from: own.to,
            to: own.from,
            ..own.clone()
        };
        let next = tracks.iter().enumerate().find_map(|(number, other)| {
            let joins = |own: &Track, other: &Track| {
                (own.width, own.layer) == (other.width, other.layer)
                    && own.to == other.from
                    && is_straight(own.from, own.to, other.to)
            };
            let other_turned = Track {
                from: other.to,
                to: other.from,
                ..other.clone()
            };
            let pairs = [
                (&own, other),
                (&own, &other_turned),
                (&turned, other),
                (&turned, &other_turned),
            ];
            let pair = pairs.into_iter().find(|(own, other)| joins(own, other));
            let (own, other) = pair.filter(|_| number != first)?;
            Some((number, own.from, other.to))
        });
        match next {
            Some((number, from, to)) => {
                (tracks[first].from, tracks[first].to) = (from, to);
                tracks.remove(number);
                first = 0;
            }
            None => first += 1,
        }
    }
}

/// Whether a way over a point goes straight on there.
fn is_straight(from: Point, over: Point, to: Point) -> bool {
    let (one, two) = (delta(from, over), delta(over, to));
    let product = |a: i64, b: i64| i128::from(a) * i128::from(b);
    product(one.x, two.y) == product(one.y, two.x)
        && product(one.x, two.x) + product(one.y, two.y) > 0
}
