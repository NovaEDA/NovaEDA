//! Dragging a track or a via with all that is connected to it.

use std::collections::{BTreeMap, BTreeSet};

use nova_core::{Id, Point, Project, Track, Via, snap};

use super::item::BoardItem;
use super::line::{Line, Piece, Yard};
use super::push::{ALL_TRIES, Shoved, is_same};
use super::room::{Form, Ground, Moved, Planned, Whom};
use super::route::{RouteMode, bend, delta, via_marks};
use super::trail::Trails;
use super::{BoardEditor, Step};
use crate::{Blob, Mark, Owner, track_mark};

/// What is on the board while something is dragged, in the place of tracks
/// and vias that go along or make room.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dragged {
    /// The tracks that come in the place of each.
    pub tracks: Trails,
    /// Where vias are.
    pub vias: BTreeMap<Id, Via>,
    /// Why it cannot be there, if it cannot.
    pub clash: Option<String>,
}

impl Dragged {
    /// Whether something is not where the board has it.
    pub fn has(&self, id: Id) -> bool {
        self.tracks.contains_key(&id) || self.vias.contains_key(&id)
    }

    /// How that looks now.
    pub fn marks(&self) -> impl Iterator<Item = Mark> {
        let tracks = self.tracks.values().flatten().map(track_mark);
        let vias = self.vias.values().flat_map(|via| {
            let drill = Blob::dot(via.at, via.drill / 2);
            via_marks(Blob::dot(via.at, via.size / 2), Some(drill))
        });
        tracks.chain(vias)
    }
}

/// All that what is dragged depends on, besides the board.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Asked {
    by: Point,
    selection: BTreeSet<BoardItem>,
    is_trailing: bool,
    straight_first: bool,
    mode: RouteMode,
}

/// One end of a track that is dragged.
struct End {
    /// Where what leads to the track begins.
    from: Point,
    /// Where that meets the track.
    to: Point,
    /// The number of the track that leads there, if it is one that was there.
    beside: Option<usize>,
}

impl BoardEditor {
    /// What is on the board while the selection is dragged this far. A track
    /// that is dragged alone goes sideways: those beside it keep their
    /// directions, and become longer or shorter.
    pub fn dragged(&self, project: &Project, by: Point) -> Dragged {
        let by = snap(by, self.grid);
        if by == Point::default() {
            return Dragged::default();
        }
        let asked = Asked {
            by,
            selection: self.selection.clone(),
            is_trailing: self.trailing,
            straight_first: self.straight_first,
            mode: self.mode,
        };
        let mut last = self.last_drag.borrow_mut();
        if let Some((_, dragged)) = last.as_ref().filter(|(known, _)| *known == asked) {
            return dragged.clone();
        }
        let dragged = self.dragged_by(project, by);
        *last = Some((asked, dragged.clone()));
        dragged
    }

    fn dragged_by(&self, project: &Project, by: Point) -> Dragged {
        let own = match self.dragged_alone().filter(|_| self.trailing) {
            Some(id) if project.board.tracks.contains_key(&id) => {
                let slid = self.slid(project, id, by);
                slid.map(|slid| slid.or_else(|| self.carried(project, id, by)))
            }
            Some(id) => Ok(project.board.vias.get(&id).map(|via| {
                let at = shifted(via.at, by);
                Shoved {
                    tracks: self.trails(project, by),
                    vias: BTreeMap::from([(id, Via { at, ..via.clone() })]),
                }
            })),
            None => Ok(None),
        };
        let own = match own {
            Ok(Some(own)) if self.mode == RouteMode::Push => self.with_room(project, own),
            Ok(Some(own)) => Ok(own),
            Ok(None) => Ok(Shoved {
                tracks: self.trails(project, by),
                ..Shoved::default()
            }),
            Err(clash) => Err(clash),
        };
        match own {
            Ok(Shoved { tracks, vias }) => Dragged {
                tracks,
                vias,
                clash: None,
            },
            Err(clash) => Dragged {
                clash: Some(clash),
                ..Dragged::default()
            },
        }
    }

