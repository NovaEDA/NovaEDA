//! Leading the pads of parts out to vias beside them.

use nova_core::{Command, Id, Kind, Layer, Object, Point, Project, Track, Via, is_inside};

use super::complete::SIDES;
use super::room::{Form, Ground, Loose, Moved, Whom};
use super::walk::{heading, length, turned};
use super::{BoardEditor, BoardItem, Step};
use crate::shape::grown;
use crate::{Blob, Copper, Owner};

/// How far beside a pad a via is looked for along the grid, in nanometers.
const FARTHEST: i64 = 3_000_000;

/// How exact it is looked for, and then how round the result is.
const STEP: i64 = 50_000;
const ROUND: i64 = 10_000;

/// How much farther a via may be for an eighth of a turn that it is nearer to
/// the way out of the part.
const TURN: i64 = 400_000;

/// How much longer than wide a pad is that has a direction, in tenths.
const LONG: i64 = 13;

/// The pads that are led out to vias.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FanOut {
    /// All that are not connected to anything yet.
    Open,
    /// Only those of nets that have a zone on another layer.
    ToZones,
}

/// What came of leading pads out.
#[derive(Debug, Clone, PartialEq)]
pub struct Fanned {
    /// What puts the tracks and vias on the board, if there are some.
    pub step: Option<Step>,
    /// The pads that have no room for a via, such as `U1.4 (GND)`.
    pub left: Vec<String>,
}

/// A pad that is to be led out.
struct Pad<'a> {
    copper: &'a Copper,
    net: &'a str,
    layer: Layer,
    /// Which of [`SIDES`] leads out of the part.
    out: u8,
}

/// Where a via of a pad can be.
struct Spot {
    cost: i64,
    track: Track,
    via: Via,
}

impl BoardEditor {
    /// Leads pads of the selected parts out: each gets a via as near to it as
    /// there is room, and a straight track to it. Pads that go through the
    /// board need none, and neither do those that something is connected to.
    pub fn fan_out(&self, project: &Project, which: FanOut) -> Fanned {
        let ids = self.selection.iter().filter_map(|item| match item {
            BoardItem::Object(id) => Some(*id),
            _ => None,
        });
        let parts: Vec<Id> = ids
            .filter(|id| project.board.parts.contains_key(id))
            .collect();
        let mut moved = Moved::default();
        let (mut commands, mut left, mut count) = (Vec::new(), Vec::new(), 0);
        for pad in parts.iter().flat_map(|id| self.pads_of(project, *id)) {
            if !self.is_to_lead_out(project, &pad, which) {
                continue;
            }
            let around = grown(pad.copper.blob.area(), 2 * FARTHEST);
            let near = moved.near(&around);
            let Some(spot) = self.spot_for(project, &near, &pad, which) else {
                left.push(pad.copper.owner.name(project));
                continue;
            };
            let scene = &self.scene;
            let new = [
                (
                    scene.planned_track(project, &spot.track),
                    Form::Track(spot.track.clone()),
                ),
                (
                    scene.planned_via(project, &spot.via),
                    Form::Via(spot.via.clone()),
                ),
            ];
            for (planned, form) in new {
                let loose = Loose::new(scene, None, form, planned, true);
                moved.loose.insert(moved.loose.len(), loose);
            }
            let new = [Object::Track(spot.track), Object::Via(spot.via)];
            commands.extend(new.map(|object| Command::Add(Id::new_v4(), object)));
            count += 1;
        }
        let what = match parts[..] {
            [only] => project.board.parts[&only].reference.clone(),
            _ => format!("{count} pads"),
        };
        let step = (!commands.is_empty()).then(|| Step {
            name: format!("Lead {what} out to vias"),
            commands,
        });
        Fanned { step, left }
    }

