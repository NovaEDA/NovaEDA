//! Making flat pieces of a face: the part of a surface that lines go around.
//!
//! The face is cut across into slabs, each so narrow that no line begins or
//! ends in it. In a slab the lines are above each other, and the face is
//! between one and the next, then not up to the one after it, and so on. This
//! works too for files in which the lines do not fit well.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use super::space::{Place, between, length};
use super::surface::Surface;
use super::work::Work;
use crate::model::{ModelError, broken, check_place, check_room};
use crate::vector::{minus, times};
use crate::{Corner, Mesh};

/// The part of a step that is not worth a piece of its own.
const LEAST_STEP: f64 = 0.2;

/// A piece of a line around a face, as it is on the surface.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Side {
    /// Its left end and its right one.
    ends: [[f64; 2]; 2],
    /// Where they are.
    places: [Place; 2],
    /// Whether the face is above it, and not below.
    opens: bool,
    /// Whether the face is left of it, and not right.
    rises: bool,
}

impl Side {
    /// How much of the way to its right end is up to a number across.
    fn part(&self, across: f64) -> f64 {
        let [[from, _], [to, _]] = self.ends;
        match to > from {
            true => ((across - from) / (to - from)).clamp(0.0, 1.0),
            false => 0.0,
        }
    }

    fn up(&self, across: f64) -> f64 {
        let [[_, from], [_, to]] = self.ends;
        from + (to - from) * self.part(across)
    }

    /// Cuts it in two.
    fn cut(self, across: f64) -> [Self; 2] {
        let middle = [across, self.up(across)];
        let place = between(self.places[0], self.places[1], self.part(across));
        [
            Side {
                ends: [self.ends[0], middle],
                places: [self.places[0], place],
                ..self
            },
            Side {
                ends: [middle, self.ends[1]],
                places: [place, self.places[1]],
                ..self
            },
        ]
    }

    fn move_by(&mut self, axis: usize, much: f64) {
        for end in &mut self.ends {
            end[axis] += much;
        }
    }
}

/// What the face goes up to, or begins at, in a slab.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Border {
    /// A side by its number, and how much higher it is taken.
    Side(usize, f64),
    /// Where the surface ends in a place, or where it was cut.
    End(f64),
    /// Where a step up begins, by its number.
    Step(usize),
}

/// Where a side is in the middle of a slab.
#[derive(Debug, Clone, Copy)]
struct Crossing {
    up: f64,
    border: Border,
    opens: bool,
}

/// Numbers between which there is one step each.
#[derive(Debug)]
struct Steps(Vec<f64>);

impl Steps {
    fn new([from, to]: [f64; 2], cuts: Vec<f64>) -> Self {
        let mut all = vec![from];
        all.extend(cuts);
        all.push(to);
        Steps(all)
    }

    /// Where one step ends and the next begins.
    fn inner(&self) -> &[f64] {
        &self.0[1..self.0.len() - 1]
    }

    /// In which step a number is.
    fn step(&self, at: f64) -> usize {
        let next = self.0.partition_point(|step| *step <= at);
        next.clamp(1, self.0.len() - 1) - 1
    }

    /// How many steps there are up to a number.
    fn count(&self, at: f64) -> f64 {
        let step = self.step(at);
        let (from, to) = (self.0[step], self.0[step + 1]);
        let part = if to > from {
            (at - from) / (to - from)
        } else {
            0.0
        };
        step as f64 + part
    }

    /// The number that is so many steps from the first.
    fn at(&self, count: f64) -> f64 {
        let before = (count.max(0.0) as usize).min(self.0.len() - 2);
        let (from, to) = (self.0[before], self.0[before + 1]);
        from + (to - from) * (count - before as f64)
    }

    /// How many pieces to make from one number to another.
    fn pieces(&self, from: f64, to: f64) -> usize {
        (self.count(to) - self.count(from) - LEAST_STEP)
            .ceil()
            .max(1.0) as usize
    }

    fn between(&self, from: f64, to: f64, number: usize, pieces: usize) -> f64 {
        let (first, last) = (self.count(from), self.count(to));
        self.at(first + (last - first) * number as f64 / pieces as f64)
    }

    /// The steps that are all between two numbers, and not at one of them.
    fn inside(&self, from: f64, to: f64) -> Range<usize> {
        let first = (self.count(from) + LEAST_STEP).ceil() as usize;
        let last = (self.count(to) - LEAST_STEP).floor().max(0.0) as usize;
        first..last
    }
}

