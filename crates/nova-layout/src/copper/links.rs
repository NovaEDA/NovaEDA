//! What the copper of a board connects, and what it does not yet.

use nova_core::{Groups, Point, distance, parallel};

use super::{Fill, Metal, Owner, is_same_net};

/// So many pieces of copper are compared with those around them in one go. More
/// are worth another thread.
const MANY: usize = 1024;

/// A line through the air between two pieces of copper of the same net that
/// nothing connects yet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Air {
    /// The number of the net in [`Metal::nets`].
    pub net: u32,
    /// One end.
    pub from: Point,
    /// What is there.
    pub from_owner: Owner,
    /// The other end.
    pub to: Point,
    /// What is there.
    pub to_owner: Owner,
}

/// Which copper of the same net is connected.
#[derive(Debug, Clone, Default)]
pub struct Links {
    /// The group of each piece of copper, and then of each island.
    groups: Vec<u32>,
}

impl Links {
    /// Finds out what touches what.
    pub fn new(metal: &Metal, fills: &[Fill]) -> Self {
        let copper = &metal.copper;
        // The islands are numbered on from the copper.
        let mut count = copper.len();
        let firsts: Vec<usize> = (fills.iter())
            .map(|fill| {
                let first = count;
                count += fill.islands.len();
                first
            })
            .collect();
        let mut of_net: Vec<Vec<usize>> = vec![Vec::new(); metal.nets.len()];
        for (number, copper) in copper.iter().enumerate() {
            if let Some(net) = copper.net {
                of_net[net as usize].push(number);
            }
        }

        let pieces: Vec<usize> = (0..copper.len()).collect();
        let pieces: Vec<&[usize]> = pieces.chunks(MANY).collect();
        let touching = parallel::map(&pieces, usize::MAX, |pieces| {
            let pairs = pieces.iter().flat_map(|&number| {
                let near = metal.copper_near(&copper[number].blob.area(), 0);
                near.into_iter().map(move |other| (number, other))
            });
            let touching = pairs.filter(|&(number, other)| {
                let (one, two) = (&copper[number], &copper[other]);
                other > number
                    && is_same_net(one.net, two.net)
                    && !one.layers.common(two.layers).is_empty()
                    && one.blob.gap(&two.blob).width <= 0.0
            });
            touching.collect::<Vec<_>>()
        });
        let numbers: Vec<usize> = (0..fills.len()).collect();
        let filled = parallel::map(&numbers, usize::MAX, |&at| {
            let (fill, first) = (&fills[at], firsts[at]);
            let layer = metal.layer_number(fill.layer);
            let mut joined = Vec::new();
            let same = fill.net.and_then(|net| of_net.get(net as usize));
            for &number in same.into_iter().flatten() {
                if copper[number].layers.has(layer) {
                    let touched = fill.coast.touched(&copper[number].blob).into_iter();
                    joined.extend(touched.map(|island| (number, first + island as usize)));
                }
            }
            // Zones of one net can be side by side.
            for (other, before) in fills[..at].iter().zip(&firsts) {
                if other.layer == fill.layer && is_same_net(fill.net, other.net) {
                    fill.coast.meet(&other.coast, |own, other| {
                        joined.push((first + own as usize, before + other as usize));
                    });
                }
            }
            joined
        });

        let mut groups = Groups::new(count);
        for (one, other) in touching.into_iter().chain(filled).flatten() {
            groups.join(one, other);
        }
        Links {
            groups: (0..count).map(|item| groups.of(item) as u32).collect(),
        }
    }

    /// The group of a piece of copper. Copper of one group is connected.
    pub fn group(&self, copper: usize) -> u32 {
        self.groups[copper]
    }

    /// The shortest lines that would connect all copper of the same net.
    pub fn air(&self, metal: &Metal) -> Vec<Air> {
        let mut nets: Vec<Vec<Anchor>> = vec![Vec::new(); metal.nets.len()];
        for (number, copper) in metal.copper.iter().enumerate() {
            let Some(net) = copper.net else {
                continue;
            };
            let group = self.groups[number];
            let core = &copper.blob.core;
            let ends = match copper.owner {
                Owner::Track(_) => &core[..],
                _ => &core[..0],
            };
            let middle = ends.is_empty().then(|| copper.blob.middle());
            let points = ends.iter().copied().chain(middle);
            nets[net as usize].extend(points.map(|at| Anchor {
                at,
                group,
                owner: copper.owner,
            }));
        }
        let nets = nets.into_iter().enumerate();
        nets.flat_map(|(net, anchors)| shortest(net as u32, &anchors))
            .collect()
    }
}

/// A place where a connection can begin.
#[derive(Debug, Clone, Copy)]
struct Anchor {
    at: Point,
    group: u32,
    owner: Owner,
}

/// The shortest lines that connect all groups. One after the other the nearest
/// group is taken to those that are connected.
fn shortest(net: u32, anchors: &[Anchor]) -> Vec<Air> {
    let Some(first) = anchors.first() else {
        return Vec::new();
    };
    if anchors.iter().all(|anchor| anchor.group == first.group) {
        return Vec::new();
    }
    let mut found = Vec::new();
    // Each one that is not connected yet, with the nearest one that is.
    let mut open: Vec<(Anchor, f64, Anchor)> = (anchors.iter())
        .map(|anchor| (*anchor, f64::INFINITY, *first))
        .collect();
    let mut next = first.group;
    loop {
        let taken: Vec<Anchor> = (open.iter())
            .filter(|(anchor, ..)| anchor.group == next)
            .map(|(anchor, ..)| *anchor)
            .collect();
        open.retain(|(anchor, ..)| anchor.group != next);
        for (anchor, away, nearest) in &mut open {
            for other in &taken {
                let far = distance(anchor.at, other.at);
                if far < *away {
                    (*away, *nearest) = (far, *other);
                }
            }
        }
        let Some((to, _, from)) = (open.iter()).min_by(|a, b| a.1.total_cmp(&b.1)).copied() else {
            return found;
        };
        found.push(Air {
            net,
            from: from.at,
            from_owner: from.owner,
            to: to.at,
            to_owner: to.owner,
        });
        next = to.group;
    }
}
