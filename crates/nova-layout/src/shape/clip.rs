//! Joining areas and cutting others out of them.
//!
//! All lines are first cut where they meet, until they have only their ends in
//! common. Those ends are whole nanometers, so everything after that is exact.
//! Then a level line goes over them from the top down and counts how often each
//! area is around the places beside every line.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::{BuildHasherDefault, Hasher};
use std::ops::Range;

use nova_core::{Area, Point, parallel};

use super::Blob;
use super::cells::Cells;

/// How many kinds of areas can be told apart.
const GROUPS: usize = 3;

/// How often each kind of area is around a place.
pub(crate) type Counts = [i32; GROUPS];

/// Positions further away than this, about a kilometer, are left out.
const FURTHEST: i64 = 1 << 40;

/// How often lines are cut. Rounding can make a line that was cut meet others,
/// but only few times in a row.
const ROUNDS: usize = 40;

/// So many lines are compared with the others in one go. More are worth
/// another thread.
const MANY: usize = 4096;

/// So many lines begin in a band that one level line goes over. More are worth
/// another one, on another thread.
const BAND: usize = 16_384;

/// Copper in one piece, or another area without gaps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Island {
    /// The line around it.
    pub outline: Vec<Point>,
    /// The lines around the holes in it.
    pub holes: Vec<Vec<Point>>,
}

impl Island {
    /// The outline, and then the holes.
    pub fn lines(&self) -> impl Iterator<Item = &Vec<Point>> + Clone {
        std::iter::once(&self.outline).chain(&self.holes)
    }

    /// How large it is, in square nanometers.
    pub fn size(&self) -> f64 {
        self.lines()
            .map(|line| doubled_size(line) as f64 / 2.0)
            .sum()
    }
}

/// Twice the area inside of a closed line, which is negative if it goes around
/// the other way than those of islands do.
pub(crate) fn doubled_size(line: &[Point]) -> i128 {
    let Some(&origin) = line.first() else {
        return 0;
    };
    let ends = line.windows(2).map(|ends| cross(origin, ends[0], ends[1]));
    ends.sum()
}

/// On which side of the line from `a` through `b` the point `c` is.
fn cross(a: Point, b: Point, c: Point) -> i128 {
    // No point that is this far away is ever added.
    let ((abx, aby), (acx, acy)) = ((b.x - a.x, b.y - a.y), (c.x - a.x, c.y - a.y));
    let is_short = |way: i64| way.unsigned_abs() < 1 << 31;
    if is_short(abx) && is_short(aby) && is_short(acx) && is_short(acy) {
        return i128::from(abx * acy - aby * acx);
    }
    let [abx, aby, acx, acy] = [abx, aby, acx, acy].map(i128::from);
    abx * acy - aby * acx
}

/// The order in which the level line comes to points.
fn order(point: Point) -> (i64, i64) {
    (point.y, point.x)
}

/// A straight line from an upper to a lower end.
#[derive(Debug, Clone, Copy)]
struct Line {
    from: Point,
    to: Point,
    /// How the counts change from its left to its right.
    change: Counts,
    /// Whether it was not yet looked at.
    is_new: bool,
}

/// The lines around areas that are to be joined or cut.
#[derive(Debug, Default)]
pub(crate) struct Clip {
    lines: Vec<Line>,
}

/// Whether a point is too far away to count with it.
fn is_far(point: &Point) -> bool {
    let is_far = |value: i64| value.unsigned_abs() > FURTHEST as u64;
    is_far(point.x) || is_far(point.y)
}

impl Clip {
    /// Adds a closed line. It counts for the places inside of it: once up if it
    /// goes around as those of islands do, and else once down.
    pub(crate) fn add(&mut self, group: usize, line: &[Point]) {
        if line.iter().any(is_far) {
            return;
        }
        let ends = line.iter().zip(line.iter().cycle().skip(1));
        self.lines
            .extend(ends.filter(|(a, b)| a != b).map(|(a, b)| {
                let mut change = Counts::default();
                let is_down = order(*a) < order(*b);
                change[group] = if is_down { -1 } else { 1 };
                let (from, to) = if is_down { (*a, *b) } else { (*b, *a) };
                Line {
                    from,
                    to,
                    change,
                    is_new: true,
                }
            }));
    }

