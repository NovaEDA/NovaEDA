//! Surfaces in space. Each place on one has two numbers: how far across it
//! is, and how far up.

use std::f64::consts::{FRAC_PI_2, PI};

use super::curve::Curve;
use super::space::{Frame, Place, arc_step, direction, even, length, refine};
use super::spline::{Knots, place_of};
use crate::vector::{cross, dot, minus, plus, times};

/// How often a surface may be cut in two in each direction.
const DEPTH: usize = 6;

/// What is nearer to an axis than this part of its size is on it.
const ON_AXIS: f64 = 1e-6;

/// A surface that is a line or a circle turned around an axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Round {
    Cylinder {
        radius: f64,
    },
    /// `slope` is how much wider it gets for each length up.
    Cone {
        radius: f64,
        slope: f64,
    },
    Sphere {
        radius: f64,
    },
    Torus {
        ring: f64,
        radius: f64,
    },
}

impl Round {
    /// How far out and up the place with a number is, and where it goes from
    /// there.
    fn profile(&self, v: f64) -> ([f64; 2], [f64; 2]) {
        let (sin, cos) = v.sin_cos();
        match *self {
            Round::Cylinder { radius } => ([radius, v], [0.0, 1.0]),
            Round::Cone { radius, slope } => ([radius + v * slope, v], [slope, 1.0]),
            Round::Sphere { radius } => ([radius * cos, radius * sin], [-sin, cos]),
            Round::Torus { ring, radius } => ([ring + radius * cos, radius * sin], [-sin, cos]),
        }
    }

    /// The number of a place that is so far out and up.
    fn find(&self, out: f64, up: f64) -> f64 {
        match *self {
            Round::Cylinder { .. } | Round::Cone { .. } => up,
            Round::Sphere { .. } => up.atan2(out),
            Round::Torus { ring, .. } => up.atan2(out - ring),
        }
    }

    fn size(&self) -> f64 {
        match *self {
            Round::Cylinder { radius } | Round::Cone { radius, .. } | Round::Sphere { radius } => {
                radius
            }
            Round::Torus { ring, radius } => ring + radius,
        }
    }
}

/// A surface that is pulled by a net of points.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Sheet {
    knots: [Knots; 2],
    /// All that go up at the first place across, then those at the next.
    points: Vec<[f64; 4]>,
    /// How many go up.
    row: usize,
    /// Some places on it, to begin with when one is looked for.
    samples: Vec<([f64; 2], Place)>,
    size: f64,
    is_closed: [bool; 2],
    /// Whether its lower and upper ends are only a place.
    is_pointed: [bool; 2],
    /// Whether across and up are the other way around than they were given, so
    /// that it faces the other way.
    is_turned: bool,
}

impl Sheet {
    /// There have to be as many points as the knots are for.
    pub(super) fn new(knots: [Knots; 2], points: Vec<[f64; 4]>, row: usize) -> Self {
        let mut sheet = Sheet {
            knots,
            points,
            row,
            samples: Vec::new(),
            size: 0.0,
            is_closed: [false; 2],
            is_pointed: [false; 2],
            is_turned: false,
        };
        let ends_across = sheet.look_around();
        // One that goes around does so across, and not up, and ends in places
        // below and above, as a ball does.
        let is_other_way = match sheet.is_closed {
            [false, true] => true,
            [true, false] => false,
            _ => ends_across && sheet.is_pointed == [false; 2],
        };
        if is_other_way {
            let points = (0..row).flat_map(|up| sheet.points.iter().skip(up).step_by(row));
            sheet.points = points.copied().collect();
            sheet.row = sheet.points.len() / row;
            sheet.knots.reverse();
            sheet.is_turned = true;
            sheet.look_around();
        }
        sheet
    }