    /// Moves the selection as [`BoardEditor::dragged`] shows it.
    ///
    /// # Errors
    ///
    /// Says why there is no room for it.
    pub fn drag(&self, project: &Project, by: Point) -> Result<Option<Step>, String> {
        let Dragged {
            mut tracks,
            vias,
            clash,
        } = self.dragged(project, by);
        if let Some(clash) = clash {
            return Err(clash);
        }
        let is_there = |id: &Id| tracks.contains_key(id) || vias.contains_key(id);
        if !self.dragged_alone().as_ref().is_some_and(is_there) {
            return Ok(self.move_selection(project, by));
        }
        tracks.retain(|id, tracks| !is_same(project.board.tracks.get(id), tracks));
        let commands = Shoved { tracks, vias }.commands();
        Ok(self.step("Move", project, commands.collect()))
    }

    /// What is dragged, if it is only one thing.
    fn dragged_alone(&self) -> Option<Id> {
        let mut items = self.changing();
        match (items.next(), items.next()) {
            (Some(BoardItem::Object(id)), None) => Some(id),
            _ => None,
        }
    }

    /// A track that is moved as it is.
    fn carried(&self, project: &Project, id: Id, by: Point) -> Option<Shoved> {
        let track = project.board.tracks.get(&id)?;
        let track = Track {
            from: shifted(track.from, by),
            to: shifted(track.to, by),
            ..track.clone()
        };
        Some(Shoved {
            tracks: Trails::from([(id, vec![track])]),
            ..Shoved::default()
        })
    }

    /// A track that goes sideways, and what is connected to it. There is
    /// nothing if it is connected to nothing.
    fn slid(&self, project: &Project, id: Id, by: Point) -> Result<Option<Shoved>, String> {
        let yard = Yard {
            editor: self,
            project,
            moved: Moved::default(),
        };
        let piece = Piece::Placed(Owner::Track(id));
        let Some(line) = yard.line(piece, None) else {
            return Ok(None);
        };
        let Some(number) = line.links.iter().position(|link| link.piece == piece) else {
            return Ok(None);
        };
        let own = &line.links[number].track;
        let way = delta(own.from, own.to);
        let start = shifted(own.from, by);
        let [Some(first), Some(last)] =
            [true, false].map(|is_first| end_of(&line, number, is_first, by))
        else {
            // It is as long as before.
            return Ok(None);
        };
        let mut tracks = Trails::from([(id, Vec::new())]);
        let mut lead = |beside: Option<usize>, from: Point, to: Point| {
            let link = &line.links[beside.unwrap_or(number)];
            if let (Piece::Placed(owner), true) = (link.piece, from != to) {
                let track = Track {
                    from,
                    to,
                    ..link.track.clone()
                };
                tracks.entry(owner.id()).or_default().push(track);
            } else if let Piece::Placed(owner) = link.piece {
                tracks.entry(owner.id()).or_default();
            }
        };
        let is_long = dot(delta(first.to, last.to), way) >= 0;
        if is_long {
            lead(first.beside, first.from, first.to);
            lead(None, first.to, last.to);
            lead(last.beside, last.to, last.from);
        } else {
            // Nothing is left of it, and the others meet before they get there.
            let ways = [&first, &last].map(|end| delta(end.from, end.to));
            let corner = meeting(first.from, ways[0], last.from, ways[1]);
            let corner = corner.filter(|corner| {
                let is_ahead = |end: &End, way: Point| dot(delta(end.from, *corner), way) > 0;
                is_ahead(&first, ways[0]) && is_ahead(&last, ways[1])
            });
            let corner = corner.or_else(|| bend(first.from, last.from, self.straight_first));
            let corner = corner.unwrap_or(last.from);
            lead(first.beside, first.from, corner);
            lead(last.beside, corner, last.from);
        }
        // Tracks that end on it go along.
        let beside = [number.checked_sub(1), Some(number), Some(number + 1)];
        let beside = beside.into_iter().flatten();
        let beside: Vec<Piece> = (beside.filter_map(|number| line.links.get(number)))
            .map(|link| link.piece)
            .collect();
        let blob = Blob::line(own.from, own.to, own.width);
        let planned = self.scene.planned_track(project, own);
        for touch in yard.touching(&planned, &blob) {
            let is_beside = touch.piece.is_some_and(|piece| beside.contains(&piece));
            let is_at_end =
                [own.from, own.to].map(|end| touch.blob.distance(end) <= 0.0) != [false; 2];
            if is_beside || is_at_end {
                continue;
            }
            let ends = touch.track.as_ref().map(|track| {
                let on = [track.from, track.to].map(|end| blob.distance(end) <= 0.0);
                (on, track)
            });
            let led = ends.and_then(|(on, track)| {
                let (far, near) = match on {
                    [true, false] => (track.to, track.from),
                    [false, true] => (track.from, track.to),
                    _ => return None,
                };
                let to = meeting(far, delta(far, near), start, way)?;
                let is_on = is_long
                    && dot(delta(far, to), delta(far, near)) > 0
                    && dot(delta(first.to, to), way) >= 0
                    && dot(delta(to, last.to), way) >= 0;
                is_on.then(|| Track {
                    from: far,
                    to,
                    ..track.clone()
                })
            });
            match (led, touch.piece) {
                (Some(led), Some(Piece::Placed(owner))) => {
                    tracks.insert(owner.id(), vec![led]);
                }
                _ => return Err("Something is connected to the middle of it".to_string()),
            }
        }
        Ok(Some(Shoved {
            tracks,
            ..Shoved::default()
        }))
    }