/// A face that is being cut into pieces.
pub(super) struct Face<'s> {
    pub surface: &'s Surface,
    /// Whether outside is where the surface says.
    pub is_outward: bool,
    /// Whether the face is to the left of the lines, as it is seen from
    /// outside.
    pub is_left: bool,
    pub color: [u8; 4],
    /// How far the pieces may be from the surface.
    pub fine: f64,
    /// What a length in the file is in millimeters.
    pub scale: f64,
    pub work: &'s Work,
}

impl Face<'_> {
    /// Adds its pieces.
    pub(super) fn fill(&self, lines: &[Vec<Place>], mesh: &mut Mesh) -> Result<(), ModelError> {
        let mut sides = Vec::new();
        for line in lines {
            self.work.spend(line.len() * self.surface.work())?;
            self.add_sides(line, &mut sides)?;
        }
        self.work.spend(self.surface.cut_work())?;
        let slabs = Slabs::new(self, sides);
        let steps = slabs.steps.iter().map(|steps| steps.0.len()).sum::<usize>();
        self.work.spend(steps * self.surface.place_work())?;
        slabs.fill(mesh)
    }

    /// Finds a line on the surface.
    fn add_sides(&self, line: &[Place], sides: &mut Vec<Side>) -> Result<(), ModelError> {
        let periods = self.surface.periods();
        let mut last: [Option<f64>; 2] = [None; 2];
        let mut near = None;
        let mut size = 0.0f64;
        let mut off = 0.0f64;
        let mut found = Vec::with_capacity(line.len());
        for place in line {
            let mut there = self.surface.find(*place, near);
            for axis in 0..2 {
                if there.is_free[axis] {
                    continue;
                }
                if let (Some(period), Some(last)) = (periods[axis], last[axis]) {
                    // The shorter way around.
                    let turns = ((there.at[axis] - last) / period).round();
                    there.at[axis] -= turns * period;
                }
                last[axis] = Some(there.at[axis]);
            }
            near = Some(there.at);
            off = off.max(length(minus(self.surface.at(there.at).0, *place)));
            size = size.max(length(minus(*place, line[0])));
            found.push(there);
        }
        if off > (size / 10.0).max(10.0 * self.fine) {
            return Err(broken("a line is not on its surface"));
        }
        for (pair, places) in found.windows(2).zip(line.windows(2)) {
            let (mut from, mut to) = (pair[0].at, pair[1].at);
            for axis in 0..2 {
                match (pair[0].is_free[axis], pair[1].is_free[axis]) {
                    (true, _) => from[axis] = to[axis],
                    (_, true) => to[axis] = from[axis],
                    _ => {}
                }
            }
            let is_right = to[0] > from[0];
            let is_left = self.is_left == self.is_outward;
            let mut side = Side {
                ends: [from, to],
                places: [places[0], places[1]],
                opens: is_right == is_left,
                rises: (to[1] > from[1]) == is_left,
            };
            if !is_right {
                side.ends.reverse();
                side.places.reverse();
            }
            sides.push(side);
        }
        Ok(())
    }
}

/// The sides of a face, and how it is cut.
struct Slabs<'f> {
    face: &'f Face<'f>,
    sides: Vec<Side>,
    periods: [Option<f64>; 2],
    poles: [Option<f64>; 2],
    /// How far it goes in both directions.
    ranges: [[f64; 2]; 2],
    /// Between which numbers a piece in both directions is flat enough.
    steps: [Steps; 2],
}

impl<'f> Slabs<'f> {
    fn new(face: &'f Face<'f>, mut sides: Vec<Side>) -> Self {
        let (periods, poles) = (face.surface.periods(), face.surface.poles());
        let first = sides.first().map_or([0.0; 2], |side| side.ends[0]);
        if let Some(period) = periods[0] {
            // All between one line and the same one a turn later.
            let end = first[0] + period;
            let mut cut = Vec::new();
            for mut side in sides {
                let turns = ((side.ends[0][0] - first[0]) / period).floor();
                side.move_by(0, -turns * period);
                while side.ends[1][0] > end {
                    let [before, mut after] = side.cut(end);
                    cut.push(before);
                    after.move_by(0, -period);
                    side = after;
                }
                cut.push(side);
            }
            sides = cut;
        }
        let ends = || sides.iter().flat_map(|side| side.ends);
        let ranges = [0, 1].map(|axis| {
            let low = ends().map(|end| end[axis]).fold(f64::MAX, f64::min);
            let high = ends().map(|end| end[axis]).fold(f64::MIN, f64::max);
            match (periods[axis], poles) {
                (Some(period), _) if axis == 0 => [first[0], first[0] + period],
                // One that begins in the first turn can end in the next.
                (Some(period), _) => [first[1], first[1] + 2.0 * period],
                (None, [below, above]) if axis == 1 => {
                    let low = below.map_or(low, |below| below.min(low));
                    [low, above.map_or(high, |above| above.max(high))]
                }
                _ => [low, high],
            }
        });
        let steps = [0, 1].map(|axis| {
            let cuts = face.surface.cuts(axis, ranges, face.fine);
            Steps::new(ranges[axis], cuts)
        });
        Slabs {
            face,
            sides,
            periods,
            poles,
            ranges,
            steps,
        }
    }

