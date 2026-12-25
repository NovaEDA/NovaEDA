//! Bending tracks, so that a net is as long as it should be.

use std::collections::{BTreeMap, BTreeSet};

use nova_core::units::format_mm;
use nova_core::{Barred, Id, Point, Project, Track, distance};

use super::goals::total;
use super::lanes::Lanes;
use super::line::{Line, Piece, Yard};
use super::meander::{Bends, Bump, Frame, gain};
use super::push::Shoved;
use super::room::{Ground, Moved, Planned, Whom};
use super::{BoardEditor, Preview, Step};
use crate::check::SLACK;
use crate::{Blob, Layers, Owner, track_mark};

/// How far bends go out to a side, if nothing else is wanted.
const HEIGHT: i64 = 1_000_000;

/// How often a height is halved until it is known how far there is room.
const HALVES: usize = 10;

/// What is said where there is no track.
const NO_TRACK: &str = "There is no track here";

/// How tracks are bent to make a net longer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tuning {
    /// How long the net becomes, if not as the rules say.
    pub target: Option<i64>,
    /// How far bends go out to a side at most.
    pub height: i64,
    /// How far they stay from each other. Without this it is twice as far as
    /// the track is wide.
    pub gap: Option<i64>,
    /// Whether they are all on one side.
    pub is_one_sided: bool,
    /// Whether the nets of a pair are bent each by itself, and not together.
    pub is_alone: bool,
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning {
            target: None,
            height: HEIGHT,
            gap: None,
            is_one_sided: false,
            is_alone: false,
        }
    }
}

/// What is to become longer.
struct Aim {
    /// The name of the net, or of the signal of a pair.
    name: String,
    /// The net of the track, and the other one of its pair if both become
    /// longer.
    nets: Vec<u32>,
    length: i64,
    target: Option<i64>,
}

impl Aim {
    /// How long it is when it is longer by this, and how long it should be.
    fn note(&self, gained: f64) -> String {
        // Nobody wants to read about single nanometers.
        let show = |length: i64| format_mm((length + 500).div_euclid(1_000) * 1_000);
        let length = show(self.length + gained.round() as i64);
        match self.target {
            Some(target) => format!("{}: {length} of {}", self.name, show(target)),
            None => format!("{}: {length}", self.name),
        }
    }

    /// By how much it has to become longer.
    ///
    /// # Errors
    ///
    /// Says why it does not have to.
    fn missing(&self) -> Result<f64, String> {
        let Some(target) = self.target else {
            return Err(format!("No rule says that {} should be longer", self.name));
        };
        let missing = (target - self.length) as f64;
        if missing <= SLACK {
            let note = self.note(0.0);
            let lengths = note.strip_prefix(&*self.name).unwrap_or(&note);
            return Err(format!("{} is long enough{lengths}", self.name));
        }
        Ok(missing)
    }
}

/// A straight part of what is bent: a track, or two side by side.
struct Stretch {
    frame: Frame,
    bends: Bends,
    /// How far bends stay from each other and from their own net.
    gap: i64,
    /// Where it can be bent.
    span: [i64; 2],
    /// Where something else is connected to it.
    pins: Vec<i64>,
    /// The tracks, in the order of the lines next to each other. They lead
    /// the way that the frame does.
    tracks: Vec<(Id, Track)>,
    /// The board without them.
    moved: Moved,
    bumps: Vec<Bump>,
}

impl Stretch {
    /// A track of a line, which can be bent between two places.
    fn new((id, track): (Id, Track), line: &Line, frame: Frame, span: [i64; 2], gap: i64) -> Self {
        let pins = line.pins.iter().map(|pin| frame.beside(line.at(*pin)).x);
        Stretch {
            bends: Bends {
                apart: frame.steps(track.width + gap),
                lanes: None,
            },
            gap,
            frame,
            span,
            pins: pins.collect(),
            moved: without([id]),
            tracks: vec![(id, track)],
            bumps: Vec::new(),
        }
    }