    /// Adds a closed line that counts once up, whichever way it goes.
    pub(crate) fn add_around(&mut self, group: usize, line: &[Point]) {
        if !line.iter().any(is_far) && doubled_size(line) < 0 {
            let line: Vec<Point> = line.iter().rev().copied().collect();
            self.add(group, &line);
        } else {
            self.add(group, line);
        }
    }

    /// Adds the lines of others.
    pub(crate) fn extend(&mut self, others: impl IntoIterator<Item = Clip>) {
        for other in others {
            self.lines.extend(other.lines);
        }
    }

    /// All places for whose counts `keep` is true.
    pub(crate) fn islands(self, keep: impl Fn(&Counts) -> bool + Sync) -> Vec<Island> {
        self.islands_while(keep, |_| true).unwrap_or_default()
    }

    /// The places for whose counts each of `keeps` is true. This is faster than
    /// one after the other, as the lines are cut only once.
    pub(crate) fn parted<const N: usize>(
        self,
        keeps: [fn(&Counts) -> bool; N],
    ) -> [Vec<Island>; N] {
        let lines = joined(cut(self.lines, |_| true).unwrap_or_default());
        let parted = parallel::map(&keeps, usize::MAX, |keep| islands(&border(&lines, keep)));
        let mut parted = parted.into_iter();
        keeps.map(|_| parted.next().unwrap_or_default())
    }

    /// The same, given up as soon as `goes_on` returns `false`. It is told
    /// again and again how much was done since the last time, in points that
    /// were made or that take as long as making them.
    pub(crate) fn islands_while(
        self,
        keep: impl Fn(&Counts) -> bool + Sync,
        goes_on: impl Fn(usize) -> bool + Sync,
    ) -> Option<Vec<Island>> {
        let lines = joined(cut(self.lines, goes_on)?);
        Some(islands(&border(&lines, keep)))
    }
}

/// The middle of what two blobs both take, if that is wider than `least`.
/// Without that, blobs side by side whose places are rounded would share
/// something.
pub(crate) fn common(one: &Blob, two: &Blob, least: f64) -> Option<Point> {
    if one.gap(two).width > 0.0 {
        return None;
    }
    let mut clip = Clip::default();
    for (group, blob) in [one, two].into_iter().enumerate() {
        for line in blob.outlines(1_000.0, false) {
            clip.add_around(group, &line);
        }
    }
    let islands = clip.islands(|counts| counts[0] != 0 && counts[1] != 0);
    let largest = (islands.iter()).max_by(|a, b| a.size().total_cmp(&b.size()))?;
    let area = Blob::polygon(largest.outline.clone());
    let Area { from, to } = area.area();
    let long = (to.x - from.x).max(to.y - from.y) as f64;
    (largest.size() > least * long).then(|| area.middle())
}

/// How many pairs of lines are looked at in the time that making a point takes.
const PAIRS: usize = 100;

/// Cuts lines where they meet, until they have only ends in common, or until
/// `goes_on` returns `false`.
fn cut(mut lines: Vec<Line>, goes_on: impl Fn(usize) -> bool + Sync) -> Option<Vec<Line>> {
    for _ in 0..ROUNDS {
        let new: Vec<u32> = (0..lines.len() as u32)
            .filter(|at| lines[*at as usize].is_new)
            .collect();
        let mut cuts = cuts(&lines, &new, &goes_on)?;
        if cuts.is_empty() {
            break;
        }
        let key = |(number, at): &(u32, Point)| (*number, order(*at));
        parallel::sort_by(&mut cuts, |a, b| key(a).cmp(&key(b)));
        cuts.dedup();
        for line in &mut lines {
            line.is_new = false;
        }
        for points in cuts.chunk_by(|a, b| a.0 == b.0) {
            let number = points[0].0 as usize;
            let whole = lines[number];
            let ends = points.iter().map(|(_, at)| *at).chain([whole.to]);
            let mut from = whole.from;
            let mut pieces = ends.filter_map(|to| {
                let piece = piece(from, to, whole.change);
                from = to;
                piece
            });
            // There is at least one, as no cut is at an end of its line.
            if let Some(first) = pieces.next() {
                lines[number] = first;
            }
            lines.extend(pieces);
        }
    }
    Some(lines)
}