    /// Finds out about its shape. Returns whether its left or its right end is
    /// only a place.
    fn look_around(&mut self) -> bool {
        let sheet = self;
        let [across, up] = (sheet.knots.each_ref()).map(|knots| {
            let each = 8 / (knots.inner().len() + 1);
            knots.samples(each.max(2))
        });
        let samples = across.iter().flat_map(|u| up.iter().map(|v| [*u, *v]));
        sheet.samples = samples.map(|at| (at, sheet.at(at).0)).collect();
        let place = |u: usize, v: usize| sheet.samples[u * up.len() + v].1;
        let first = place(0, 0);
        let far = |(_, place): &(_, Place)| length(minus(*place, first));
        let size = sheet.samples.iter().map(far).fold(0.0, f64::max);
        let is_same = |a: Place, b: Place| length(minus(a, b)) < 1e-6 * size;
        let (last_u, last_v) = (across.len() - 1, up.len() - 1);
        let is_closed = [
            (0..=last_v).all(|v| is_same(place(0, v), place(last_u, v))),
            (0..=last_u).all(|u| is_same(place(u, 0), place(u, last_v))),
        ];
        let is_pointed =
            [0, last_v].map(|v| (0..=last_u).all(|u| is_same(place(0, v), place(u, v))));
        let ends_across =
            [0, last_u].map(|u| (0..=last_v).all(|v| is_same(place(u, 0), place(u, v))));
        (sheet.size, sheet.is_closed, sheet.is_pointed) = (size, is_closed, is_pointed);
        ends_across.contains(&true)
    }

    /// How many points pull at each place.
    fn weight(&self) -> usize {
        self.knots[0].weight() * self.knots[1].weight()
    }

    /// The place with two numbers, and where the surface goes from there
    /// across and up.
    fn at(&self, at: [f64; 2]) -> (Place, [Place; 2]) {
        let inside = |axis: usize| {
            let [low, high] = self.knots[axis].range();
            match self.is_closed[axis] && !(low..=high).contains(&at[axis]) {
                true => low + (at[axis] - low).rem_euclid(high - low),
                false => at[axis].clamp(low, high),
            }
        };
        let across = self.knots[0].basis(inside(0));
        let up = self.knots[1].basis(inside(1));
        let mut sums = [[0.0; 4]; 3];
        for (number, [u, du]) in across.parts().iter().enumerate() {
            let from = (across.first + number) * self.row + up.first;
            for (point, [v, dv]) in self.points[from..].iter().zip(up.parts()) {
                for (sum, part) in sums.iter_mut().zip([u * v, du * v, u * dv]) {
                    (sum.iter_mut().zip(point)).for_each(|(sum, value)| *sum += value * part);
                }
            }
        }
        place_of(sums[0], [sums[1], sums[2]])
    }

    /// Goes from a place on it to one that is nearer to another place, as long
    /// as there is one. Returns how far it is from there too.
    fn approach(&self, place: Place, mut at: [f64; 2]) -> (f64, [f64; 2]) {
        let mut best = (f64::MAX, at);
        let ranges = self.knots.each_ref().map(Knots::range);
        for _ in 0..15 {
            let (here, [u, v]) = self.at(at);
            let to = minus(place, here);
            if length(to) < best.0 {
                best = (length(to), at);
            }
            let (uu, uv, vv) = (dot(u, u), dot(u, v), dot(v, v));
            let (tu, tv) = (dot(to, u), dot(to, v));
            let much = uu * vv - uv * uv;
            let step = match much > 1e-9 * uu * vv && much > 0.0 {
                true => [(tu * vv - tv * uv) / much, (tv * uu - tu * uv) / much],
                // Only one of the directions leads anywhere.
                false if uu > vv => [tu / uu, 0.0],
                false if vv > 0.0 => [0.0, tv / vv],
                false => break,
            };
            let mut moved = 0.0f64;
            for (axis, [low, high]) in ranges.into_iter().enumerate() {
                let all = high - low;
                let mut next = at[axis] + step[axis].clamp(-all / 4.0, all / 4.0);
                if !self.is_closed[axis] {
                    next = next.clamp(low, high);
                }
                moved = moved.max((next - at[axis]).abs() / all);
                at[axis] = next;
            }
            if moved < 1e-12 {
                break;
            }
        }
        best
    }