    /// This track together with one of the other net, as far as they are side
    /// by side and not farther than `most` from each other.
    fn with(
        &self,
        (other_id, mut beside): (Id, Track),
        line_of: impl Fn(Id) -> Option<Line>,
        gap: i64,
        most: i64,
    ) -> Option<Self> {
        let frame = self.frame;
        let (id, track) = self.tracks.first()?;
        let [mut a, mut b] = [beside.from, beside.to].map(|at| frame.beside(at));
        if a.x > b.x {
            std::mem::swap(&mut a, &mut b);
            std::mem::swap(&mut beside.from, &mut beside.to);
        }
        let span = [self.span[0].max(a.x), self.span[1].min(b.x)];
        let is_parallel = (a.y - b.y).abs() <= 2 && a.y != 0;
        let apart = a.y.abs();
        if !is_parallel || span[0] >= span[1] || apart > frame.steps(most) {
            return None;
        }
        let line = line_of(other_id)?;
        let lanes = Lanes::new(apart);
        let pins = line.pins.iter().map(|pin| frame.beside(line.at(*pin)).x);
        let own = (*id, track.clone());
        Some(Stretch {
            bends: Bends {
                apart: apart + frame.steps(track.width.max(beside.width) + gap),
                lanes: Some(lanes),
            },
            gap,
            frame: frame.moved(a.y.signum() * lanes.away),
            span,
            pins: pins.chain(self.pins.iter().copied()).collect(),
            moved: without([*id, other_id]),
            tracks: match a.y > 0 {
                true => vec![own, (other_id, beside)],
                false => vec![(other_id, beside), own],
            },
            bumps: Vec::new(),
        })
    }

    /// How much longer it is, if no bend goes out farther than this.
    fn gained(&self, height: i64) -> f64 {
        let way = self.way(&self.bumps, height);
        gain(&way) * self.frame.unit
    }

    fn way(&self, bumps: &[Bump], height: i64) -> Vec<Point> {
        let height = (height as f64 / self.frame.unit) as i64;
        self.bends.way(self.frame.long, bumps, height)
    }

    /// The corners of each track on the board, without its ends.
    fn corners(&self, bumps: &[Bump], height: i64) -> Option<Vec<Vec<Point>>> {
        let lines = self.bends.lines(self.way(bumps, height))?;
        let inner = lines.into_iter().map(|line| {
            let inner = line.get(1..line.len() - 1).unwrap_or_default();
            inner.iter().map(|at| self.frame.at(*at)).collect()
        });
        Some(inner.collect())
    }
}

impl BoardEditor {
    /// The track within `reach` of a point, rather on the layer that is worked
    /// on.
    fn track_at(&self, at: Point, reach: i64) -> Option<Id> {
        let metal = &self.scene.metal;
        let own = metal.layer_number(self.layer);
        let near = metal.copper_near(&Blob::dot(at, 0).area(), reach);
        let near = near.into_iter().filter_map(|number| {
            let copper = &metal.copper[number];
            let away = copper.blob.distance(at);
            match copper.owner {
                Owner::Track(id) if away <= reach as f64 => {
                    Some((!copper.layers.has(own), away, id))
                }
                _ => None,
            }
        });
        let nearest = near.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        nearest.map(|(.., id)| id)
    }

    /// What becomes longer if a track is bent. It is both nets of a pair if
    /// both should be longer.
    fn aim(&self, project: &Project, how: &Tuning, id: Id) -> Result<Aim, String> {
        let metal = &self.scene.metal;
        let track = project.board.tracks.get(&id).ok_or(NO_TRACK)?;
        let net = track.net.as_deref().and_then(|net| metal.net(net));
        let net = net.ok_or("This track has no net")?;
        let lengths = metal.lengths(project);
        let target_of = |with_skew: bool| {
            let goals = self.scene.goals(project, &lengths, with_skew);
            move |net: u32| how.target.or_else(|| goals.get(&net)?.target)
        };
        if let Some((name, nets, side)) = self.pair_at(net).filter(|_| !how.is_alone) {
            let targets = nets.map(target_of(false));
            let missing = |one: usize| Some(targets[one]? - total(&lengths, nets[one]));
            // Neither may become too long.
            let first = usize::from(missing(1) < missing(0));
            if missing(first).is_some_and(|missing| missing as f64 > SLACK) {
                return Ok(Aim {
                    name: name.to_string(),
                    nets: vec![nets[side], nets[1 - side]],
                    length: total(&lengths, nets[first]),
                    target: targets[first],
                });
            }
        }
        Ok(Aim {
            name: metal.nets[net as usize].clone(),
            nets: vec![net],
            length: total(&lengths, net),
            target: target_of(true)(net),
        })
    }

    /// Takes the track at a point to be bent from there on.
    ///
    /// # Errors
    ///
    /// Says so if there is none, or if it does not have to be longer.
    pub(super) fn begin_tuning(
        &self,
        project: &Project,
        how: &Tuning,
        at: Point,
        reach: i64,
    ) -> Result<(Id, Point), String> {
        let id = self.track_at(at, reach).ok_or(NO_TRACK)?;
        self.aim(project, how, id)?.missing()?;
        Ok((id, at))
    }