    /// The pads of a part that are on one side of the board and have a net.
    fn pads_of(&self, project: &Project, id: Id) -> Vec<Pad<'_>> {
        let metal = &self.scene.metal;
        let own = metal.copper.iter().filter(|copper| {
            // The copper of parts is in the order of its lands.
            matches!(copper.owner, Owner::Land(part, _) if part == id)
        });
        let own: Vec<&Copper> = own.collect();
        let count = own.len().max(1) as i64;
        let sum = own.iter().fold((0, 0), |(x, y), copper| {
            let middle = copper.blob.middle();
            (x + middle.x / count, y + middle.y / count)
        });
        let middle = match own.is_empty() {
            true => project.board.parts[&id].at,
            false => Point { x: sum.0, y: sum.1 },
        };
        let pads = own.into_iter().filter_map(|copper| {
            let (first, last) = copper.layers.ends()?;
            let layer = *self.layers.get(first).filter(|_| first == last)?;
            Some(Pad {
                net: &metal.nets[copper.net? as usize],
                out: way_out(&copper.blob, middle),
                copper,
                layer,
            })
        });
        pads.collect()
    }

    /// Whether a pad needs a via.
    fn is_to_lead_out(&self, project: &Project, pad: &Pad, which: FanOut) -> bool {
        let scene = &self.scene;
        let (metal, links) = (&scene.metal, &scene.links);
        let near = metal.copper_near(&pad.copper.blob.area(), 0).into_iter();
        let mut near = near.map(|number| &metal.copper[number]);
        let is_led = near.any(|other| {
            other.owner != pad.copper.owner
                && other.net == pad.copper.net
                && !other.layers.common(pad.copper.layers).is_empty()
                && other.blob.gap(&pad.copper.blob).width <= 0.0
        });
        if is_led {
            return false;
        }
        let number = (metal.copper.iter()).position(|copper| std::ptr::eq(copper, pad.copper));
        let own = number.map(|number| links.group(number));
        let copper = metal.copper.iter().enumerate();
        let copper = copper.filter(|(_, copper)| copper.net == pad.copper.net);
        let mut copper = copper.map(|(number, _)| links.group(number));
        let is_open = copper.any(|group| Some(group) != own);
        match which {
            FanOut::Open => is_open || self.has_zone_beyond(project, pad),
            FanOut::ToZones => self.has_zone_beyond(project, pad),
        }
    }

    /// Whether the net of a pad has a zone on another layer, and none on its
    /// own that it is connected to.
    fn has_zone_beyond(&self, project: &Project, pad: &Pad) -> bool {
        let fills = self.scene.fills.iter();
        let mut fills = fills.filter(|fill| fill.net == pad.copper.net && fill.layer == pad.layer);
        let is_on_one = fills.any(|fill| !fill.coast.touched(&pad.copper.blob).is_empty());
        let mut zones = project.board.zones.values();
        !is_on_one && zones.any(|zone| is_beyond(zone, pad))
    }

    /// The best place for the via of a pad.
    fn spot_for(&self, project: &Project, moved: &Moved, pad: &Pad, which: FanOut) -> Option<Spot> {
        // The board as it is, and with the vias of other pads.
        let bare = Ground::new(&self.scene);
        let ground = Ground::with(&self.scene, moved, Whom::All);
        let from = pad.copper.blob.middle();
        let is_right = |at: Point| {
            let mut zones = project.board.zones.values();
            which == FanOut::Open
                || zones.any(|zone| is_beyond(zone, pad) && is_inside(at, &zone.contour.points()))
        };
        let sizes = self.via_sizes(project, Some(pad.net), from);
        let spot = |side: (i64, i64), far: i64| {
            let at = Point {
                x: from.x.saturating_add(side.0 * far),
                y: from.y.saturating_add(side.1 * far),
            };
            let via = Via {
                at,
                size: sizes.via,
                drill: sizes.drill,
                net: Some(pad.net.to_string()),
                ..Via::default()
            };
            let form = [Blob::line(from, at, 0)];
            let track = Track {
                from,
                to: at,
                width: self
                    .sizes(Kind::Track, Some(pad.net), &form, pad.copper.layers)
                    .width,
                layer: pad.layer,
                net: Some(pad.net.to_string()),
            };
            (track, via)
        };
        // A via on a pad would draw the solder away from it.
        let least = sizes.clearance.max(1) as f64;
        let has_room = |ground: &Ground, side: (i64, i64), far: i64| {
            let (track, via) = spot(side, far);
            let planned = self.scene.planned_via(project, &via);
            planned.blob.gap(&pad.copper.blob).width >= least
                && is_right(via.at)
                && ground.has_room(&planned)
                && ground.has_room(&self.scene.planned_track(project, &track))
        };
        let spots = SIDES.iter().zip(0_u8..).filter_map(|(side, way)| {
            let far = nearest_room(sizes.via, &|far| has_room(&bare, *side, far), &|far| {
                has_room(&ground, *side, far)
            })?;
            let (track, via) = spot(*side, far);
            let cost = length(from, via.at) + i64::from(turned(way, pad.out)) * TURN;
            Some(Spot { cost, track, via })
        });
        spots.min_by_key(|spot| spot.cost)
    }
}

