//! The tracks of two nets that carry a signal together: how far apart they are
//! where they are side by side, and how long they are not.

use nova_core::units::format_mm;
use nova_core::{Point, Quantity, Track, distance};

use super::{Check, Fault, Rule, SLACK, is_less, is_more, less, more};
use crate::Owner;
use crate::copper::{Demand, Pair};

/// Lines are side by side if the sine of the angle between them is less.
const PARALLEL: f64 = 0.02;

/// How far the outer one of two lines goes on around a corner of 45 degrees
/// where the inner one has turned, for each millimeter between them.
const CORNER: f64 = 0.4143;

/// Two tracks of a pair that are side by side.
struct Beside {
    /// Which copper they are, the positive one first.
    copper: [usize; 2],
    /// How far they are apart.
    gap: f64,
    /// The middle of where they are so.
    at: Point,
    /// From where to where each of them is, measured along it.
    along: [(f64, f64); 2],
    wanted: Demand,
}

/// Where a track is next to another one, measured along it, and how far their
/// middles are apart there. Tracks that are not parallel are nowhere. A little
/// past the end of the other one it still is, so that corners count.
fn along(one: &Track, two: &Track) -> Option<((f64, f64), f64)> {
    let of = |point: Point| {
        let (x, y) = (point.x - one.from.x, point.y - one.from.y);
        (x as f64, y as f64)
    };
    let length = distance(one.from, one.to);
    let other = distance(two.from, two.to);
    if length < SLACK || other < SLACK {
        return None;
    }
    let (x, y) = of(one.to);
    let (x, y) = (x / length, y / length);
    let [from, to] = [two.from, two.to].map(|point| {
        let point = of(point);
        (point.0 * x + point.1 * y, point.1 * x - point.0 * y)
    });
    if (to.1 - from.1).abs() > PARALLEL * other {
        return None;
    }
    let (first, last) = (from.0.min(to.0).max(0.0), from.0.max(to.0).min(length));
    if last - first < SLACK {
        return None;
    }
    // They can be a little askew, so what is at the middle counts.
    let share = ((first + last) / 2.0 - from.0) / (to.0 - from.0);
    let apart = from.1 + share * (to.1 - from.1);
    let apart = apart.abs();
    let around = apart * CORNER;
    let on = ((first - around).max(0.0), (last + around).min(length));
    Some((on, apart))
}

impl Check<'_> {
    fn track(&self, number: usize) -> Option<&Track> {
        match self.metal.copper[number].owner {
            Owner::Track(id) => self.board.tracks.get(&id),
            _ => None,
        }
    }

    /// The tracks of a pair that are side by side. They are not if they are
    /// much farther apart than they should be.
    fn beside(&self, pair: &Pair) -> Vec<Beside> {
        let metal = self.metal;
        let [positive, negative] = pair.nets.map(Some);
        let mut found = Vec::new();
        for (number, copper) in metal.copper.iter().enumerate() {
            if copper.net != positive {
                continue;
            }
            let Some(one) = self.track(number) else {
                continue;
            };
            let of = |number: usize| {
                let layers = metal.copper[number].layers;
                self.of(Quantity::PairGap, metal.copper_case(number), layers)
            };
            let wanted = of(number);
            let far = |wanted: &Demand| 2 * wanted.most.unwrap_or(wanted.usual) + one.width;
            for other in metal.copper_near(&copper.blob.area(), far(&wanted)) {
                let next = &metal.copper[other];
                if next.net != negative || next.layers != copper.layers {
                    continue;
                }
                let Some(two) = self.track(other) else {
                    continue;
                };
                let (Some((on_one, apart)), Some((on_two, _))) = (along(one, two), along(two, one))
                else {
                    continue;
                };
                let wanted = wanted.and(of(other));
                let gap = apart - (one.width + two.width) as f64 / 2.0;
                if gap <= far(&wanted) as f64 {
                    let middle = (on_one.0 + on_one.1) / 2.0 / distance(one.from, one.to);
                    let between =
                        |from: i64, to: i64| from + ((to - from) as f64 * middle).round() as i64;
                    found.push(Beside {
                        copper: [number, other],
                        gap,
                        at: Point {
                            x: between(one.from.x, one.to.x),
                            y: between(one.from.y, one.to.y),
                        },
                        along: [on_one, on_two],
                        wanted,
                    });
                }
            }
        }
        found
    }

    /// What is wanted of both nets of a pair.
    fn of_pair(&self, quantity: Quantity, pair: &Pair) -> Demand {
        let of = |net: u32| {
            let net = &self.metal.nets[net as usize];
            self.metal.demands().of_net(quantity, net)
        };
        of(pair.nets[0]).and(of(pair.nets[1]))
    }
}