    /// What is shown of bending tracks: how long the net at a point is, or how
    /// it is bent from where it was begun.
    pub(super) fn tuning_shown(
        &self,
        project: &Project,
        how: &Tuning,
        from: Option<(Id, Point)>,
        at: Point,
        reach: i64,
    ) -> Preview {
        let Some(from) = from else {
            let aim = self.track_at(at, reach);
            let aim = aim.and_then(|id| self.aim(project, how, id).ok());
            return Preview {
                note: aim.map(|aim| aim.note(0.0)),
                ..Preview::default()
            };
        };
        match self.tuned(project, how, from, at) {
            Ok((_, note, bent)) => Preview {
                marks: bent.tracks.values().flatten().map(track_mark).collect(),
                gone: bent.gone().collect(),
                note: Some(note),
                ..Preview::default()
            },
            Err(clash) => Preview {
                clash: Some(clash),
                ..Preview::default()
            },
        }
    }

    /// Bends the tracks from where it was begun to a point.
    ///
    /// # Errors
    ///
    /// Says why they cannot be bent.
    pub(super) fn tune(
        &self,
        project: &Project,
        how: &Tuning,
        from: (Id, Point),
        at: Point,
    ) -> Result<Step, String> {
        let (name, _, bent) = self.tuned(project, how, from, at)?;
        Ok(Step {
            name: format!("Match length of {name}"),
            commands: bent.commands().collect(),
        })
    }

    /// The name of what becomes longer, how long it is then, and the tracks
    /// that come in the place of others.
    fn tuned(
        &self,
        project: &Project,
        how: &Tuning,
        from: (Id, Point),
        at: Point,
    ) -> Result<(String, String, Shoved), String> {
        let aim = self.aim(project, how, from.0)?;
        let missing = aim.missing()?;
        let mut stretches = self.stretches(project, how, &aim, from, at)?;
        self.bend_most(project, how, &mut stretches, missing);
        let mut height = how.height;
        // A lower one can be on something that a higher one goes around.
        while !stretches.iter().all(|stretch| stretch.bumps.is_empty()) {
            height = lowest(&stretches, how.height, missing);
            let mut is_free = true;
            for stretch in &mut stretches {
                let count = stretch.bumps.len();
                let kept = (stretch.bumps.iter().copied())
                    .filter(|bump| self.is_free(project, stretch, bump, height, &[]));
                stretch.bumps = kept.collect();
                is_free &= stretch.bumps.len() == count;
            }
            if is_free {
                break;
            }
        }
        let gained: f64 = stretches.iter().map(|stretch| stretch.gained(height)).sum();
        if gained <= 0.0 {
            return Err("There is no room for bends here".to_string());
        }
        let tracks = bent(&stretches, height);
        let shoved = Shoved {
            tracks,
            ..Shoved::default()
        };
        Ok((aim.name.clone(), aim.note(gained), shoved))
    }

    /// The straight parts of a line between two points of it, the one at the
    /// first point first.
    fn stretches(
        &self,
        project: &Project,
        how: &Tuning,
        aim: &Aim,
        (id, from): (Id, Point),
        to: Point,
    ) -> Result<Vec<Stretch>, String> {
        let yard = Yard {
            editor: self,
            project,
            moved: Moved::default(),
        };
        let line_of = |id: Id| yard.line(Piece::Placed(Owner::Track(id)), None);
        let line = line_of(id).ok_or(NO_TRACK)?;
        let (begin, end) = (line.nearest(from), line.nearest(to));
        let (line, begin, end) = match begin <= end {
            true => (line, begin, end),
            false => {
                let long = line.end();
                (line.turned(), long - begin, long - end)
            }
        };
        let mut found = Vec::new();
        for link in &line.links {
            if link.end() <= begin || link.start >= end {
                continue;
            }
            let Piece::Placed(Owner::Track(id)) = link.piece else {
                continue;
            };
            let track = &link.track;
            let frame = Frame::new(track.from, track.to);
            let span = [
                (begin - link.start).max(0),
                (end - link.start).min(link.long()),
            ];
            let gap = how.gap.unwrap_or(track.width * 2);
            let own = Stretch::new((id, track.clone()), &line, frame, span, gap);
            let [net, other] = aim.nets[..] else {
                found.push(own);
                continue;
            };
            // Bends of one net are next to those of the other one.
            let layers = Layers::only(&project.board, track.layer);
            let names = [net, other].map(|net| &*self.scene.metal.nets[net as usize]);
            let gap = gap.max(self.least_between(names, layers));
            let most = self.lanes_of(project, names[0], track.layer).1.away * 4;
            for beside in self.tracks_of(project, other, track) {
                found.extend(own.with(beside, line_of, gap, most));
            }
        }
        if found.is_empty() && aim.nets.len() > 1 && begin < end {
            return Err(format!(
                "The nets of {} are not side by side here",
                aim.name
            ));
        }
        found.sort_by_key(|stretch| {
            let first = stretch.frame.at(Point {
                x: stretch.span[0],
                y: 0,
            });
            line.nearest(first)
        });
        Ok(found)
    }