/// Whether a zone is one that a via leads from a pad to.
fn is_beyond(zone: &nova_core::Zone, pad: &Pad) -> bool {
    zone.net.as_deref() == Some(pad.net) && zone.layers.iter().any(|layer| *layer != pad.layer)
}

/// The way out of a part with its middle at a point: along a long pad, or else
/// halfway between the sides.
fn way_out(pad: &Blob, middle: Point) -> u8 {
    let (at, area) = (pad.middle(), pad.area());
    let (wide, high) = (area.to.x - area.from.x, area.to.y - area.from.y);
    let sign = |far: i64| if far < 0 { -1 } else { 1 };
    let (x, y) = (sign(at.x - middle.x), sign(at.y - middle.y));
    let way = match (wide * 10 > high * LONG, high * 10 > wide * LONG) {
        (true, _) => (x, 0),
        (_, true) => (0, y),
        _ => (x, y),
    };
    let (x, y) = way;
    heading(Point::default(), Point { x, y }).unwrap_or_default()
}

/// The nearest place in a direction where there is room, or the middle of it if
/// that room is narrow, as between four balls. `size` is that of what is put
/// there, and `is_bare` whether there is room if nothing else is put there.
fn nearest_room(
    size: i64,
    is_bare: &dyn Fn(i64) -> bool,
    has_room: &dyn Fn(i64) -> bool,
) -> Option<i64> {
    let steps = FARTHEST / STEP;
    let first = (1..=steps).find(|step| has_room(step * STEP))?;
    // Between a place that is right and one that is not.
    let border = |is_right: &dyn Fn(i64) -> bool, right: i64, wrong: i64| {
        let (mut right, mut wrong) = (right, wrong);
        while (right - wrong).abs() > 1_000 {
            let middle = (right + wrong) / 2;
            match is_right(middle) {
                true => right = middle,
                false => wrong = middle,
            }
        }
        right
    };
    let from = border(has_room, first * STEP, (first - 1) * STEP);
    let last = (first..=first + size / STEP).find(|step| !is_bare((step + 1) * STEP));
    let middle = last.map(|last| {
        let to = border(is_bare, last * STEP, (last + 1) * STEP);
        (from + to) / 2
    });
    let round = |far: i64| (far + ROUND / 2) / ROUND * ROUND;
    let up = (from + ROUND - 1) / ROUND * ROUND;
    let places = [middle.map(round), middle, Some(up), Some(from)];
    places.into_iter().flatten().find(|far| has_room(*far))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_room_is_taken_in_its_middle() {
        let room = |from: i64, to: i64| move |far: i64| (from..=to).contains(&far);
        let nearest_room = |size, room: &dyn Fn(i64) -> bool| nearest_room(size, room, room);
        let size = 450_000;
        assert_eq!(nearest_room(size, &room(520_300, 611_700)), Some(570_000));
        assert_eq!(nearest_room(size, &room(520_300, i64::MAX)), Some(530_000));
        assert_eq!(nearest_room(size, &room(FARTHEST + 1, i64::MAX)), None);
        // Even where it is narrower than a step the place is right.
        let far = nearest_room(size, &room(598_000, 602_500)).unwrap();
        assert!((598_000..=602_500).contains(&far));
    }
}