    fn find(&self, place: Place, near: Option<[f64; 2]>) -> [f64; 2] {
        let near = near.map(|near| self.approach(place, near));
        if let Some((_, at)) = near.filter(|(far, _)| *far < 1e-5 * self.size) {
            return at;
        }
        let far = |(_, at): &&([f64; 2], Place)| length(minus(*at, place));
        let first = (self.samples.iter()).min_by(|a, b| far(a).total_cmp(&far(b)));
        let first = first.map(|(at, _)| self.approach(place, *at));
        let found = near.into_iter().chain(first);
        let found = found.min_by(|a, b| a.0.total_cmp(&b.0));
        found.map_or([0.0; 2], |(_, at)| at)
    }

    /// The place, and what is straight out of the surface there.
    fn normal(&self, at: [f64; 2]) -> (Place, Place) {
        let (place, [u, v]) = self.at(at);
        let is_flat = |normal: Place| length(normal) <= 1e-6 * length(u).max(length(v)).powi(2);
        let mut normal = cross(u, v);
        if is_flat(normal) {
            // At a point of it, that beside it counts.
            let beside = [0, 1].map(|axis| {
                let [low, high] = self.knots[axis].range();
                at[axis] + (low + (high - low) / 2.0 - at[axis]) * 1e-3
            });
            let (_, [u, v]) = self.at(beside);
            normal = cross(u, v);
        }
        (place, normal)
    }
}

/// A surface.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Surface {
    Plane(Frame),
    /// Around the last axis.
    Round {
        frame: Frame,
        shape: Round,
    },
    /// A curve that is turned around the last axis.
    Turned {
        frame: Frame,
        curve: Curve,
        /// How far the curve is turned already, where it is farthest out.
        start: f64,
        /// How far out it is there.
        size: f64,
    },
    /// A curve that is moved along a line.
    Swept {
        curve: Curve,
        /// As it is seen along that line.
        flat: Curve,
        along: Place,
    },
    Sheet(Box<Sheet>),
}

/// The numbers of a place, and which of them could be any other too, as at the
/// pole of a sphere.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Found {
    pub at: [f64; 2],
    pub is_free: [bool; 2],
}

impl Surface {
    /// A curve turned around the last axis of a frame.
    pub(super) fn turned(frame: Frame, curve: Curve) -> Self {
        let [low, high] = curve.range().unwrap_or([0.0, 1.0]);
        let samples = (0..=16).map(|number| {
            let at = low + (high - low) * f64::from(number) / 16.0;
            let [x, y, _] = frame.find(curve.at(at).0);
            (x.hypot(y), y.atan2(x))
        });
        let farthest = samples.max_by(|a, b| a.0.total_cmp(&b.0));
        let (size, start) = farthest.unwrap_or_default();
        Surface::Turned {
            frame,
            curve,
            start,
            size,
        }
    }

    pub(super) fn swept(curve: Curve, along: Place) -> Self {
        Surface::Swept {
            flat: curve.flat(along),
            curve,
            along,
        }
    }

    /// Whether it faces the other way than it was given.
    pub(super) fn is_turned(&self) -> bool {
        matches!(self, Surface::Sheet(sheet) if sheet.is_turned)
    }

    pub(super) fn is_flat(&self) -> bool {
        matches!(self, Surface::Plane(_))
    }

    /// The place with two numbers, and the direction straight out of the
    /// surface there.
    pub(super) fn at(&self, [u, v]: [f64; 2]) -> (Place, Place) {
        let (place, normal) = match self {
            Surface::Plane(frame) => (frame.place([u, v, 0.0]), frame.axes[2]),
            Surface::Round { frame, shape } => {
                let ([out, up], [wider, higher]) = shape.profile(v);
                let (sin, cos) = u.sin_cos();
                let side = if out < 0.0 { -1.0 } else { 1.0 };
                let normal = [side * higher * cos, side * higher * sin, -side * wider];
                (frame.place([out * cos, out * sin, up]), frame.turn(normal))
            }
            Surface::Turned { frame, curve, .. } => {
                let turned = |place: Place| {
                    let [x, y, z] = place;
                    let (sin, cos) = u.sin_cos();
                    [x * cos - y * sin, x * sin + y * cos, z]
                };
                let look = |v: f64| {
                    let (place, along) = curve.at(v);
                    let along = Frame {
                        at: [0.0; 3],
                        ..*frame
                    }
                    .find(along);
                    (turned(frame.find(place)), turned(along))
                };
                let (place, along) = look(v);
                let normal = |[x, y, _]: Place, along: Place| cross([-y, x, 0.0], along);
                let mut out = normal(place, along);
                if let (None, Some([low, high])) = (direction(out), curve.range()) {
                    // On the axis, that beside it counts.
                    let (place, along) = look(v + (low + (high - low) / 2.0 - v) * 1e-3);
                    out = normal(place, along);
                }
                (frame.place(place), frame.turn(out))
            }
            Surface::Swept { curve, along, .. } => {
                let (place, across) = curve.at(u);
                (plus(place, times(*along, v)), cross(across, *along))
            }
            Surface::Sheet(sheet) => sheet.normal([u, v]),
        };
        (place, direction(normal).unwrap_or([0.0, 0.0, 1.0]))
    }

