//! Putting a Nova board and its footprints together.

use std::collections::{HashMap, HashSet};

use nova_core::{
    Align, Area, Board, Caption, Contour, Corner, Footprint, Id, Point, Project, Text, Track,
    text_width, whole,
};

use super::{Ids, Notes, Room, clean, point, unused};
use crate::import::curves::{Curve, lines};

/// The footprints that are used, each once.
#[derive(Default)]
pub(crate) struct Footprints {
    all: Vec<Footprint>,
    /// Where those of one name in the other program are, such as
    /// `Resistor_SMD:R_0603`.
    known: HashMap<String, Vec<usize>>,
    names: HashSet<String>,
    /// For what is copied while they are read.
    pub(crate) room: Room,
}

impl Footprints {
    /// The Nova name of the first footprint that the other program calls
    /// `full_name`.
    pub(crate) fn name_of(&self, full_name: &str) -> Option<&str> {
        let index = *self.known.get(full_name)?.first()?;
        Some(&self.all[index].name)
    }

    /// What the other program calls the footprints, by their Nova names.
    pub(crate) fn kinds(&self) -> HashMap<String, String> {
        let known = self.known.iter().flat_map(|(full_name, indices)| {
            let names = indices.iter().map(|index| self.all[*index].name.clone());
            names.map(move |name| (name, full_name.clone()))
        });
        known.collect()
    }

    /// Adds a footprint, unless the same is there. Returns its name, which is
    /// the one it has or, if a different one has that, a numbered one.
    pub(crate) fn add(&mut self, full_name: &str, mut footprint: Footprint) -> String {
        let name = clean(&footprint.name).replace('/', "_");
        let known = self.known.entry(full_name.to_string()).or_default();
        for &index in known.iter() {
            footprint.name.clone_from(&self.all[index].name);
            if footprint == self.all[index] {
                return footprint.name;
            }
        }
        footprint.name = unused(&mut self.names, &name);
        known.push(self.all.len());
        self.all.push(footprint.clone());
        footprint.name
    }

    /// Gives the symbols the footprints that their parts have on the board,
    /// where the other program has one name for both.
    pub(crate) fn follow_board(&self, project: &mut Project) {
        let mut kinds: HashMap<&str, &str> = HashMap::new();
        for (full_name, indices) in &self.known {
            kinds.extend((indices.iter()).map(|index| (&*self.all[*index].name, &**full_name)));
        }
        let whole = whole(&project.schematic);
        let linked: Vec<(Id, &Option<String>)> = (project.board.parts.values())
            .filter_map(|part| Some((whole.origin(part.symbol?), &part.footprint)))
            .collect();
        drop(whole);
        let mut done = HashSet::new();
        for (id, footprint) in linked {
            let Some(symbol) = project.schematic.symbols.get_mut(&id) else {
                continue;
            };
            let kind = |name: &Option<String>| kinds.get(name.as_deref()?).copied();
            let is_same = kind(&symbol.footprint).is_some_and(|own| kind(footprint) == Some(own));
            // A symbol can stand for several parts. It follows the first.
            if is_same && done.insert(id) {
                symbol.footprint.clone_from(footprint);
            }
        }
    }

    /// All of them by name, as they are when the design is opened again.
    pub(crate) fn finish(mut self) -> Vec<Footprint> {
        self.all.sort_by(|a, b| a.name.cmp(&b.name));
        self.all
    }
}

/// Takes the lines at the edge of the board for its outline, which is the
/// largest of them, and for what else it is cut along.
pub(crate) fn cut(board: &mut Board, ids: &mut Ids, edges: &[Curve], notes: &mut Notes) {
    let (closed, open) = loops(edges);
    let mut contours: Vec<Contour> = closed.into_iter().map(tidy).collect();
    if let Some(area) = around(&points_of(&open)) {
        notes.say("the outline of the board is not closed; the rectangle around it is taken");
        contours.push(Contour::rectangle(area.from, area.to));
    }
    let size = |contour: &Contour| {
        let area = Area::around(contour.points()).unwrap_or_default();
        let side = |from: i64, to: i64| from.abs_diff(to) as f64;
        side(area.from.x, area.to.x) * side(area.from.y, area.to.y)
    };
    let sizes: Vec<f64> = contours.iter().map(size).collect();
    let largest = (0..sizes.len()).max_by(|a, b| sizes[*a].total_cmp(&sizes[*b]));
    let Some(largest) = largest else {
        return;
    };
    board.outline = Some(contours.swap_remove(largest));
    for contour in contours {
        // Some files have a line twice.
        if board.edges().all(|(_, known)| *known != contour) {
            board.cuts.insert(ids.take(None), contour);
        }
    }
}