    /// Whether going up leads around, or from a place to a place, so that a
    /// face can go all the way without a line around it.
    fn is_whole_upward(&self) -> bool {
        self.periods[1].is_some() || self.poles.iter().all(Option::is_some)
    }

    /// All of a slab without lines.
    fn whole(&self) -> (Border, Border) {
        match (self.periods[1], self.poles) {
            (Some(period), _) => {
                let from = self.ranges[1][0];
                (Border::End(from), Border::End(from + period))
            }
            (_, [below, above]) => (
                Border::End(below.unwrap_or_default()),
                Border::End(above.unwrap_or_default()),
            ),
        }
    }

    fn fill(&self, mesh: &mut Mesh) -> Result<(), ModelError> {
        if self.sides.is_empty() && !(self.periods[0].is_some() && self.is_whole_upward()) {
            return Err(broken("a face without lines around it"));
        }
        let surface = self.face.surface;
        let [from, to] = self.ranges[0];
        let least = (to - from) * 1e-9;
        let sides = self.sides.iter();
        let mut cuts: Vec<f64> = sides.flat_map(|side| side.ends.map(|end| end[0])).collect();
        cuts.extend(self.steps[0].inner());
        if self.periods[0].is_some() {
            cuts.extend([from, to]);
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|next, last| *next - *last <= least);
        // Those that are nearly the same are one.
        let number = |across: f64| cuts.partition_point(|cut| *cut < across - least);
        let mut waiting: Vec<(usize, usize, usize)> = (self.sides.iter().enumerate())
            .map(|(at, side)| (number(side.ends[0][0]), number(side.ends[1][0]), at))
            .filter(|(from, to, _)| from < to)
            .collect();
        waiting.sort_unstable();
        self.face.work.spend(cuts.len() + waiting.len())?;

        let mut waiting = waiting.into_iter().peekable();
        let mut here: Vec<(usize, usize)> = Vec::new();
        let mut whole = Whole::new(self);
        // Pieces of a plane go on as long as they have the same sides.
        let mut open: HashMap<(usize, usize), f64> = HashMap::new();
        for (slab, pair) in cuts.windows(2).enumerate() {
            let slab_ends = [pair[0], pair[1]];
            here.retain(|(end, _)| *end > slab);
            while let Some((_, end, side)) = waiting.next_if(|(from, ..)| *from <= slab) {
                here.push((end, side));
            }
            self.face.work.spend(1 + here.len())?;
            let middle = pair[0] + (pair[1] - pair[0]) / 2.0;
            let spans = self.spans(&here, middle)?;
            if !surface.is_flat() {
                whole.go_on(slab_ends, mesh)?;
                for (low, high) in spans {
                    self.add_span([low, high], slab_ends, &mut whole, mesh)?;
                }
                continue;
            }
            let mut next = HashMap::with_capacity(spans.len());
            for span in spans {
                if let (Border::Side(low, _), Border::Side(high, _)) = span {
                    let from = open.remove(&(low, high)).unwrap_or(pair[0]);
                    next.insert((low, high), from);
                }
            }
            self.close(open, pair[0], mesh)?;
            open = next;
        }
        let last = cuts.last().copied().unwrap_or(to);
        self.close(open, last, mesh)?;
        whole.close(mesh)
    }

    /// Adds what is between two borders in a slab of a bent surface.
    fn add_span(
        &self,
        [low, high]: [Border; 2],
        slab: [f64; 2],
        whole: &mut Whole,
        mesh: &mut Mesh,
    ) -> Result<(), ModelError> {
        let up = |border: Border| slab.map(|across| self.corner(border, across).0[1]);
        let ([a, b], [c, d]) = (up(low), up(high));
        let inside = self.steps[1].inside(a.max(b), c.min(d));
        if inside.start > inside.end || inside.end >= self.steps[1].0.len() {
            return self.add([low, high], slab, mesh);
        }
        self.face.work.spend(inside.len())?;
        let (first, last) = (Border::Step(inside.start), Border::Step(inside.end));
        self.add([low, first], slab, mesh)?;
        self.add([last, high], slab, mesh)?;
        whole.add(inside, slab, mesh)
    }