    /// The same with others pushed aside.
    fn with_room(&self, project: &Project, mut own: Shoved) -> Result<Shoved, String> {
        let without: BTreeSet<Id> = own.gone().collect();
        let new = |own: &Shoved| -> Vec<(Form, Planned)> {
            let tracks = own.tracks.values().flatten().map(|track| {
                let planned = self.scene.planned_track(project, track);
                (Form::Track(track.clone()), planned)
            });
            let vias = own.vias.values().map(|via| {
                let planned = self.scene.planned_via(project, via);
                (Form::Via(via.clone()), planned)
            });
            tracks.chain(vias).collect()
        };
        let new = new(&own);
        let moved = Moved {
            gone: without.clone(),
            ..Moved::default()
        };
        let clash = |whom: Whom| {
            let ground = Ground::with(&self.scene, &moved, whom);
            new.iter()
                .find_map(|(_, planned)| ground.clash(project, planned))
        };
        if let Some(clash) = clash(Whom::Firm) {
            return Err(clash);
        }
        let Some(why) = clash(Whom::All) else {
            return Ok(own);
        };
        let left = std::cell::Cell::new(ALL_TRIES);
        let shoved = self.shoved(project, new.clone(), &moved, &left);
        let mut shoved = shoved.map_err(|_| why)?;
        shoved.tracks.retain(|id, _| !without.contains(id));
        shoved.vias.retain(|id, _| !without.contains(id));
        own.tracks.append(&mut shoved.tracks);
        own.vias.append(&mut shoved.vias);
        Ok(own)
    }
}

fn shifted(point: Point, by: Point) -> Point {
    Point {
        x: point.x.saturating_add(by.x),
        y: point.y.saturating_add(by.y),
    }
}

fn dot(a: Point, b: Point) -> i128 {
    i128::from(a.x) * i128::from(b.x) + i128::from(a.y) * i128::from(b.y)
}

fn cross(a: Point, b: Point) -> i128 {
    i128::from(a.x) * i128::from(b.y) - i128::from(a.y) * i128::from(b.x)
}

