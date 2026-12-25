//! Teardrops: copper that makes tracks wider where they come out of lands and
//! vias.
//!
//! They are made anew from what is on the board, so nothing has to make room
//! for them.

use nova_core::{Barred, Board, Point, Quantity, Teardrops, distance, parallel};

use super::{Copper, Layers, Metal, Owner, edge_lines, near};
use crate::Blob;
use crate::check::SLACK;
use crate::shape::Tree;

/// How far one goes out at most.
const LONGEST: f64 = 1_000_000.0;

/// How wide one is at most.
const WIDEST: f64 = 2_000_000.0;

/// How wide a track is at most that has one, as a part of where it comes out.
const WIDE_TRACK: f64 = 0.9;

/// How much wider than a track one has to be at least.
const LEAST: f64 = 10_000.0;

/// The parts of the size that are tried one after the other.
const SIZES: [f64; 2] = [1.0, 0.5];

/// How many tracks take longer to look at than it takes to start a thread.
const WORTH_A_THREAD: usize = 100;

/// How often a way is halved until it is known where an edge is.
const HALVES: usize = 24;

/// One that there may be room for.
struct Drop {
    /// The number of the copper of its track.
    track: usize,
    layers: Layers,
    /// Its form, the largest first.
    blobs: Vec<Blob>,
}

/// What they stay away from that is not copper.
struct Bounds {
    edges: Vec<Blob>,
    tree: Tree,
    keepouts: Vec<(Blob, Layers)>,
}

impl Metal {
    /// Makes the teardrops of a board.
    pub(super) fn add_drops(&mut self, board: &Board) {
        let how = board.rules.making.teardrops;
        if !how.pads && !how.vias {
            return;
        }
        let edges: Vec<Blob> = edge_lines(board)
            .into_iter()
            .map(|(_, line)| line)
            .collect();
        let keepouts = board.keepouts.values();
        let keepouts = keepouts.filter(|keepout| keepout.barred.contains(&Barred::Tracks));
        let bounds = Bounds {
            tree: Tree::new(&edges.iter().map(Blob::area).collect::<Vec<_>>()),
            edges,
            keepouts: keepouts
                .map(|keepout| {
                    let area = Blob::polygon(keepout.contour.points());
                    (area, Layers::of(board, &keepout.layers))
                })
                .collect(),
        };
        let tracks = self
            .copper
            .iter()
            .enumerate()
            .filter_map(|(number, copper)| {
                let is_track = matches!(copper.owner, Owner::Track(_)) && copper.net.is_some();
                match copper.blob.core[..] {
                    [from, to] if is_track => Some((number, from, to)),
                    _ => None,
                }
            });
        let tracks: Vec<(usize, Point, Point)> = tracks.collect();
        let most = tracks.len() / WORTH_A_THREAD;
        let wanted = parallel::map(&tracks, most, |&(number, from, to)| {
            let mut drops = self.drops_at(&how, number, from, to);
            drops.extend(self.drops_at(&how, number, to, from));
            for drop in &mut drops {
                (drop.blobs).retain(|blob| self.has_room(number, drop.layers, blob, &bounds));
            }
            drops
        });
        let mut wanted: Vec<Drop> = wanted.into_iter().flatten().collect();
        // The first ones take the room of those after them.
        wanted.retain(|drop| !drop.blobs.is_empty());
        let areas: Vec<_> = wanted.iter().map(|drop| drop.blobs[0].area()).collect();
        let tree = Tree::new(&areas);
        let mut taken: Vec<Option<Blob>> = vec![None; wanted.len()];
        for (number, drop) in wanted.iter().enumerate() {
            let around = near(&tree, &drop.blobs[0], self.most_clearance);
            let is_free = |blob: &&Blob| {
                around.iter().all(|other| {
                    let Some(there) = &taken[*other] else {
                        return true;
                    };
                    let track = wanted[*other].track;
                    self.is_clear((drop.track, drop.layers, blob), track, there)
                })
            };
            taken[number] = drop.blobs.iter().find(is_free).cloned();
        }
        let made = wanted.into_iter().zip(taken);
        for (drop, blob) in made.filter_map(|(drop, blob)| Some((drop, blob?))) {
            let track = &self.copper[drop.track];
            self.drops.push(Copper {
                owner: track.owner,
                layers: drop.layers,
                net: track.net,
                blob,
            });
            self.drop_tracks.push(drop.track as u32);
        }
        let areas: Vec<_> = self.drops.iter().map(|drop| drop.blob.area()).collect();
        self.drop_tree = Tree::new(&areas);
    }