    /// Adds the pieces of a plane that do not go on.
    fn close(
        &self,
        open: HashMap<(usize, usize), f64>,
        to: f64,
        mesh: &mut Mesh,
    ) -> Result<(), ModelError> {
        let mut open: Vec<_> = open.into_iter().collect();
        // The same file gives the same model.
        open.sort_unstable_by_key(|(sides, _)| *sides);
        for ((low, high), from) in open {
            let borders = [low, high].map(|side| Border::Side(side, 0.0));
            self.add(borders, [from, to], mesh)?;
        }
        Ok(())
    }

    /// Between which borders the face is in a slab, given by a number in it.
    fn spans(
        &self,
        here: &[(usize, usize)],
        across: f64,
    ) -> Result<Vec<(Border, Border)>, ModelError> {
        let crossings = here.iter().map(|(_, number)| {
            let side = &self.sides[*number];
            let mut up = side.up(across);
            let mut higher = 0.0;
            if let Some(period) = self.periods[1] {
                higher = -((up - self.ranges[1][0]) / period).floor() * period;
                up += higher;
            }
            Crossing {
                up,
                border: Border::Side(*number, higher),
                opens: side.opens,
            }
        });
        let mut crossings: Vec<Crossing> = crossings.collect();
        crossings.sort_by(|a, b| a.up.total_cmp(&b.up));
        let (Some(first), Some(last)) = (crossings.first(), crossings.last()) else {
            let is_inside = self.is_whole_upward() && {
                self.face.work.spend(self.sides.len())?;
                self.is_inside(across)
            };
            return Ok(is_inside.then(|| self.whole()).into_iter().collect());
        };
        if let Some(period) = self.periods[1] {
            // Begins where the face does, and goes once around.
            let Some(start) = crossings.iter().position(|crossing| crossing.opens) else {
                return Ok(Vec::new());
            };
            let (below, above) = crossings.split_at(start);
            let below = below.iter().map(|crossing| Crossing {
                border: match crossing.border {
                    Border::Side(side, higher) => Border::Side(side, higher + period),
                    end => end,
                },
                ..*crossing
            });
            let all: Vec<Crossing> = above.iter().copied().chain(below).collect();
            return Ok(as_they_open(&all));
        }

        let below = self.poles[0].filter(|_| !first.opens);
        let above = self.poles[1].filter(|_| last.opens);
        let end = |up: f64, opens| Crossing {
            up,
            border: Border::End(up),
            opens,
        };
        let count = crossings.len();
        let ends = usize::from(below.is_some()) + usize::from(above.is_some());
        if (count + ends).is_multiple_of(2) {
            let below = below.map(|up| end(up, true)).into_iter();
            let above = above.map(|up| end(up, false));
            crossings = below.chain(crossings).chain(above).collect();
        } else if !count.is_multiple_of(2) {
            return Ok(as_they_open(&crossings));
        }
        let pairs = crossings.as_chunks::<2>().0.iter();
        Ok(pairs.map(|[a, b]| (a.border, b.border)).collect())
    }

    /// Whether a slab without lines is in the face, which the next side to the
    /// right knows.
    fn is_inside(&self, across: f64) -> bool {
        let height = |side: &&Side| (side.ends[1][1] - side.ends[0][1]).abs();
        let highest = (self.sides.iter()).max_by(|a, b| height(a).total_cmp(&height(b)));
        let Some(highest) = highest else {
            return true;
        };
        let up = (highest.ends[0][1] + highest.ends[1][1]) / 2.0;
        let meets = |side: &Side| {
            let [[left, from], [right, to]] = side.ends;
            let (low, high) = (from.min(to), from.max(to));
            let mut up = up;
            if let Some(period) = self.periods[1] {
                up += ((low - up) / period).ceil() * period;
            }
            if !(low <= up && up < high) {
                return None;
            }
            let mut far = left + (right - left) * (up - from) / (to - from) - across;
            if let Some(period) = self.periods[0] {
                far = far.rem_euclid(period);
            }
            (far > 0.0).then_some((far, side.rises))
        };
        let next = self.sides.iter().filter_map(meets);
        let next = next.min_by(|a, b| a.0.total_cmp(&b.0));
        next.is_some_and(|(_, rises)| rises)
    }