/// Where lines meet those that are new, each place with the number of the line
/// to be cut there.
fn cuts(
    lines: &[Line],
    new: &[u32],
    goes_on: impl Fn(usize) -> bool + Sync,
) -> Option<Vec<(u32, Point)>> {
    let ends = |line: &Line| (line.from, line.to);
    let new_ends: Vec<(Point, Point)> = (new.iter())
        .map(|number| ends(&lines[*number as usize]))
        .collect();
    let cells = Cells::new(&new_ends);
    let starts: Vec<usize> = (0..lines.len()).step_by(MANY).collect();
    let cuts = parallel::map(&starts, usize::MAX, |&start| {
        let mut cuts: Vec<(u32, Point)> = Vec::new();
        let (mut pairs, mut told) = (0, 0);
        for (number, line) in (start as u32..).zip(&lines[start..]).take(MANY) {
            let much = pairs / PAIRS + cuts.len() - told;
            if much > PAIRS {
                if !goes_on(much) {
                    return None;
                }
                told += much;
            }
            cells.near(ends(line), |other| {
                pairs += 1;
                let other = new[other];
                // Two new ones find each other, which is once too often.
                if other == number || (line.is_new && other < number) {
                    return;
                }
                let of_other = &lines[other as usize];
                // The new one is the first of the two, or the one before.
                let [own, others] = match line.is_new {
                    true => meeting(line, of_other),
                    false => {
                        let [others, own] = meeting(of_other, line);
                        [own, others]
                    }
                };
                cuts.extend(own.into_iter().flatten().map(|at| (number, at)));
                cuts.extend(others.into_iter().flatten().map(|at| (other, at)));
            });
        }
        Some(cuts)
    });
    Some(cuts.into_iter().collect::<Option<Vec<_>>>()?.concat())
}

/// A piece of a line that was cut. Rounding can turn a level one around.
fn piece(from: Point, to: Point, change: Counts) -> Option<Line> {
    let is_new = true;
    match order(from).cmp(&order(to)) {
        Ordering::Equal => None,
        Ordering::Less => Some(Line {
            from,
            to,
            change,
            is_new,
        }),
        Ordering::Greater => Some(Line {
            from: to,
            to: from,
            change: change.map(|count| -count),
            is_new,
        }),
    }
}

/// Where each of two lines has to be cut because of the other one.
fn meeting(a: &Line, b: &Line) -> [[Option<Point>; 2]; 2] {
    let nowhere = [[None; 2]; 2];
    let across = |line: &Line| (line.from.x.min(line.to.x), line.from.x.max(line.to.x));
    let (own, others) = (across(a), across(b));
    if own.1 < others.0 || others.1 < own.0 || a.to.y < b.from.y || b.to.y < a.from.y {
        return nowhere;
    }
    let (b_from, b_to) = (cross(a.from, a.to, b.from), cross(a.from, a.to, b.to));
    if b_from.signum() * b_to.signum() > 0 {
        return nowhere;
    }
    let (a_from, a_to) = (cross(b.from, b.to, a.from), cross(b.from, b.to, a.to));
    if a_from.signum() * a_to.signum() > 0 {
        return nowhere;
    }
    // A point on the endless line is on this one if it is between its ends.
    let on = |line: &Line, side: i128, point: Point| {
        let is_between = order(line.from) < order(point) && order(point) < order(line.to);
        (side == 0 && is_between).then_some(point)
    };
    let own = [on(a, b_from, b.from), on(a, b_to, b.to)];
    let others = [on(b, a_from, a.from), on(b, a_to, a.to)];
    if [b_from, b_to, a_from, a_to].contains(&0) {
        return [own, others];
    }
    let part = a_from as f64 / (a_from as f64 - a_to as f64);
    let along = |from: i64, to: i64| from + ((to - from) as f64 * part).round() as i64;
    let at = Point {
        x: along(a.from.x, a.to.x),
        y: along(a.from.y, a.to.y),
    };
    let inside = |line: &Line| (at != line.from && at != line.to).then_some(at);
    [[inside(a), None], [inside(b), None]]
}