/// Where a line through a point meets another one, if they are not parallel.
fn meeting(at: Point, way: Point, other: Point, other_way: Point) -> Option<Point> {
    let across = cross(way, other_way);
    if across == 0 {
        return None;
    }
    let far = cross(delta(at, other), other_way) * across.signum();
    let across = across.abs();
    // Rounded to the nearest nanometer.
    let part = |way: i64| (2 * i128::from(way) * far + across).div_euclid(2 * across);
    let point = |at: i64, way: i64| i64::try_from(i128::from(at) + part(way)).ok();
    Some(Point {
        x: point(at.x, way.x)?,
        y: point(at.y, way.y)?,
    })
}

/// How what leads to one end of a track of a line goes on to it when that is
/// moved. There is nothing for an end that is free if the other one is too.
fn end_of(line: &Line, number: usize, is_first: bool, by: Point) -> Option<End> {
    let link = &line.links[number];
    let own = &link.track;
    let is_joined = |is_first: bool| {
        let (beside, far) = match is_first {
            true => (number.checked_sub(1), link.start),
            false => (Some(number + 1), link.end()),
        };
        let beside = beside.filter(|beside| *beside < line.links.len());
        (beside, line.pins.contains(&far))
    };
    let (beside, is_pinned) = is_joined(is_first);
    let (other, is_other_pinned) = is_joined(!is_first);
    let (at, way) = match is_first {
        true => (own.from, delta(own.from, own.to)),
        false => (own.to, delta(own.to, own.from)),
    };
    let start = shifted(at, by);
    if beside.is_none() && !is_pinned {
        let is_held = other.is_some() || is_other_pinned;
        return is_held.then_some(End {
            from: start,
            to: start,
            beside: None,
        });
    }
    let beside = beside.filter(|_| !is_pinned);
    let far = beside.map(|beside| {
        let track = &line.links[beside].track;
        if is_first { track.from } else { track.to }
    });
    if let Some(far) = far {
        let along = delta(far, at);
        match meeting(far, along, start, way) {
            Some(to) if dot(delta(far, to), along) > 0 => {
                return Some(End {
                    from: far,
                    to,
                    beside,
                });
            }
            // The track beside it is too short for that.
            Some(_) => {
                return Some(End {
                    from: far,
                    to: elbow(far, way, start),
                    beside,
                });
            }
            // It goes the same way, and stays.
            None => {}
        }
    }
    Some(End {
        from: at,
        to: elbow(at, way, start),
        beside: None,
    })
}

/// Where a track that leaves a point at half of a right angle comes to a line
/// that goes a way through another point.
fn elbow(at: Point, way: Point, other: Point) -> Point {
    let (x, y) = (way.x.signum(), way.y.signum());
    // The directions an eighth of a turn to each side.
    let (one, two) = match x != 0 && y != 0 {
        true => ((x, 0), (0, y)),
        false => ((x - y, y + x), (x + y, y - x)),
    };
    let ends = [one, two].into_iter().filter_map(|(x, y)| {
        let lead = Point { x, y };
        let end = meeting(at, lead, other, way)?;
        let led = delta(at, end);
        (dot(led, lead) >= 0).then_some((dot(led, led), end))
    });
    let nearest = ends.min_by_key(|(far, _)| *far);
    nearest.map_or(other, |(_, end)| end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_meet_in_a_point() {
        let at = |x: i64, y: i64| Point { x, y };
        let meet = |way: Point| meeting(at(0, 0), way, at(10, 5), at(1, 1));
        assert_eq!(meet(at(1, 0)), Some(at(5, 0)));
        assert_eq!(meet(at(0, -3)), Some(at(0, -5)));
        assert_eq!(meet(at(-2, -2)), None);
        // The nearest point is taken if it is between two.
        assert_eq!(
            meeting(at(0, 0), at(3, 0), at(0, 1), at(3, -2)),
            Some(at(2, 0))
        );
    }
}