    /// The numbers of the place on it that is nearest, or at least near. It is
    /// looked for around `near` first.
    pub(super) fn find(&self, place: Place, near: Option<[f64; 2]>) -> Found {
        let mut is_free = [false; 2];
        let at = match self {
            Surface::Plane(frame) => {
                let [x, y, _] = frame.find(place);
                [x, y]
            }
            Surface::Round { frame, shape } => {
                let [x, y, z] = frame.find(place);
                let out = x.hypot(y);
                is_free[0] = out < ON_AXIS * shape.size().max(z.abs());
                [y.atan2(x), shape.find(out, z)]
            }
            Surface::Turned {
                frame,
                curve,
                start,
                size,
            } => {
                let [x, y, z] = frame.find(place);
                let out = x.hypot(y);
                is_free[0] = out < ON_AXIS * size;
                // Turned back to where the curve is, or to the other side.
                let (sin, cos) = start.sin_cos();
                let found = [out, -out].map(|out| {
                    let place = frame.place([out * cos, out * sin, z]);
                    let v = curve.find(place);
                    (length(minus(curve.at(v).0, place)), v)
                });
                let v = match found[1].0 < found[0].0 - 1e-6 * size {
                    true => found[1].1,
                    false => found[0].1,
                };
                let [there_x, there_y, _] = frame.find(curve.at(v).0);
                [y.atan2(x) - there_y.atan2(there_x), v]
            }
            Surface::Swept { curve, flat, along } => {
                let much = dot(*along, *along).max(f64::MIN_POSITIVE);
                let seen = minus(place, times(*along, dot(place, *along) / much));
                let u = flat.find(seen);
                [u, dot(minus(place, curve.at(u).0), *along) / much]
            }
            Surface::Sheet(sheet) => {
                let at = sheet.find(place, near);
                let (_, moves) = sheet.at(at);
                let [u, v] = moves.map(length);
                let ranges = sheet.knots.each_ref().map(Knots::range);
                let [u, v] = [
                    u * (ranges[0][1] - ranges[0][0]),
                    v * (ranges[1][1] - ranges[1][0]),
                ];
                is_free = [u, v].map(|moves| moves < 1e-5 * sheet.size);
                at
            }
        };
        Found { at, is_free }
    }

    /// How much there is to do to find a place on it.
    pub(super) fn work(&self) -> usize {
        match self {
            Surface::Plane(_) | Surface::Round { .. } => 1,
            Surface::Turned { curve, .. } => 2 * curve.work(),
            Surface::Swept { flat, .. } => flat.work(),
            Surface::Sheet(sheet) => 5 * sheet.weight() + sheet.samples.len() / 4,
        }
    }

    /// How much there is to do to know where a place on it is.
    pub(super) fn place_work(&self) -> usize {
        match self {
            Surface::Plane(_) | Surface::Round { .. } => 5,
            Surface::Turned { curve, .. } | Surface::Swept { curve, .. } => curve.place_work(),
            Surface::Sheet(sheet) => 5 + sheet.weight(),
        }
    }