/// The rectangle around the points, unless it is flat.
fn around(points: &[Point]) -> Option<Area> {
    let area = Area::around(points.iter().copied())?;
    (area.from.x != area.to.x && area.from.y != area.to.y).then_some(area)
}

/// The contour, or the same with its corners in the usual order if it is an
/// upright rectangle.
fn tidy(contour: Contour) -> Contour {
    let corners = &contour.corners;
    let Some(area) = Area::around(corners.iter().map(|corner| corner.at)) else {
        return contour;
    };
    let rectangle = Contour::rectangle(area.from, area.to);
    let is_same = corners.len() == 4
        && (rectangle.corners.iter()).all(|corner| corners.contains(corner))
        && (0..4).all(|index| {
            let (a, b) = (corners[index].at, corners[(index + 1) % 4].at);
            a.x == b.x || a.y == b.y
        });
    if is_same { rectangle } else { contour }
}

/// The area that a part takes, of the lines around it: the line itself if they
/// are one, or else the rectangle around them.
pub(crate) fn area_of(edges: &[Curve]) -> Option<Contour> {
    let (closed, open) = loops(edges);
    if let ([only], []) = (&closed[..], &open[..])
        && only.as_rectangle().is_none()
    {
        return Some(only.clone());
    }
    let points: Vec<Point> = edges.iter().flat_map(Curve::points).collect();
    around(&points).map(|area| Contour::rectangle(area.from, area.to))
}

/// Lines that end where others start, but do not lead back to the first one.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Chain {
    /// Where each line starts, and what it leads over if it is an arc.
    pub(crate) corners: Vec<Corner>,
    /// Where the last one ends.
    pub(crate) end: Point,
}

/// The points that chains go through.
fn points_of(chains: &[Chain]) -> Vec<Point> {
    let points = chains.iter().flat_map(|chain| {
        let corners = chain.corners.iter();
        let points = corners.flat_map(|corner| [Some(corner.at), corner.over]);
        points.flatten().chain([chain.end])
    });
    points.collect()
}

/// Puts lines that end where others start together, to closed ones and to
/// chains that do not close.
pub(crate) fn loops(edges: &[Curve]) -> (Vec<Contour>, Vec<Chain>) {
    /// Ends that are this near to each other, in nanometers, may be one.
    const NEAR: i64 = 10_000;
    let cell = |point: Point| (point.x.div_euclid(NEAR), point.y.div_euclid(NEAR));

    let mut closed = Vec::new();
    // Each piece with a point that it leads over, if it is an arc.
    let mut pieces: Vec<(Point, Option<Point>, Point)> = Vec::new();
    for edge in edges {
        match (edge, edge.contour()) {
            (_, Some(contour)) => closed.push(contour),
            (Curve::Arc(spots), None) => {
                let [from, over, to] = spots.map(point);
                pieces.push((from, Some(over), to));
            }
            (_, None) => {
                let points = edge.points();
                pieces.extend(lines(&points).map(|(from, to)| (from, None, to)));
            }
        }
    }

    // The pieces that end in each place.
    let mut ends: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    // The last one of each is the first in the file.
    for (index, (from, _, to)) in pieces.iter().enumerate().rev() {
        ends.entry(cell(*from)).or_default().push(index);
        ends.entry(cell(*to)).or_default().push(index);
    }
    let is_near = |a: Point, b: Point| a.x.abs_diff(b.x).max(a.y.abs_diff(b.y)) <= NEAR as u64;
    let mut is_used = vec![false; pieces.len()];
    let mut next_at = |at: Point, is_used: &mut [bool]| {
        let (x, y) = cell(at);
        let cells = [0, -1, 1]
            .into_iter()
            .flat_map(|dx| [0, -1, 1].map(|dy| (x + dx, y + dy)));
        for cell in cells {
            let Some(there) = ends.get_mut(&cell) else {
                continue;
            };
            // Many lines can meet in one place, so that not all are looked at.
            while there.last().is_some_and(|index| is_used[*index]) {
                there.pop();
            }
            let left = there.iter().rev().copied().filter(|index| !is_used[*index]);
            let found = left.into_iter().find(|index| {
                let (from, _, to) = pieces[*index];
                is_near(from, at) || is_near(to, at)
            });
            if let Some(index) = found {
                is_used[index] = true;
                let (from, over, to) = pieces[index];
                let is_forward = is_near(from, at);
                return Some((over, if is_forward { to } else { from }));
            }
        }
        None
    };
    let mut open = Vec::new();
    for first in 0..pieces.len() {
        if is_used[first] {
            continue;
        }
        is_used[first] = true;
        let (start, over, mut at) = pieces[first];
        let mut corners = vec![Corner { at: start, over }];
        while !is_near(at, start) {
            let Some((over, next)) = next_at(at, &mut is_used) else {
                break;
            };
            corners.push(Corner { at, over });
            at = next;
        }
        let is_round = corners.iter().any(|corner| corner.over.is_some());
        if is_near(at, start) && corners.len() >= if is_round { 2 } else { 3 } {
            closed.push(Contour { corners });
        } else {
            open.push(Chain { corners, end: at });
        }
    }
    (closed, open)
}