/// One line for all that are at the same place, without those that change
/// nothing.
fn joined(mut lines: Vec<Line>) -> Vec<Line> {
    let key = |line: &Line| (order(line.from), order(line.to));
    parallel::sort_by(&mut lines, |a, b| key(a).cmp(&key(b)));
    lines.dedup_by(|next, first| {
        let is_same = (next.from, next.to) == (first.from, first.to);
        if is_same {
            for (sum, change) in first.change.iter_mut().zip(next.change) {
                *sum += change;
            }
        }
        is_same
    });
    lines.retain(|line| line.change != Counts::default());
    lines
}

/// A line with an island on one side only, which is always the same side of
/// the way it goes.
#[derive(Debug, Clone, Copy)]
struct Edge {
    from: Point,
    to: Point,
    /// The next one to the left of its upper end.
    left: Option<u32>,
}

/// What the level line knows of a line that it crosses.
#[derive(Debug, Clone, Copy)]
struct Crossed {
    line: u32,
    /// The counts right of it.
    right: Counts,
    /// The number of the line, if it is an edge, or of the next one left of it
    /// that is.
    edge: Option<u32>,
}

/// The lines between what is to be kept and what is not. `lines` are in the
/// order of their upper ends.
fn border(lines: &[Line], keep: impl Fn(&Counts) -> bool + Sync) -> Vec<Edge> {
    let bands = bands(lines);
    let borders = parallel::map(&bands, usize::MAX, |band| {
        border_in(band.clone(), lines, &keep)
    });
    // Only now is it known where among all edges those of a band are.
    let mut number_of = vec![0; lines.len()];
    for (number, (line, _)) in borders.iter().flatten().enumerate() {
        number_of[*line as usize] = number as u32;
    }
    let edges = borders.into_iter().flatten().map(|(_, edge)| Edge {
        left: edge.left.map(|line| number_of[line as usize]),
        ..edge
    });
    edges.collect()
}

/// The lines that begin in each of some bands, from the top down. A band ends
/// where the first line of the next one begins.
fn bands(lines: &[Line]) -> Vec<Range<usize>> {
    let mut bands = Vec::new();
    let mut start = 0;
    while start < lines.len() {
        // All that begin at one point are in one band.
        let last = (start + BAND).min(lines.len()) - 1;
        let same = lines[last..].iter();
        let end = last
            + same
                .take_while(|line| line.from == lines[last].from)
                .count();
        bands.push(start..end);
        start = end;
    }
    bands
}