    /// The tracks of a net on the layer of another track.
    fn tracks_of(&self, project: &Project, net: u32, beside: &Track) -> Vec<(Id, Track)> {
        let name = Some(&self.scene.metal.nets[net as usize]);
        let tracks = project.board.tracks.iter();
        let tracks =
            tracks.filter(|(_, track)| track.net.as_ref() == name && track.layer == beside.layer);
        tracks.map(|(id, track)| (*id, track.clone())).collect()
    }

    /// Bends stretches as far out as there is room, one place after the other,
    /// until they are longer by what is missing.
    fn bend_most(&self, project: &Project, how: &Tuning, stretches: &mut [Stretch], missing: f64) {
        let mut before = 0.0;
        // The bends of other stretches.
        let mut made: Vec<Planned> = Vec::new();
        for stretch in stretches {
            let (apart, cut) = (stretch.bends.apart, stretch.bends.cut());
            let [first, end] = stretch.span;
            let mut at = first + cut;
            while before + stretch.gained(how.height) < missing && at + apart + cut <= end {
                match self.next_bump(project, how, stretch, at, &made) {
                    Some(bump) => {
                        at = bump.at + apart;
                        stretch.bumps.push(bump);
                    }
                    None => at += (apart / 4).max(1),
                }
            }
            before += stretch.gained(how.height);
            for bump in &stretch.bumps {
                made.extend(self.bump_copper(project, stretch, bump, how.height));
            }
        }
    }

    /// The next place from `at` on where a stretch can be bent.
    fn next_bump(
        &self,
        project: &Project,
        how: &Tuning,
        stretch: &Stretch,
        at: i64,
        made: &[Planned],
    ) -> Option<Bump> {
        let (apart, cut) = (stretch.bends.apart, stretch.bends.cut());
        let last = stretch.bumps.last();
        let first_side = !self.straight_first;
        let side = match last {
            Some(last) if !how.is_one_sided => !last.is_right,
            _ => first_side,
        };
        let sides: &[bool] = if how.is_one_sided {
            &[side]
        } else {
            &[side, !side]
        };
        let bumps = sides.iter().filter_map(|is_right| {
            let at = match last {
                // To the other side it goes straight on from the last one.
                Some(last) if last.at + apart == at && last.is_right != *is_right => at,
                Some(last) => at.max(last.at + 2 * apart),
                None => at,
            };
            let [start, end] = [at - cut, at + apart + cut];
            let is_pinned = stretch.pins.iter().any(|pin| start < *pin && *pin < end);
            if end > stretch.span[1] || is_pinned {
                return None;
            }
            let bump = Bump {
                at,
                is_right: *is_right,
                most: i64::MAX,
            };
            let most = self.room_for(project, how, stretch, &bump, made)?;
            Some(Bump { most, ..bump })
        });
        let mut bumps: Vec<Bump> = bumps.collect();
        // The other side is better, unless there is much less room.
        if let [one, two] = bumps[..]
            && two.most > one.most * 2
        {
            bumps.remove(0);
        }
        bumps.first().copied()
    }

    /// How far out there is room for a bend, in steps, if it is worth it.
    fn room_for(
        &self,
        project: &Project,
        how: &Tuning,
        stretch: &Stretch,
        bump: &Bump,
        made: &[Planned],
    ) -> Option<i64> {
        let is_free = |height: i64| self.is_free(project, stretch, bump, height, made);
        let least = stretch.tracks[0].1.width.min(how.height);
        let height = if is_free(how.height) {
            how.height
        } else if is_free(least) {
            let (mut low, mut high) = (least, how.height);
            for _ in 0..HALVES {
                let middle = low + (high - low) / 2;
                match is_free(middle) {
                    true => low = middle,
                    false => high = middle,
                }
            }
            low
        } else {
            return None;
        };
        Some((height as f64 / stretch.frame.unit) as i64)
    }