    /// The numbers and the place of a border.
    fn corner(&self, border: Border, across: f64) -> ([f64; 2], Place) {
        match border {
            Border::Side(number, higher) => {
                let side = &self.sides[number];
                let place = between(side.places[0], side.places[1], side.part(across));
                ([across, side.up(across) + higher], place)
            }
            Border::End(up) => ([across, up], self.face.surface.at([across, up]).0),
            Border::Step(number) => {
                // Straight from one step across to the next, for all pieces
                // that meet there.
                let up = self.steps[1].0[number];
                let step = self.steps[0].step(across);
                let [from, to] = [step, step + 1].map(|step| self.steps[0].0[step]);
                let [left, right] = [from, to].map(|from| self.face.surface.at([from, up]).0);
                let part = (across - from) / (to - from).max(f64::MIN_POSITIVE);
                ([across, up], between(left, right, part))
            }
        }
    }

    /// Adds what is between two borders in a slab.
    fn add(
        &self,
        [low, high]: [Border; 2],
        slab: [f64; 2],
        mesh: &mut Mesh,
    ) -> Result<(), ModelError> {
        let surface = self.face.surface;
        let sides = slab.map(|across| (self.corner(low, across), self.corner(high, across)));
        let pieces = match surface.is_flat() {
            true => 1,
            false => {
                let pieces =
                    |(low, high): ([f64; 2], [f64; 2])| self.steps[1].pieces(low[1], high[1]);
                let [left, right] = sides.map(|((low, _), (high, _))| pieces((low, high)));
                left.max(right)
            }
        };
        let row = |number: usize| {
            sides.map(|((low, low_place), (high, high_place))| {
                let (at, place) = match number {
                    0 => (low, low_place),
                    _ if number == pieces => (high, high_place),
                    _ => {
                        let up = self.steps[1].between(low[1], high[1], number, pieces);
                        let at = [low[0], up];
                        (at, surface.at(at).0)
                    }
                };
                let normal = surface.at(at).1;
                let normal = if self.face.is_outward {
                    normal
                } else {
                    times(normal, -1.0)
                };
                Corner {
                    place: times(place, self.face.scale).map(|part| part as f32),
                    normal: normal.map(|part| part as f32),
                    color: self.face.color,
                }
            })
        };
        self.face.work.spend(2 * pieces * surface.place_work())?;
        let mut below = row(0);
        for number in 1..=pieces {
            check_room(mesh)?;
            let above = row(number);
            let mut corners = [below[0], below[1], above[1], above[0]];
            if !self.face.is_outward {
                corners.reverse();
            }
            for corner in &corners {
                check_place(corner.place)?;
            }
            mesh.add_piece(corners);
            below = above;
        }
        Ok(())
    }
}

/// The steps up of a bent surface that are in the face from one step across to
/// the next, which need only one piece there however many slabs there are.
struct Whole<'s, 'f> {
    slabs: &'s Slabs<'f>,
    /// In which step across this is.
    step: usize,
    /// From where to where each step up is in the face, up to now.
    open: BTreeMap<usize, [f64; 2]>,
}

impl<'s, 'f> Whole<'s, 'f> {
    fn new(slabs: &'s Slabs<'f>) -> Self {
        Whole {
            slabs,
            step: 0,
            open: BTreeMap::new(),
        }
    }

    /// Says which slab is next.
    fn go_on(&mut self, [from, to]: [f64; 2], mesh: &mut Mesh) -> Result<(), ModelError> {
        let step = self.slabs.steps[0].step(from + (to - from) / 2.0);
        if step != self.step {
            self.close(mesh)?;
            self.step = step;
        }
        Ok(())
    }

    /// Adds steps up that are in the face in a slab.
    fn add(
        &mut self,
        inside: Range<usize>,
        slab: [f64; 2],
        mesh: &mut Mesh,
    ) -> Result<(), ModelError> {
        for step in inside {
            let known = self.open.get_mut(&step);
            match known {
                Some([_, to]) if *to == slab[0] => *to = slab[1],
                _ => {
                    if let Some(before) = self.open.insert(step, slab) {
                        self.add_step(step, before, mesh)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn add_step(&self, step: usize, slab: [f64; 2], mesh: &mut Mesh) -> Result<(), ModelError> {
        let borders = [step, step + 1].map(Border::Step);
        self.slabs.add(borders, slab, mesh)
    }

    fn close(&mut self, mesh: &mut Mesh) -> Result<(), ModelError> {
        for (step, slab) in std::mem::take(&mut self.open) {
            self.add_step(step, slab, mesh)?;
        }
        Ok(())
    }
}

/// Pairs of borders where the face begins at the first and ends at the second.
fn as_they_open(crossings: &[Crossing]) -> Vec<(Border, Border)> {
    let pairs = crossings.windows(2);
    let pairs = pairs.filter(|pair| pair[0].opens && !pair[1].opens);
    pairs.map(|pair| (pair[0].border, pair[1].border)).collect()
}