/// The edges in a band, each with the number of its line, which is also what
/// they know the edges left of them by.
fn border_in(
    band: Range<usize>,
    lines: &[Line],
    keep: impl Fn(&Counts) -> bool,
) -> Vec<(u32, Edge)> {
    let top = order(lines[band.start].from);
    let bottom = lines.get(band.end).map(|line| order(line.from));
    let is_in =
        |end: &Point| order(*end) >= top && bottom.is_none_or(|bottom| order(*end) < bottom);
    let mut ends: Vec<Point> = (lines[..band.end].iter())
        .map(|line| line.to)
        .filter(is_in)
        .collect();
    ends.sort_unstable_by_key(|point| order(*point));
    let mut ends = ends.into_iter().peekable();
    let mut starts = lines[band.clone()].iter().zip(band.start..).peekable();
    let mut edges = Vec::new();
    // From left to right.
    let mut crossed = crossed_at(band.start, lines, &keep);
    let mut fresh: Vec<Crossed> = Vec::new();
    loop {
        let start = starts.peek().map(|(line, _)| line.from);
        let next = [ends.peek().copied(), start].into_iter().flatten();
        let Some(at) = next.min_by_key(|point| order(*point)) else {
            break;
        };
        let mut ended = 0;
        while ends.next_if_eq(&at).is_some() {
            ended += 1;
        }
        let place = crossed.partition_point(|crossed| {
            let line = lines[crossed.line as usize];
            cross(line.from, line.to, at) < 0
        });
        fresh.clear();
        while let Some((line, number)) = starts.next_if(|(line, _)| line.from == at) {
            fresh.push(Crossed {
                line: number as u32,
                right: line.change,
                edge: None,
            });
        }
        fresh.sort_unstable_by(|a, b| {
            let [a, b] = [a, b].map(|crossed| lines[crossed.line as usize].to);
            cross(at, a, b).cmp(&0)
        });
        let mut last = place.checked_sub(1).map(|left| crossed[left]);
        for new in &mut fresh {
            if let Some(edge) = go_over(new, last, lines, &keep) {
                edges.push((new.line, edge));
            }
            last = Some(*new);
        }
        let end = (place + ended).min(crossed.len());
        crossed.splice(place..end, fresh.drain(..));
    }
    edges
}

/// The lines that the level line crosses just before it comes to one, from
/// left to right.
fn crossed_at(first: usize, lines: &[Line], keep: impl Fn(&Counts) -> bool) -> Vec<Crossed> {
    let top = order(lines[first].from);
    let mut numbers: Vec<u32> = Vec::new();
    for (number, line) in lines[..first].iter().enumerate() {
        if order(line.to) < top {
            continue;
        }
        // Those before it began further up, or at the same point.
        let place = numbers.partition_point(|other| {
            let other = lines[*other as usize];
            let side = match cross(other.from, other.to, line.from) {
                0 => cross(line.from, other.to, line.to),
                side => side,
            };
            side < 0
        });
        numbers.insert(place, number as u32);
    }
    let mut crossed: Vec<Crossed> = Vec::with_capacity(numbers.len());
    for line in numbers {
        let mut new = Crossed {
            line,
            right: lines[line as usize].change,
            edge: None,
        };
        go_over(&mut new, crossed.last().copied(), lines, &keep);
        crossed.push(new);
    }
    crossed
}

/// Finds out what is right of a line from what is known of the `last` one, left
/// of it, and whether it is an edge.
fn go_over(
    new: &mut Crossed,
    last: Option<Crossed>,
    lines: &[Line],
    keep: impl Fn(&Counts) -> bool,
) -> Option<Edge> {
    let (left, edge) = last.map_or_else(Default::default, |last| (last.right, last.edge));
    for (count, before) in new.right.iter_mut().zip(left) {
        *count += before;
    }
    new.edge = edge;
    let is_kept = keep(&new.right);
    if keep(&left) == is_kept {
        return None;
    }
    new.edge = Some(new.line);
    let Line { from, to, .. } = lines[new.line as usize];
    let (from, to) = if is_kept { (to, from) } else { (from, to) };
    Some(Edge {
        from,
        to,
        left: edge,
    })
}

/// Tells points apart faster than the usual way, which also has to stand up to
/// those who choose them to be slow.
#[derive(Debug, Default)]
struct PointHasher(u64);

impl Hasher for PointHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        bytes
            .iter()
            .for_each(|byte| self.write_i64(i64::from(*byte)));
    }

    fn write_i64(&mut self, number: i64) {
        let mixed = (self.0.rotate_left(26) ^ number as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = mixed ^ (mixed >> 32);
    }
}

