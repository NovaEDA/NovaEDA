//! Tracks that go on from each other, on a board where some were moved.

use std::collections::BTreeSet;

use nova_core::{Barred, Point, Project, Track, Via, distance};

use super::room::{Form, Ground, Moved, Planned, Whom};
use super::route::delta;
use super::{BoardEditor, Scene};
use crate::{Blob, Layers, Owner};

/// Over how many tracks a line is followed to each side.
const MOST_LINKS: usize = 100;

/// A track or a via, where it is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Piece {
    /// It is where the board has it.
    Placed(Owner),
    /// It is the one with this number in [`Moved::loose`].
    Loose(usize),
}

/// Something of the same net that touches a place.
pub(super) struct Touch<'t> {
    /// Nothing for what cannot be moved, such as a land.
    pub piece: Option<Piece>,
    pub track: Option<Track>,
    pub blob: &'t Blob,
}

/// A track of a line.
#[derive(Debug, Clone)]
pub(super) struct Link {
    pub piece: Piece,
    /// The track, from the beginning of the line to its end.
    pub track: Track,
    /// How far along the line it begins.
    pub start: i64,
}

impl Link {
    pub(super) fn long(&self) -> i64 {
        long(self.track.from, self.track.to)
    }

    pub(super) fn end(&self) -> i64 {
        self.start + self.long()
    }
}

/// Tracks that go on from each other, with nothing else where they meet.
#[derive(Debug, Clone, Default)]
pub(super) struct Line {
    pub links: Vec<Link>,
    /// How far along the line something else is connected to it.
    pub pins: Vec<i64>,
}

/// How far it is along the axis on which it is further.
pub(super) fn long(from: Point, to: Point) -> i64 {
    let Point { x, y } = delta(from, to);
    x.abs().max(y.abs())
}

/// The point this far along a line.
pub(super) fn along(from: Point, to: Point, far: i64) -> Point {
    let way = delta(from, to);
    let long = i128::from(long(from, to).max(1));
    let part = |way: i64| (i128::from(way) * i128::from(far) / long) as i64;
    Point {
        x: from.x + part(way.x),
        y: from.y + part(way.y),
    }
}

impl Line {
    pub(super) fn end(&self) -> i64 {
        self.links.last().map_or(0, Link::end)
    }

    /// The same from its end to its beginning.
    pub(super) fn turned(mut self) -> Self {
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
    pub(super) fn link_at(&self, far: i64, before: bool) -> usize {
        let is_past = |link: &Link| match before {
            true => link.end() < far,
            false => link.end() <= far,
        };
        let number = self.links.partition_point(is_past);
        number.min(self.links.len().saturating_sub(1))
    }

    pub(super) fn at(&self, far: i64) -> Point {
        let link = &self.links[self.link_at(far, false)];
        match far - link.start {
            0 => link.track.from,
            far if far >= link.long() => link.track.to,
            far => along(link.track.from, link.track.to, far),
        }
    }

    /// How far along it is the nearest to a point.
    pub(super) fn nearest(&self, at: Point) -> i64 {
        let places = self.links.iter().map(|link| {
            let Track { from, to, .. } = link.track;
            let nearest = Blob::line(from, to, 0).nearest_of_line(at);
            (distance(nearest, at), link.start + long(from, nearest))
        });
        let nearest = places.min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.map_or(0, |(_, far)| far)
    }

    pub(super) fn pieces(&self) -> impl Iterator<Item = Piece> {
        self.links.iter().map(|link| link.piece)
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

/// A board on which some tracks and vias are not where they were.
pub(super) struct Yard<'a> {
    pub editor: &'a BoardEditor,
    pub project: &'a Project,
    pub moved: Moved,
}

impl Yard<'_> {
    pub(super) fn ground(&self, whom: Whom) -> Ground<'_> {
        Ground::with(&self.editor.scene, &self.moved, whom)
    }

    pub(super) fn owner(&self, piece: Piece) -> Option<Owner> {
        match piece {
            Piece::Placed(owner) => Some(owner),
            Piece::Loose(at) => self.moved.loose.get(&at)?.owner,
        }
    }

    /// The track that a piece is now.
    pub(super) fn track(&self, piece: Piece) -> Option<Track> {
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
    pub(super) fn touching(&self, planned: &Planned, blob: &Blob) -> Vec<Touch<'_>> {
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
    pub(super) fn line(&self, piece: Piece, stop: Option<Point>) -> Option<Line> {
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
}
