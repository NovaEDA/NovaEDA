//! Places and directions, with more digits than are drawn.

use crate::vector::{cross, dot, minus, plus, times};

pub(super) type Place = [f64; 3];

pub(super) fn length(a: Place) -> f64 {
    dot(a, a).sqrt()
}

/// The same direction with the length 1, unless it has no length.
pub(super) fn direction(a: Place) -> Option<Place> {
    let length = length(a);
    (length > 1e-12 && length.is_finite()).then(|| times(a, 1.0 / length))
}

/// The place that is so far on the way from one to the other.
pub(super) fn between(a: Place, b: Place, part: f64) -> Place {
    plus(a, times(minus(b, a), part))
}

/// How far a place is from the line from `a` to `b`.
pub(super) fn distance_to_line(place: Place, a: Place, b: Place) -> f64 {
    let (along, to) = (minus(b, a), minus(place, a));
    let much = dot(along, along);
    let part = match much > 0.0 {
        true => (dot(to, along) / much).clamp(0.0, 1.0),
        false => 0.0,
    };
    length(minus(to, times(along, part)))
}

/// Three axes at a place, all of the length 1 and at right angles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Frame {
    pub at: Place,
    pub axes: [Place; 3],
}

impl Frame {
    /// Where everything is seen from.
    pub(super) const HERE: Self = Frame {
        at: [0.0; 3],
        axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    };

    /// Axes of which the last goes along `z`, and the first as much along `x`
    /// as it can.
    pub(super) fn new(at: Place, z: Option<Place>, x: Option<Place>) -> Self {
        let z = z.and_then(direction).unwrap_or(Frame::HERE.axes[2]);
        let beside = |x: Place| direction(minus(x, times(z, dot(x, z))));
        let [some, other, _] = Frame::HERE.axes;
        let x = x.and_then(beside).or_else(|| beside(some));
        let x = x.or_else(|| beside(other)).unwrap_or(some);
        Frame {
            at,
            axes: [x, cross(z, x), z],
        }
    }

    /// A direction along the axes, as it is seen from outside.
    pub(super) fn turn(&self, [x, y, z]: Place) -> Place {
        let [a, b, c] = self.axes;
        plus(plus(times(a, x), times(b, y)), times(c, z))
    }

    /// A place along the axes, as it is seen from outside.
    pub(super) fn place(&self, place: Place) -> Place {
        plus(self.at, self.turn(place))
    }

    /// Where a place is along the axes.
    pub(super) fn find(&self, place: Place) -> Place {
        let to = minus(place, self.at);
        self.axes.map(|axis| dot(axis, to))
    }

    /// Something in this frame that is in another frame there.
    pub(super) fn then(&self, inner: &Frame) -> Frame {
        Frame {
            at: self.place(inner.at),
            axes: inner.axes.map(|axis| self.turn(axis)),
        }
    }

    /// Outside, as it is seen from here.
    pub(super) fn back(&self) -> Frame {
        Frame {
            at: self.find([0.0; 3]),
            axes: Frame::HERE
                .axes
                .map(|outside| self.axes.map(|axis| dot(axis, outside))),
        }
    }
}

/// How far an arc goes from one place to the next, so that the straight lines
/// between them are not further from it than `fine`.
pub(super) fn arc_step(radius: f64, fine: f64) -> f64 {
    let step = 2.0 * (1.0 - fine / radius.abs().max(fine)).acos();
    step.clamp(3f64.to_radians(), 30f64.to_radians())
}

/// Cuts a length into steps that are not longer than one, and gives where they
/// begin, without the start.
pub(super) fn even(from: f64, to: f64, step: f64) -> impl Iterator<Item = f64> {
    let count = ((to - from).abs() / step - 1e-6).ceil().max(1.0);
    (1..count as usize).map(move |number| from + (to - from) * number as f64 / count)
}

/// How often one curve is cut at the most. What is left is cut more coarsely
/// then. Real ones need a tenth of it.
const MOST_CUTS: usize = 50_000;

/// Finds where a curve has to be cut so that straight lines are as good as it,
/// and adds what is between `from` and `to`. All of `curves` are cut there.
pub(super) fn refine(
    curves: &[&dyn Fn(f64) -> Place],
    [from, to]: [f64; 2],
    fine: f64,
    depth: usize,
    cuts: &mut Vec<f64>,
) {
    let middle = from + (to - from) / 2.0;
    let is_bent = |curve: &&dyn Fn(f64) -> Place| {
        let places = [0.0, 0.25, 0.5, 0.75, 1.0].map(|part| curve(from + (to - from) * part));
        let [a, b, c, d, e] = places;
        let off = |place| distance_to_line(place, a, e);
        let far = off(b).max(off(c)).max(off(d));
        // Small ones only have to look round.
        let turned = direction(minus(c, a)).zip(direction(minus(e, c)));
        let is_sharp = turned.is_some_and(|(a, b)| dot(a, b) < 0.96);
        far > fine || (is_sharp && far > fine / 50.0)
    };
    let is_enough = depth == 0 || cuts.len() >= MOST_CUTS;
    if is_enough || middle == from || middle == to || !curves.iter().any(is_bent) {
        return;
    }
    refine(curves, [from, middle], fine, depth - 1, cuts);
    cuts.push(middle);
    refine(curves, [middle, to], fine, depth - 1, cuts);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_near(a: Place, b: Place) -> bool {
        length(minus(a, b)) < 1e-9
    }

    #[test]
    fn a_frame_and_the_way_back_are_nothing() {
        let frame = Frame::new(
            [1.0, -2.0, 3.0],
            Some([1.0, 2.0, 0.5]),
            Some([0.0, 3.0, 1.0]),
        );
        let place = [0.3, 0.4, -5.0];
        assert!(is_near(frame.find(frame.place(place)), place));
        let both = frame.back().then(&frame);
        assert!(is_near(both.place(place), place));
        // Without directions, or with two that are the same, some are taken.
        assert_eq!(Frame::new([0.0; 3], None, None), Frame::HERE);
        let same = Frame::new([0.0; 3], Some([2.0, 0.0, 0.0]), Some([1.0, 0.0, 0.0]));
        assert!(is_near(cross(same.axes[0], same.axes[1]), [1.0, 0.0, 0.0]));
    }

    #[test]
    fn arcs_are_cut_as_finely_as_is_needed() {
        assert!(arc_step(0.01, 0.01) > arc_step(5.0, 0.01));
        assert!(arc_step(5.0, 0.01) > arc_step(5000.0, 0.01));
        assert_eq!(even(0.0, 1.0, 0.5).collect::<Vec<_>>(), [0.5]);
        assert_eq!(even(1.0, 0.0, 2.0).count(), 0);
        let circle = |angle: f64| [angle.cos(), angle.sin(), 0.0];
        let mut cuts = Vec::new();
        refine(&[&circle], [0.0, 6.0], 0.01, 20, &mut cuts);
        assert!(cuts.is_sorted() && (12..40).contains(&cuts.len()));
    }
}