/// The edges that begin at each point.
struct Starts {
    /// The last one at each point.
    last: HashMap<Point, u32, BuildHasherDefault<PointHasher>>,
    /// The one before each edge that begins at the same point.
    before: Vec<Option<u32>>,
}

impl Starts {
    fn new(edges: &[Edge]) -> Self {
        let mut last = HashMap::with_capacity_and_hasher(edges.len(), Default::default());
        let mut before = vec![None; edges.len()];
        for (number, edge) in edges.iter().enumerate() {
            match last.entry(edge.from) {
                Entry::Vacant(entry) => {
                    entry.insert(number as u32);
                }
                Entry::Occupied(mut entry) => before[number] = Some(entry.insert(number as u32)),
            }
        }
        Starts { last, before }
    }

    fn at(&self, point: Point) -> impl Iterator<Item = u32> {
        let last = self.last.get(&point).copied();
        std::iter::successors(last, |number| self.before[*number as usize])
    }
}

/// Puts edges together to closed lines, and those to islands.
fn islands(edges: &[Edge]) -> Vec<Island> {
    let starts = Starts::new(edges);
    const NONE: u32 = u32::MAX;
    let mut line_of = vec![NONE; edges.len()];
    let mut lines: Vec<(Vec<Point>, u32)> = Vec::new();
    for first in 0..edges.len() {
        if line_of[first] != NONE {
            continue;
        }
        let number = lines.len() as u32;
        let mut points = Vec::new();
        let mut at = first;
        loop {
            line_of[at] = number;
            points.push(edges[at].from);
            let end = edges[at].to;
            let next = (starts.at(end))
                .filter(|next| line_of[*next as usize] == NONE || *next as usize == first)
                .reduce(|a, b| {
                    let [to_a, to_b] = [a, b].map(|next| edges[next as usize].to);
                    match is_sooner(end, edges[at].from, to_b, to_a) {
                        true => b,
                        false => a,
                    }
                });
            match next {
                Some(next) if next as usize != first => at = next as usize,
                _ => break,
            }
        }
        lines.push((points, first as u32));
    }

    // The edges are in the order of their upper ends, so the first one of a
    // line begins at its topmost point, and what is left of it is known.
    let mut islands: Vec<Island> = Vec::new();
    let mut island_of: Vec<Option<usize>> = Vec::with_capacity(lines.len());
    for (points, first) in lines {
        let size = doubled_size(&points);
        let points = without_straight(points);
        let left = edges[first as usize].left;
        let beside = left.and_then(|left| *island_of.get(line_of[left as usize] as usize)?);
        island_of.push(if size > 0 {
            islands.push(Island {
                outline: points,
                holes: Vec::new(),
            });
            Some(islands.len() - 1)
        } else {
            if let Some(island) = beside {
                islands[island].holes.push(points);
            }
            beside
        });
    }
    islands.retain(|island| island.outline.len() > 2);
    islands
}

/// Whether one comes to `a` sooner than to `b`, turning about `middle` from
/// `back` on through the inside of an island.
fn is_sooner(middle: Point, back: Point, a: Point, b: Point) -> bool {
    // Behind the way back is more than a half turn.
    let is_behind = |point: Point| {
        let side = cross(middle, back, point);
        side > 0 || (side == 0 && dot(middle, back, point) > 0)
    };
    match (is_behind(a), is_behind(b)) {
        (false, true) => true,
        (true, false) => false,
        _ => cross(middle, a, b) < 0,
    }
}

fn dot(middle: Point, a: Point, b: Point) -> i128 {
    let away = |point: Point| {
        let x = i128::from(point.x) - i128::from(middle.x);
        (x, i128::from(point.y) - i128::from(middle.y))
    };
    let ((ax, ay), (bx, by)) = (away(a), away(b));
    ax * bx + ay * by
}