    /// The copper of a bend, without the straight parts before and after it.
    /// There is none if two lines cannot go around it.
    fn bump_copper(
        &self,
        project: &Project,
        stretch: &Stretch,
        bump: &Bump,
        height: i64,
    ) -> Vec<Planned> {
        let corners = stretch.corners(std::slice::from_ref(bump), height);
        let corners = corners.into_iter().flatten().zip(&stretch.tracks);
        let planned = corners.flat_map(|(line, (_, track))| {
            let parts: Vec<[Point; 2]> = line.windows(2).map(|part| [part[0], part[1]]).collect();
            let planned = parts.into_iter().map(|[from, to]| Planned {
                kind: Barred::Tracks,
                blob: Blob::line(from, to, track.width),
                drill: None,
                layers: Layers::only(&project.board, track.layer),
                net: track
                    .net
                    .as_deref()
                    .and_then(|net| self.scene.metal.net(net)),
            });
            planned.collect::<Vec<_>>()
        });
        planned.collect()
    }

    /// Whether there is room for a bend. It also stays away from its own net,
    /// as the way would become shorter there.
    fn is_free(
        &self,
        project: &Project,
        stretch: &Stretch,
        bump: &Bump,
        height: i64,
        made: &[Planned],
    ) -> bool {
        let planned = self.bump_copper(project, stretch, bump, height);
        let metal = &self.scene.metal;
        let ground = Ground::with(&self.scene, &stretch.moved, Whom::All);
        let is_near = |one: &Blob, two: &Blob| one.gap(two).width + SLACK < stretch.gap as f64;
        let is_clear = |own: &Planned| {
            let near = metal.copper_near(&own.blob.area(), stretch.gap).into_iter();
            let mut near = near.map(|number| &metal.copper[number]).filter(|copper| {
                let is_it = stretch.moved.gone.contains(&copper.owner.id());
                copper.net == own.net && !is_it && !copper.layers.common(own.layers).is_empty()
            });
            let mut others = made.iter();
            !near.any(|copper| is_near(&copper.blob, &own.blob))
                && !others.any(|other| {
                    let is_beside = !other.layers.common(own.layers).is_empty();
                    is_beside && is_near(&other.blob, &own.blob)
                })
                && ground.has_room(own)
        };
        !planned.is_empty() && planned.iter().all(is_clear)
    }
}

/// The board without some of its tracks.
fn without<const N: usize>(tracks: [Id; N]) -> Moved {
    Moved {
        gone: BTreeSet::from(tracks),
        ..Moved::default()
    }
}

/// How far out bends go at most so that all together are longer by what is
/// missing.
fn lowest(stretches: &[Stretch], most: i64, missing: f64) -> i64 {
    let gained = |height: i64| -> f64 {
        let gained = stretches.iter().map(|stretch| stretch.gained(height));
        gained.sum()
    };
    let (mut low, mut high) = (0, most);
    if gained(high) <= missing {
        return high;
    }
    while high - low > 1 {
        let middle = low + (high - low) / 2;
        match gained(middle) < missing {
            true => low = middle,
            false => high = middle,
        }
    }
    match gained(high) - missing < missing - gained(low) {
        true => high,
        false => low,
    }
}

/// The tracks that come in the place of those that are bent.
fn bent(stretches: &[Stretch], height: i64) -> BTreeMap<Id, Vec<Track>> {
    let mut parts: BTreeMap<Id, (Track, Vec<Vec<Point>>)> = BTreeMap::new();
    for stretch in stretches {
        let corners = stretch.corners(&stretch.bumps, height).into_iter();
        for (line, (id, track)) in corners.flatten().zip(&stretch.tracks) {
            if !line.is_empty() {
                let known = parts.entry(*id);
                let known = known.or_insert_with(|| (track.clone(), Vec::new()));
                known.1.push(line);
            }
        }
    }
    let tracks = parts.into_iter().map(|(id, (track, mut lines))| {
        lines.sort_by(|a, b| {
            let far = |line: &[Point]| distance(track.from, line[0]);
            far(a).total_cmp(&far(b))
        });
        let mut points = vec![track.from];
        points.extend(lines.into_iter().flatten());
        points.push(track.to);
        points.dedup();
        let tracks = points.windows(2).map(|part| Track {
            from: part[0],
            to: part[1],
            ..track.clone()
        });
        (id, tracks.collect())
    });
    tracks.collect()
}
