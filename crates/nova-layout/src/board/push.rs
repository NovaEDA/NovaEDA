//! Moving tracks and vias out of the way of others.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use nova_core::{Barred, Command, Id, Object, Point, Project, Track, Via};

use super::room::{Form, Ground, Loose, Moved, Planned, Whom};
use super::route::{delta, hurdles_of, lines};
use super::trail::{self, Trails};
use super::walk::{Leg, Walk, heading, span_in};
use super::{BoardEditor, Scene};
use crate::{Blob, Layers, Owner};

/// How many tracks and vias are moved before it is given up.
const MOST_MOVES: usize = 150;

/// How many ways are tried for one track.
const MOST_TRIES: usize = 1_500;

/// How many ways are tried for a track and all that it pushes aside.
pub(super) const ALL_TRIES: usize = 10_000;

/// Over how many tracks a line is followed to each side.
const MOST_LINKS: usize = 100;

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

/// A track or a via, where it is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Piece {
    /// It is where the board has it.
    Placed(Owner),
    /// It is the one with this number in [`Moved::loose`].
    Loose(usize),
}

/// Something of the same net that touches a place.
struct Touch<'t> {
    /// Nothing for what cannot be moved, such as a land.
    piece: Option<Piece>,
    track: Option<Track>,
    blob: &'t Blob,
}

/// A track of a line.
#[derive(Debug, Clone)]
struct Link {
    piece: Piece,
    /// The track, from the beginning of the line to its end.
    track: Track,
    /// How far along the line it begins.
    start: i64,
}

impl Link {
    fn long(&self) -> i64 {
        long(self.track.from, self.track.to)
    }

    fn end(&self) -> i64 {
        self.start + self.long()
    }
}

/// Tracks that go on from each other, with nothing else where they meet.
#[derive(Debug, Clone, Default)]
struct Line {
    links: Vec<Link>,
    /// How far along the line something else is connected to it.
    pins: Vec<i64>,
}

/// How far it is along the axis on which it is further.
fn long(from: Point, to: Point) -> i64 {
    let Point { x, y } = delta(from, to);
    x.abs().max(y.abs())
}

/// The point this far along a line.
fn along(from: Point, to: Point, far: i64) -> Point {
    let way = delta(from, to);
    let long = i128::from(long(from, to).max(1));
    let part = |way: i64| (i128::from(way) * i128::from(far) / long) as i64;
    Point {
        x: from.x + part(way.x),
        y: from.y + part(way.y),
    }
}

impl Line {
    fn end(&self) -> i64 {
        self.links.last().map_or(0, Link::end)
    }

    /// The same from its end to its beginning.
    fn turned(mut self) -> Self {
        let end = self.end();
        self.links.reverse();
        for link in &mut self.links {
            std::mem::swap(&mut link.track.from, &mut link.track.to);
            link.start = end - link.end();
        }
        for pin in &mut self.pins {
            *pin = end - *pin;
        }
        self
    }

    /// The number of the track that is this far along. Where two meet it is
    /// the one that goes on, or with `before` the one that comes there.
    fn link_at(&self, far: i64, before: bool) -> usize {
        let is_past = |link: &Link| match before {
            true => link.end() < far,
            false => link.end() <= far,
        };
        let number = self.links.partition_point(is_past);
        number.min(self.links.len().saturating_sub(1))
    }

    fn at(&self, far: i64) -> Point {
        let link = &self.links[self.link_at(far, false)];
        match far - link.start {
            0 => link.track.from,
            far if far >= link.long() => link.track.to,
            far => along(link.track.from, link.track.to, far),
        }
    }

    fn pieces(&self) -> impl Iterator<Item = Piece> {
        self.links.iter().map(|link| link.piece)
    }
}

/// Those that cannot be moved out of the way.
type Stuck = BTreeSet<Id>;

/// Makes room for new copper.
struct Shove<'a> {
    editor: &'a BoardEditor,
    project: &'a Project,
    moved: Moved,
    /// The number of the next piece that is loose.
    next: usize,
    /// What others may have to make room for.
    queue: VecDeque<Planned>,
    moves: usize,
    /// How many ways can still be tried.
    left: &'a Cell<usize>,
}