    /// Those of the end of a track, one for each land and via that it is in.
    fn drops_at(&self, how: &Teardrops, number: usize, from: Point, to: Point) -> Vec<Drop> {
        let track = &self.copper[number];
        let around = self.copper_near(&Blob::dot(from, 0).area(), 0).into_iter();
        let ends = around.map(|other| &self.copper[other]).filter(|other| {
            let is_wanted = match other.owner {
                Owner::Land(..) => how.pads,
                Owner::Via(_) => how.vias,
                _ => false,
            };
            is_wanted
                && other.net == track.net
                && !other.layers.common(track.layers).is_empty()
                && other.blob.is_convex()
                && other.blob.distance(from) <= 0.0
                && other.blob.distance(to) > 0.0
        });
        let drops = ends.filter_map(|end| {
            let sizes = SIZES.iter();
            let blobs: Vec<Blob> = sizes
                .filter_map(|size| form(how, &end.blob, from, to, track.blob.radius, *size))
                .collect();
            (!blobs.is_empty()).then_some(Drop {
                track: number,
                layers: track.layers,
                blobs,
            })
        });
        drops.collect()
    }

    /// Whether the copper of a teardrop is far enough from that of another
    /// track or its teardrop.
    fn is_clear(
        &self,
        (track, layers, blob): (usize, Layers, &Blob),
        other: usize,
        there: &Blob,
    ) -> bool {
        let two = &self.copper[other];
        let layers = layers.common(two.layers);
        if layers.is_empty() || two.net == self.copper[track].net {
            return true;
        }
        let (case, other) = (self.copper_case(track), self.copper_case(other));
        let wanted = self
            .demands
            .between(Quantity::Clearance, case, other, layers);
        is_apart(blob, there, wanted.least)
    }

    /// Whether a teardrop of a track is far enough from everything.
    fn has_room(&self, track: usize, layers: Layers, blob: &Blob, bounds: &Bounds) -> bool {
        let (demands, case) = (&self.demands, self.copper_case(track));
        let net = self.copper[track].net;
        let mut others = self.copper_by(blob, self.most_clearance).into_iter();
        let mut bores = self.bores_by(blob, demands.most(Quantity::HoleClearance));
        bores.retain(|bore| {
            let bore = &self.bores[*bore];
            let is_own = bore.is_plated && bore.net == net;
            !is_own && !bore.layers.common(layers).is_empty()
        });
        let is_far = |bore: usize| {
            let (other, bore) = (self.bore_case(bore), &self.bores[bore]);
            let layers = bore.layers.common(layers);
            let wanted = demands.between(Quantity::HoleClearance, case, other, layers);
            is_apart(blob, &bore.blob, wanted.least)
        };
        let edge = demands.of(Quantity::EdgeClearance, case, layers).least;
        others.all(|other| self.is_clear((track, layers, blob), other, &self.copper[other].blob))
            && bores.into_iter().all(is_far)
            && (near(&bounds.tree, blob, edge).into_iter())
                .all(|number| is_apart(blob, &bounds.edges[number], edge))
            && bounds.keepouts.iter().all(|(area, barred)| {
                barred.common(layers).is_empty() || area.gap(blob).width > 0.0
            })
    }