    /// How much there is to do to find out where to cut it.
    pub(super) fn cut_work(&self) -> usize {
        match self {
            Surface::Plane(_) | Surface::Round { .. } => 1,
            Surface::Turned { curve, .. } | Surface::Swept { curve, .. } => curve.cut_work(),
            Surface::Sheet(sheet) => {
                let pieces = sheet.knots.each_ref().map(|knots| knots.inner().len() + 1);
                (pieces[0] + pieces[1]) * sheet.weight() * 50
            }
        }
    }

    /// How far the numbers across and up go until they are where they began,
    /// if they come back.
    pub(super) fn periods(&self) -> [Option<f64>; 2] {
        match self {
            Surface::Plane(_) => [None; 2],
            Surface::Round { shape, .. } => {
                let is_ring = matches!(shape, Round::Torus { .. });
                [Some(2.0 * PI), is_ring.then_some(2.0 * PI)]
            }
            Surface::Turned { curve, .. } => [Some(2.0 * PI), curve.period()],
            Surface::Swept { curve, .. } => [curve.period(), None],
            Surface::Sheet(sheet) => [0, 1].map(|axis| {
                let [low, high] = sheet.knots[axis].range();
                sheet.is_closed[axis].then_some(high - low)
            }),
        }
    }

    /// Where it ends in a place below and above, such as at the poles of a
    /// sphere. Nothing goes around a face there.
    pub(super) fn poles(&self) -> [Option<f64>; 2] {
        match self {
            Surface::Round { shape, .. } => match *shape {
                Round::Sphere { .. } => [Some(-FRAC_PI_2), Some(FRAC_PI_2)],
                Round::Cone { radius, slope } if slope > 0.0 => [Some(-radius / slope), None],
                Round::Cone { radius, slope } if slope < 0.0 => [None, Some(-radius / slope)],
                _ => [None; 2],
            },
            Surface::Turned {
                frame, curve, size, ..
            } => match curve.range() {
                Some(range) => range.map(|end| {
                    let [x, y, _] = frame.find(curve.at(end).0);
                    (x.hypot(y) < ON_AXIS * size).then_some(end)
                }),
                None => [None; 2],
            },
            Surface::Sheet(sheet) => {
                let range = sheet.knots[1].range();
                [0, 1].map(|end| sheet.is_pointed[end].then_some(range[end]))
            }
            _ => [None; 2],
        }
    }