/// A closed line without the points at which it goes straight on.
fn without_straight(points: Vec<Point>) -> Vec<Point> {
    let count = points.len();
    let bends = (0..count).filter(|&at| {
        let (before, after) = (points[(at + count - 1) % count], points[(at + 1) % count]);
        cross(before, points[at], after) != 0
    });
    bends.map(|at| points[at]).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use nova_core::is_inside;

    use super::*;

    /// Numbers that look like chance, but are the same every time.
    pub(crate) struct Dice(pub u64);

    impl Dice {
        /// A number from zero up to, and without, `most`.
        pub(crate) fn roll(&mut self, most: i64) -> i64 {
            self.0 = self.0.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(11);
            ((self.0 >> 33) as i64) % most.max(1)
        }
    }

    pub(crate) fn at(x: i64, y: i64) -> Point {
        Point { x, y }
    }

    fn rectangle(x: i64, y: i64, width: i64, height: i64) -> Vec<Point> {
        let (right, bottom) = (x + width, y + height);
        vec![at(x, y), at(right, y), at(right, bottom), at(x, bottom)]
    }

    fn joined_and_cut(added: &[Vec<Point>], taken: &[Vec<Point>]) -> Vec<Island> {
        let mut clip = Clip::default();
        added.iter().for_each(|line| clip.add_around(0, line));
        taken.iter().for_each(|line| clip.add_around(1, line));
        clip.islands(|counts| counts[0] > 0 && counts[1] == 0)
    }

    /// Whether a point is on an island.
    pub(crate) fn is_on(islands: &[Island], point: Point) -> bool {
        let is_in = |line: &Vec<Point>| is_inside(point, line);
        (islands.iter()).any(|island| island.lines().filter(|line| is_in(line)).count() % 2 == 1)
    }

    #[test]
    fn overlapping_areas_become_one() {
        let islands = joined_and_cut(&[rectangle(0, 0, 10, 10), rectangle(5, 5, 10, 10)], &[]);
        assert_eq!(islands.len(), 1);
        assert_eq!((islands[0].outline.len(), islands[0].size()), (8, 175.0));
        // Areas side by side leave no line between them.
        let islands = joined_and_cut(&[rectangle(0, 0, 10, 10), rectangle(10, 0, 5, 10)], &[]);
        assert_eq!(islands.len(), 1);
        assert_eq!((islands[0].outline.len(), islands[0].size()), (4, 150.0));
    }

    #[test]
    fn what_is_cut_out_leaves_holes_and_pieces() {
        let plate = [rectangle(0, 0, 100, 100)];
        let holes = [rectangle(10, 10, 20, 20), rectangle(50, 50, 20, 20)];
        let islands = joined_and_cut(&plate, &holes);
        assert_eq!(islands.len(), 1);
        assert_eq!((islands[0].holes.len(), islands[0].size()), (2, 9200.0));
        // An island in a hole of another one is by itself.
        let ring = [rectangle(10, 10, 80, 80)];
        let islands = joined_and_cut(&[plate[0].clone(), rectangle(40, 40, 5, 5)], &ring);
        assert_eq!(islands.len(), 1);
        let mut clip = Clip::default();
        clip.add(0, &plate[0]);
        let hole: Vec<Point> = ring[0].iter().rev().copied().collect();
        clip.add(0, &hole);
        clip.add(0, &rectangle(40, 40, 5, 5));
        let islands = clip.islands(|counts| counts[0] > 0);
        let holes: Vec<usize> = islands.iter().map(|island| island.holes.len()).collect();
        assert_eq!(holes, [1, 0]);
        let islands = joined_and_cut(&plate, &[rectangle(40, -5, 20, 200)]);
        assert_eq!(islands.len(), 2);
        assert!(joined_and_cut(&plate, &[rectangle(-5, -5, 200, 200)]).is_empty());
    }

    #[test]
    fn areas_that_only_touch_at_a_corner_stay_apart() {
        let islands = joined_and_cut(&[rectangle(0, 0, 10, 10), rectangle(10, 10, 10, 10)], &[]);
        assert_eq!(islands.len(), 2);
        assert!(islands.iter().all(|island| island.outline.len() == 4));
    }

    #[test]
    fn areas_go_on_from_one_band_into_the_next() {
        // Frames with something in the hole of each, all in a larger frame.
        const COUNT: i64 = 60;
        let mut clip = Clip::default();
        let mut frame = |x: i64, y: i64, size: i64| {
            clip.add_around(0, &rectangle(x, y, size, size));
            clip.add_around(1, &rectangle(x + 1, y + 1, size - 2, size - 2));
        };
        frame(-10, -10, COUNT * 10 + 20);
        for at in 0..COUNT * COUNT {
            frame(at % COUNT * 10, at / COUNT * 10, 9);
        }
        for at in 0..COUNT * COUNT {
            clip.add_around(
                2,
                &rectangle(at % COUNT * 10 + 3, at / COUNT * 10 + 3, 2, 2),
            );
        }
        assert!(clip.lines.len() > 2 * BAND);
        let [frames, inner] = clip.parted([
            // A small frame is in the hole of the large one.
            |counts| matches!(counts, [1, 0, _] | [2, 1, _]),
            |counts| counts[2] != 0,
        ]);
        assert_eq!(frames.len() as i64, COUNT * COUNT + 1);
        assert!(frames.iter().all(|island| island.holes.len() == 1));
        assert_eq!(inner.len() as i64, COUNT * COUNT);
        assert!(inner.iter().all(|island| island.size() == 4.0));
    }

    #[test]
    fn many_areas_are_joined_and_cut_as_they_should_be() {
        let mut dice = Dice(3);
        for round in 0..150 {
            // Small ones meet at their corners often, large ones never do.
            let scale = [1, 1, 1000][round % 3];
            let mut figure = |most: i64| -> Vec<Point> {
                let (x, y) = (dice.roll(40), dice.roll(40));
                let corners = 3 + dice.roll(3);
                let mut point = || at((x + dice.roll(most)) * scale, (y + dice.roll(most)) * scale);
                (0..corners).map(|_| point()).collect()
            };
            let added: Vec<_> = (0..12).map(|_| figure(25)).collect();
            let taken: Vec<_> = (0..8).map(|_| figure(12)).collect();
            let mut clip = Clip::default();
            added.iter().for_each(|line| clip.add(0, line));
            taken.iter().for_each(|line| clip.add(1, line));
            let islands = clip.islands(|counts| counts[0] != 0 && counts[1] == 0);

            for island in &islands {
                assert!(doubled_size(&island.outline) > 0, "{round}: {island:?}");
                assert!(island.holes.iter().all(|hole| doubled_size(hole) < 0));
            }
            for _ in 0..300 {
                // Not on a line, where rounding would decide.
                let point = at(dice.roll(65 * scale), dice.roll(65 * scale));
                let lines = added.iter().chain(&taken);
                if lines.clone().any(|line| nearest(line, point) < 2.0) {
                    continue;
                }
                let is_kept = added.iter().map(|line| turns(line, point)).sum::<i32>() != 0
                    && taken.iter().map(|line| turns(line, point)).sum::<i32>() == 0;
                assert_eq!(is_on(&islands, point), is_kept, "{round}: {point:?}");
            }
        }
    }

    /// How far a point is from a closed line.
    fn nearest(line: &[Point], point: Point) -> f64 {
        let ends = line.iter().zip(line.iter().cycle().skip(1));
        ends.map(|(a, b)| nova_core::distance_to_line(point, *a, *b))
            .fold(f64::INFINITY, f64::min)
    }

    /// How often a closed line goes around a point.
    fn turns(line: &[Point], point: Point) -> i32 {
        let ends = line.iter().zip(line.iter().cycle().skip(1));
        ends.map(|(a, b)| match (a.y > point.y, b.y > point.y) {
            (false, true) if cross(*a, *b, point) > 0 => 1,
            (true, false) if cross(*a, *b, point) < 0 => -1,
            _ => 0,
        })
        .sum()
    }
}