impl BoardEditor {
    /// Moves tracks and vias out of the way of new copper, beginning with what
    /// was moved before. `left` is how many ways can be tried for that.
    ///
    /// # Errors
    ///
    /// Returns those that cannot be moved, which it has to go around.
    pub(super) fn shoved(
        &self,
        project: &Project,
        new: Vec<(Form, Planned)>,
        before: &Shoved,
        stuck: &Stuck,
        left: &Cell<usize>,
    ) -> Result<Shoved, Stuck> {
        let mut moved = self.moved(project, before);
        moved.stuck.clone_from(stuck);
        let mut shove = Shove {
            editor: self,
            project,
            next: moved.loose.len(),
            moved,
            queue: new.iter().map(|(_, planned)| planned.clone()).collect(),
            moves: 0,
            left,
        };
        for (form, planned) in new {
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

impl Scene {
    /// The copper of a track.
    pub(super) fn planned_track(&self, project: &Project, track: &Track) -> Planned {
        Planned {
            kind: Barred::Tracks,
            blob: Blob::line(track.from, track.to, track.width),
            drill: None,
            layers: Layers::only(&project.board, track.layer),
            net: track.net.as_deref().and_then(|net| self.metal.net(net)),
        }
    }

    /// The copper of a via.
    pub(super) fn planned_via(&self, project: &Project, via: &Via) -> Planned {
        Planned {
            kind: Barred::Vias,
            blob: Blob::dot(via.at, via.size / 2),
            drill: Some(Blob::dot(via.at, via.drill / 2)),
            layers: Layers::between(&project.board, via.from, via.to),
            net: via.net.as_deref().and_then(|net| self.metal.net(net)),
        }
    }
}

impl Shove<'_> {
    fn ground(&self, whom: Whom) -> Ground<'_> {
        Ground::with(&self.editor.scene, &self.moved, whom)
    }

    fn add(&mut self, owner: Option<Owner>, form: Form, planned: Planned, is_settled: bool) {
        let loose = Loose::new(&self.editor.scene, owner, form, planned, is_settled);
        self.moved.loose.insert(self.next, loose);
        self.next += 1;
    }

    /// Moves whatever is in the way until nothing is.
    fn make_room(&mut self) -> Result<(), Stuck> {
        while let Some(new) = self.queue.pop_front() {
            let is_there = |loose: &Loose| loose.planned.blob == new.blob;
            if !self.moved.loose.values().any(is_there) {
                // It was moved itself since then.
                continue;
            }
            while let Some(piece) = self.in_the_way(&new) {
                self.moves += 1;
                let id = self.owner(piece).map(Owner::id);
                if self.moves > MOST_MOVES || self.left.get() == 0 {
                    return Err(id.into_iter().collect());
                }
                match self.owner(piece) {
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
        let blockers = self.ground(Whom::All).blockers(new).into_iter();
        let pieces = blockers.filter_map(|blocker| {
            let owner = blocker.movable()?;
            let is_settled = |at: usize| self.moved.loose[&at].is_settled;
            let is_free = !self.moved.stuck.contains(&owner.id());
            (is_free && !blocker.loose.is_some_and(is_settled)).then(|| {
                let piece = blocker.loose.map_or(Piece::Placed(owner), Piece::Loose);
                (matches!(owner, Owner::Track(_)), piece)
            })
        });
        pieces.min().map(|(_, piece)| piece)
    }

    fn owner(&self, piece: Piece) -> Option<Owner> {
        match piece {
            Piece::Placed(owner) => Some(owner),
            Piece::Loose(at) => self.moved.loose.get(&at)?.owner,
        }
    }

    /// The track that a piece is now.
    fn track(&self, piece: Piece) -> Option<Track> {
        match piece {
            Piece::Placed(Owner::Track(id)) if !self.moved.gone.contains(&id) => {
                self.project.board.tracks.get(&id).cloned()
            }
            Piece::Placed(_) => None,
            Piece::Loose(at) => match &self.moved.loose.get(&at)?.form {
                Form::Track(track) => Some(track.clone()),
                Form::Via(_) => None,
            },
        }
    }

    /// All of the same net that touches a blob on some of its layers.
    fn touching(&self, planned: &Planned, blob: &Blob) -> Vec<Touch<'_>> {
        let metal = &self.editor.scene.metal;
        let near = metal.copper_near(&blob.area(), 0).into_iter();
        let placed = near.filter_map(|number| {
            let copper = &metal.copper[number];
            let piece = match copper.owner {
                owner @ (Owner::Track(id) | Owner::Via(id)) => {
                    if self.moved.gone.contains(&id) {
                        return None;
                    }
                    Some(Piece::Placed(owner))
                }
                _ => None,
            };
            let is_same = copper.net == planned.net;
            (is_same && !copper.layers.common(planned.layers).is_empty())
                .then_some((piece, &copper.blob))
        });
        let loose = self.moved.loose.iter().filter_map(|(at, loose)| {
            loose.owner?;
            let is_same = loose.planned.net == planned.net;
            (is_same && !loose.planned.layers.common(planned.layers).is_empty())
                .then_some((Some(Piece::Loose(*at)), &loose.planned.blob))
        });
        let touching = placed.chain(loose);
        let touching = touching.filter(|(_, other)| other.gap(blob).width <= 0.0);
        let touching = touching.map(|(piece, blob)| Touch {
            track: piece.and_then(|piece| self.track(piece)),
            piece,
            blob,
        });
        touching.collect()
    }

    /// The line that a track is a part of. It is not followed over `stop`.
    fn line(&self, piece: Piece, stop: Option<Point>) -> Option<Line> {
        let track = self.track(piece)?;
        let planned = self.editor.scene.planned_track(self.project, &track);
        let mut known = BTreeSet::from([piece]);
        let mut both = [Vec::new(), Vec::new()];
        for (ends, begin) in both.iter_mut().zip([track.to, track.from]) {
            let mut at = begin;
            while Some(at) != stop && ends.len() < MOST_LINKS {
                let touching = self.touching(&planned, &Blob::dot(at, 0));
                let mut others = touching.into_iter().filter(|touch| {
                    let known = |piece: &Piece| known.contains(piece);
                    !touch.piece.as_ref().is_some_and(known)
                });
                let (Some(only), None) = (others.next(), others.next()) else {
                    break;
                };
                let (Some(piece), Some(mut next)) = (only.piece, only.track) else {
                    break;
                };
                if next.to == at {
                    std::mem::swap(&mut next.from, &mut next.to);
                }
                if next.from != at || next.to == at {
                    break;
                }
                at = next.to;
                known.insert(piece);
                ends.push((piece, next));
            }
        }
        let [after, before] = both;
        let before = before.into_iter().rev().map(|(piece, mut track)| {
            std::mem::swap(&mut track.from, &mut track.to);
            (piece, track)
        });
        let mut line = Line::default();
        for (piece, track) in before.chain([(piece, track)]).chain(after) {
            let start = line.end();
            line.links.push(Link {
                piece,
                track,
                start,
            });
        }
        line.pins = self.pins(&line, &planned);
        Some(line)
    }

    /// Where something else is connected to a line.
    fn pins(&self, line: &Line, planned: &Planned) -> Vec<i64> {
        let known: BTreeSet<Piece> = line.pieces().collect();
        let mut pins = Vec::new();
        for link in &line.links {
            let Track {
                from, to, width, ..
            } = link.track;
            let own = Blob::line(from, to, width);
            let core = Blob::line(from, to, 0);
            let far = |at: Point| link.start + long(from, core.nearest_of_line(at));
            for touch in self.touching(planned, &own) {
                if touch.piece.is_some_and(|piece| known.contains(&piece)) {
                    continue;
                }
                let ends = touch.track.map(|track| [track.from, track.to]);
                let ends = ends.into_iter().flatten();
                let ends = ends.filter(|end| own.distance(*end) <= 0.0).map(far);
                let begins = [(from, link.start), (to, link.end())].into_iter();
                let begins = begins.filter(|(at, _)| touch.blob.distance(*at) <= 0.0);
                let before = pins.len();
                pins.extend(ends.chain(begins.map(|(_, far)| far)));
                if pins.len() == before {
                    // They cross, or it lies on the track.
                    pins.push(far(touch.blob.gap(&core).at));
                }
            }
        }
        pins.sort_unstable();
        pins.dedup();
        pins
    }

    /// The parts of a line that are too near to what stays where it is. Each
    /// has a bit more on both sides, so that there is room to turn.
    fn parts_in_the_way(&self, line: &Line) -> Vec<(i64, i64)> {
        let ground = self.ground(Whom::Settled);
        let mut parts: Vec<[i64; 4]> = Vec::new();
        for link in &line.links {
            let Track { from, to, .. } = link.track;
            let planned = self.editor.scene.planned_track(self.project, &link.track);
            for blocker in ground.blockers(&planned) {
                for (_, hurdle) in blocker.hurdles(&planned) {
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
        let own = || -> Stuck { self.owner(piece).map(Owner::id).into_iter().collect() };
        let line = self.line(piece, None).ok_or_else(own)?;
        let stuck: Stuck = (line.pieces())
            .filter_map(|piece| Some(self.owner(piece)?.id()))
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
            Piece::Loose(at) => match self.moved.loose.get(&at).map(|loose| &loose.form) {
                Some(Form::Via(via)) => Some(via.clone()),
                _ => None,
            },
            Piece::Placed(_) => self.project.board.vias.get(&id).cloned(),
        };
        let Some(via) = via else {
            return Err(stuck);
        };
        let planned = self.editor.scene.planned_via(self.project, &via);
        // The tracks that end at it.
        let mut ends = Vec::new();
        for touch in self.touching(&planned, &planned.blob) {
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
            let ground = self.ground(Whom::Firm);
            let probe = |points: &[Point]| {
                let planned = self.editor.scene.planned_via(self.project, &at(points[0]));
                hurdles_of(&ground, &[planned], points[0])
            };
            Walk::new(&probe).nearest(via.at)
        };
        let Some(place) = place else {
            return Err(stuck);
        };
        let way = long(via.at, place);
        let planned = self.editor.scene.planned_via(self.project, &at(place));
        match piece {
            Piece::Loose(at) => {
                self.moved.loose.remove(&at);
            }
            Piece::Placed(_) => {
                self.moved.gone.insert(id);
            }
        }
        self.queue.push_back(planned.clone());
        self.add(Some(Owner::Via(id)), Form::Via(at(place)), planned, true);
        for (piece, end) in ends {
            let line = self.line(piece, Some(end)).ok_or_else(|| stuck.clone())?;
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
            let ground = self.ground(Whom::Firm);
            let probe = |points: &[Point]| {
                let planned = lines(points).into_iter().map(|line| Planned {
                    blob: line.inflated(like.width / 2),
                    ..self.editor.scene.planned_track(self.project, &like)
                });
                hurdles_of(&ground, &planned.collect::<Vec<_>>(), points[0])
            };
            let mut walk = Walk::new(&probe);
            walk.most = MOST_TRIES.min(self.left.get());
            walk.straight_first = self.editor.straight_first;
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
        let owner = self.owner(line.links[first].piece)?;
        let links = links.to_vec();
        // What is left of the first and of the last track.
        let ends = [
            (&links[0], line.links[first].track.from, line.at(from)),
            (&links[links.len() - 1], end, line.links[last].track.to),
        ];
        let mut rests = Vec::new();
        for (link, from, to) in ends {
            let is_settled = match link.piece {
                Piece::Loose(at) => self.moved.loose[&at].is_settled,
                Piece::Placed(_) => false,
            };
            let track = Track {
                from,
                to,
                ..link.track.clone()
            };
            rests.push((self.owner(link.piece)?, track, is_settled));
        }
        for link in &links {
            match link.piece {
                Piece::Loose(at) => {
                    self.moved.loose.remove(&at);
                }
                Piece::Placed(owner) => {
                    self.moved.gone.insert(owner.id());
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
            let planned = self.editor.scene.planned_track(self.project, &track);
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
        let board = &self.project.board;
        for id in &self.moved.gone {
            if board.tracks.contains_key(id) {
                shoved.tracks.insert(*id, Vec::new());
            }
        }
        for loose in self.moved.loose.into_values() {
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
        shoved.tracks.retain(|id, tracks| {
            let (before, now) = (board.tracks.get(id), tracks.as_slice());
            !matches!((before, now), (Some(before), [now]) if is_same(before, now))
        });
        shoved
            .vias
            .retain(|id, via| board.vias.get(id) != Some(&*via));
        shoved
    }
}

/// Whether two tracks are the same, if one is from the other end.
fn is_same(one: &Track, two: &Track) -> bool {
    let turned = Track {
        from: two.to,
        to: two.from,
        ..two.clone()
    };
    one == two || *one == turned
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