    /// Where to cut it across, or up, for flat pieces to be as good. `ranges`
    /// is how far the piece goes in both directions.
    pub(super) fn cuts(&self, axis: usize, ranges: [[f64; 2]; 2], fine: f64) -> Vec<f64> {
        let [from, to] = ranges[axis];
        match self {
            Surface::Plane(_) => Vec::new(),
            Surface::Round { shape, .. } => {
                let radius = match (axis, *shape) {
                    (0, shape) => {
                        let widest = ranges[1].map(|v| shape.profile(v).0[0].abs());
                        match shape {
                            Round::Cone { .. } => widest[0].max(widest[1]),
                            _ => shape.size(),
                        }
                    }
                    (_, Round::Sphere { radius } | Round::Torus { radius, .. }) => radius,
                    _ => return Vec::new(),
                };
                even(from, to, arc_step(radius, fine)).collect()
            }
            Surface::Turned { size, .. } if axis == 0 => {
                even(from, to, arc_step(*size, fine)).collect()
            }
            Surface::Turned { curve, .. } => curve.cuts(from, to, fine),
            Surface::Swept { curve, .. } if axis == 0 => curve.cuts(from, to, fine),
            Surface::Swept { .. } => Vec::new(),
            Surface::Sheet(sheet) => {
                let [low, high] = ranges[1 - axis];
                let lines = [0.0, 0.25, 0.5, 0.75, 1.0].map(|part| {
                    let beside = low + (high - low) * part;
                    move |t: f64| {
                        let at = if axis == 0 { [t, beside] } else { [beside, t] };
                        sheet.at(at).0
                    }
                });
                let lines = lines.each_ref().map(|line| line as &dyn Fn(f64) -> Place);
                sheet.knots[axis].cuts([from, to], sheet.is_closed[axis], |pair, cuts| {
                    refine(&lines, pair, fine, DEPTH, cuts);
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::step::curve::{Conic, Spline};

    fn circle(at: Place, radius: f64) -> Curve {
        Curve::Conic {
            kind: Conic::Ellipse,
            at,
            a: [radius, 0.0, 0.0],
            b: [0.0, 0.0, radius],
        }
    }

    fn sheet() -> Surface {
        let knots = || Knots::even(2, 4, true).unwrap();
        let points = (0..16).map(|number| {
            let (x, y) = (f64::from(number / 4), f64::from(number % 4));
            let weight = 1.0 + x / 5.0;
            [x * weight, y * weight, (x * y - x) * 0.2 * weight, weight]
        });
        let sheet = Sheet::new([knots(), knots()], points.collect(), 4);
        Surface::Sheet(Box::new(sheet))
    }

    #[test]
    fn places_are_found_on_every_kind_of_surface() {
        let frame = Frame::new([1.0, 2.0, 3.0], Some([1.0, 1.0, 3.0]), None);
        let line = Curve::Line {
            at: [1.0, 0.0, 0.0],
            along: [1.0, 0.0, 2.0],
        };
        let pulls = [[2.0, 0.0], [3.0, 1.0], [2.0, 2.0]];
        let points = pulls.map(|[x, z]| [x, 0.0, z, 1.0]).to_vec();
        let bent = Curve::Spline(Spline::new(Knots::even(2, 3, true).unwrap(), points));
        let round = |shape| Surface::Round { frame, shape };
        for surface in [
            Surface::Plane(frame),
            round(Round::Cylinder { radius: 2.0 }),
            round(Round::Cone {
                radius: 1.0,
                slope: 0.5,
            }),
            round(Round::Sphere { radius: 3.0 }),
            round(Round::Torus {
                ring: 3.0,
                radius: 1.0,
            }),
            Surface::turned(Frame::HERE, line),
            Surface::turned(Frame::HERE, bent),
            Surface::turned(Frame::HERE, circle([5.0, 0.0, 0.0], 1.0)),
            Surface::swept(circle([0.0; 3], 1.0), [0.2, 2.0, 0.1]),
            sheet(),
        ] {
            for at in [[0.1, 0.2], [0.7, 0.9], [0.5, 0.5]] {
                let (place, normal) = surface.at(at);
                let found = surface.find(place, None);
                assert!(!found.is_free[0] && !found.is_free[1]);
                let (again, _) = surface.at(found.at);
                assert!(length(minus(again, place)) < 1e-6, "{surface:?} {at:?}");
                // What is beside it to the right and above are counter-
                // clockwise, as seen from outside.
                let right = minus(surface.at([at[0] + 1e-5, at[1]]).0, place);
                let above = minus(surface.at([at[0], at[1] + 1e-5]).0, place);
                let out = direction(cross(right, above)).unwrap();
                assert!(length(minus(out, normal)) < 1e-3, "{surface:?} {at:?}");
            }
        }
    }

    #[test]
    fn at_a_pole_any_direction_is_right() {
        let sphere = Surface::Round {
            frame: Frame::HERE,
            shape: Round::Sphere { radius: 2.0 },
        };
        let found = sphere.find([0.0, 0.0, 2.0], None);
        assert_eq!((found.at[1], found.is_free), (FRAC_PI_2, [true, false]));
        assert_eq!(sphere.poles(), [Some(-FRAC_PI_2), Some(FRAC_PI_2)]);
        // A sheet that ends in a place.
        let knots = || Knots::even(1, 2, true).unwrap();
        let points = vec![
            [0.0, 0.0, 0.0, 1.0],
            [5.0, 5.0, 0.0, 1.0],
            [9.0, 0.0, 0.0, 1.0],
            [5.0, 5.0, 0.0, 1.0],
        ];
        let sheet = Surface::Sheet(Box::new(Sheet::new([knots(), knots()], points, 2)));
        assert_eq!(sheet.poles(), [None, Some(1.0)]);
        let found = sheet.find([5.0, 5.0, 0.0], None);
        assert_eq!(found.is_free, [true, false]);
        assert_eq!(sheet.at([0.3, 1.0]).1, [0.0, 0.0, 1.0]);
    }
}