/// Adds a line of copper, which is like `track`. The first piece gets the ID
/// `wanted`.
pub(crate) fn add_tracks(
    board: &mut Board,
    ids: &mut Ids,
    curve: &Curve,
    track: &Track,
    mut wanted: Option<&str>,
) {
    for (from, to) in lines(&curve.points()) {
        let track = Track {
            from,
            to,
            ..track.clone()
        };
        board.tracks.insert(ids.take(wanted.take()), track);
    }
}

/// Where the reference of a part is printed that is drawn as `text`.
pub(crate) fn caption(text: &Text) -> Caption {
    let half = text_width(&text.text, text.size) as f64 / 2.0;
    let aside = match text.align {
        Align::Left => half,
        Align::Middle => 0.0,
        Align::Right => -half,
    };
    let (sin, cos) = (f64::from(text.turn) / 1000.0).to_radians().sin_cos();
    Caption {
        at: Point {
            x: text.at.x + (aside * cos).round() as i64,
            y: text.at.y - (aside * sin).round() as i64,
        },
        size: text.size,
        turn: text.turn,
    }
}

/// The size of a land and how it is turned. One that is turned by quarters is
/// straight, with its sides the other way round if need be.
pub(crate) fn turned(size: (f64, f64), turn: u32) -> ((f64, f64), u32) {
    match turn % 180_000 {
        0 => (size, 0),
        90_000 => ((size.1, size.0), 0),
        turn => (size, turn),
    }
}

/// Gives the parts on the board that have no symbol yet the one with the same
/// reference, if there is just one.
pub(crate) fn link_by_reference(project: &mut Project) {
    let mut references: HashMap<&str, Option<Id>> = HashMap::new();
    let whole = whole(&project.schematic);
    for (id, symbol) in &whole.schematic.symbols {
        (references.entry(&symbol.reference))
            .and_modify(|found| *found = None)
            .or_insert(Some(*id));
    }
    for part in project.board.parts.values_mut() {
        let found = references.get(part.reference.as_str()).copied().flatten();
        part.symbol = part.symbol.or(found);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_in_any_order_become_closed_ones() {
        let line = |a, b| Curve::Open(vec![a, b]);
        // A slot of two lines and two arcs, one line backward, with a small gap.
        let slot = [
            line((0.0, 0.0), (4.0, 0.0)),
            line((0.0, 2.0), (4.0, 2.0)),
            Curve::Arc([(4.0, 0.0), (5.0, 1.0), (4.0, 2.000_002)]),
            Curve::Arc([(0.0, 2.0), (-1.0, 1.0), (0.0, 0.0)]),
        ];
        let (closed, open) = loops(&slot);
        assert!(open.is_empty());
        let round = |at, over| Corner {
            at: point(at),
            over: Some(point(over)),
        };
        let straight = |at| Corner {
            at: point(at),
            over: None,
        };
        let corners = vec![
            straight((0.0, 0.0)),
            round((4.0, 0.0), (5.0, 1.0)),
            straight((4.0, 2.000_002)),
            round((0.0, 2.0), (-1.0, 1.0)),
        ];
        assert_eq!(closed, [Contour { corners }]);

        // Without one of them it is open, and a circle beside it is closed.
        let circle = Curve::Circle {
            center: (9.0, 9.0),
            radius: 1.0,
        };
        let edges = [slot[0].clone(), slot[1].clone(), slot[2].clone(), circle];
        let (closed, open) = loops(&edges);
        assert_eq!((closed.len(), open.is_empty()), (1, false));
        assert!(!area_of(&edges).unwrap().corners.is_empty());
        assert_eq!(area_of(&slot[..1]), None);
    }
}