/// Pairs whose tracks are too near to each other, or too far apart.
pub(super) fn gaps(check: &Check) -> Vec<Fault> {
    let is_asked = |rule: &nova_core::CustomRule| rule.values.contains_key(&Quantity::PairGap);
    if !check.board.rules.custom.iter().any(is_asked) {
        return Vec::new();
    }
    let mut faults = Vec::new();
    for pair in check.metal.demands().pairs() {
        // Where they are too far apart they are not side by side, for which
        // there can be a rule of its own.
        let is_loose = check.of_pair(Quantity::Uncoupled, pair).most.is_some();
        for beside in check.beside(pair) {
            let (gap, wanted) = (beside.gap, &beside.wanted);
            if wanted.rule.is_none() {
                continue;
            }
            let [one, two] = beside.copper;
            let metal = check.metal;
            let layers = metal.copper[one].layers;
            let cases = [one, two].map(|number| metal.copper_case(number));
            let least = check.between(Quantity::Clearance, cases[0], cases[1], layers);
            let (name, by) = (&pair.name, check.by(wanted));
            // What is too near for all copper is found with that.
            let message = if is_less(gap, wanted.least) && !is_less(gap, least.least) {
                let less = less(gap, wanted.least);
                format!("Too near: the pair {name}, {less}{by}")
            } else if is_more(gap, wanted) && !is_loose {
                let more = more(gap, wanted.most.unwrap_or_default());
                format!("Too far apart: the pair {name}, {more}{by}")
            } else {
                continue;
            };
            let owners = beside.copper.map(|number| metal.copper[number].owner);
            let fault = Fault::new(Rule::PairGap, message).of(owners).at(beside.at);
            faults.push(fault.on(check.layer(layers)));
        }
    }
    faults
}

/// How much of a line is in one of these, which can overlap.
fn covered(mut spans: Vec<(f64, f64)>) -> f64 {
    spans.sort_by(|one, two| one.0.total_cmp(&two.0));
    let (mut total, mut end) = (0.0, f64::NEG_INFINITY);
    for (from, to) in spans {
        total += (to - from.max(end)).max(0.0);
        end = end.max(to);
    }
    total
}

/// Pairs that are not side by side for too long.
pub(super) fn uncoupled(check: &Check) -> Vec<Fault> {
    let mut faults = Vec::new();
    for pair in check.metal.demands().pairs() {
        let wanted = check.of_pair(Quantity::Uncoupled, pair);
        let Some(most) = wanted.most else {
            continue;
        };
        let beside = check.beside(pair);
        let beside: Vec<_> = (beside.iter())
            .filter(|beside| !is_more(beside.gap, &beside.wanted))
            .collect();
        let copper = check.metal.copper.iter().enumerate();
        let (mut alone, mut owners) = ([0.0, 0.0], Vec::new());
        for (number, copper) in copper {
            let side = pair.nets.iter().position(|net| copper.net == Some(*net));
            let (Some(side), Some(track)) = (side, check.track(number)) else {
                continue;
            };
            let spans = beside.iter().filter(|beside| beside.copper[side] == number);
            let spans = spans.map(|beside| beside.along[side]).collect();
            let left = distance(track.from, track.to) - covered(spans);
            if left > SLACK {
                alone[side] += left;
                owners.push(copper.owner);
            }
        }
        let alone = alone[0].max(alone[1]);
        if is_more(alone, &wanted) {
            let (is, most) = (format_mm(alone.round() as i64), format_mm(most));
            let message = format!(
                "Not side by side: the pair {} on {is} where {most} is the most{}",
                pair.name,
                check.by(&wanted)
            );
            faults.push(Fault::new(Rule::Uncoupled, message).of(owners));
        }
    }
    faults
}