    /// The numbers of the teardrops whose surroundings, up to `beyond`, touch
    /// a blob.
    pub(crate) fn drops_by(&self, blob: &Blob, beyond: i64) -> Vec<usize> {
        near(&self.drop_tree, blob, beyond)
    }

    /// The number of the copper of the track that a teardrop is of.
    pub(crate) fn track_of_drop(&self, number: usize) -> usize {
        self.drop_tracks[number] as usize
    }
}

fn is_apart(one: &Blob, two: &Blob, wanted: i64) -> bool {
    let gap = one.gap(two).width;
    gap > 0.0 && gap + SLACK >= wanted as f64
}

/// The teardrop where a track comes out of something on its way from a point
/// in it to another one. It is narrower there than it could be by `size`.
fn form(
    how: &Teardrops,
    end: &Blob,
    from: Point,
    to: Point,
    radius: i64,
    size: f64,
) -> Option<Blob> {
    let long = distance(from, to);
    let along = [(to.x - from.x) as f64 / long, (to.y - from.y) as f64 / long];
    let across = [-along[1], along[0]];
    let (narrow, half_track) = (narrow_side(end), radius as f64);
    if 2.0 * half_track > narrow * WIDE_TRACK {
        return None;
    }
    let edge = way_out(end, from, along);
    let wanted = (narrow * f64::from(how.length) / 100.0).min(LONGEST);
    let out = wanted.min(long - edge);
    // A short one is not as wide, so that it does not get blunt.
    let half = (narrow * f64::from(how.width) / 100.0).min(WIDEST) / 2.0;
    let half = half_track + (half - half_track) * size * (out / wanted);
    let middle = end.middle();
    let away = [(middle.x - from.x) as f64, (middle.y - from.y) as f64];
    let base = (away[0] * along[0] + away[1] * along[1]).clamp(0.0, edge);
    let base = moved(from, along, base);
    let sides = [1.0, -1.0].map(|sign| {
        let to_side = [across[0] * sign, across[1] * sign];
        half.min(way_out(end, base, to_side)).max(half_track)
    });
    if out <= 0.0 || sides[0].max(sides[1]) < half_track + LEAST {
        return None;
    }
    let tip = moved(from, along, edge + out);
    Some(Blob::polygon(vec![
        moved(base, across, sides[0]),
        moved(tip, across, half_track),
        moved(tip, across, -half_track),
        moved(base, across, -sides[1]),
    ]))
}

fn moved(from: Point, along: [f64; 2], by: f64) -> Point {
    Point {
        x: from.x + (along[0] * by).round() as i64,
        y: from.y + (along[1] * by).round() as i64,
    }
}

/// How far it is from a point in a blob to its edge.
fn way_out(blob: &Blob, from: Point, along: [f64; 2]) -> f64 {
    let area = blob.area();
    let (mut low, mut high) = (0.0, distance(area.from, area.to) + 1.0);
    for _ in 0..HALVES {
        let middle = (low + high) / 2.0;
        match blob.distance(moved(from, along, middle)) <= 0.0 {
            true => low = middle,
            false => high = middle,
        }
    }
    low
}

/// How wide a blob is where it is the least.
fn narrow_side(blob: &Blob) -> f64 {
    let width = match blob.core.len() {
        0..3 => 0.0,
        _ => {
            let widths = blob
                .sides()
                .filter(|(from, to)| from != to)
                .map(|(from, to)| {
                    let long = distance(from, to);
                    let (x, y) = ((to.x - from.x) as f64 / long, (to.y - from.y) as f64 / long);
                    let away = blob.core.iter().map(|point| {
                        let away = (point.x - from.x) as f64 * -y + (point.y - from.y) as f64 * x;
                        away.abs()
                    });
                    away.fold(0.0, f64::max)
                });
            widths.fold(f64::INFINITY, f64::min)
        }
    };
    width + 2.0 * blob.radius as f64
}
