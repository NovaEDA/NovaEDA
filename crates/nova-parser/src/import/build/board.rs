//! Putting a Nova board and its footprints together.

use std::collections::{HashMap, HashSet};

use nova_core::{Area, Board, Contour, Corner, Footprint, Id, Point, Project, Side, Track};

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

    /// All of them by name, as they are when the design is opened again.
    pub(crate) fn finish(mut self) -> Vec<Footprint> {
        self.all.sort_by(|a, b| a.name.cmp(&b.name));
        self.all
    }
}

/// The rectangle around the lines at the edge of the board.
pub(crate) fn outline(edges: &[Curve], notes: &mut Notes) -> Option<Area> {
    let edges: Vec<Vec<Point>> = edges.iter().map(Curve::points).collect();
    let area = Area::around(edges.iter().flatten().copied())?;
    if !is_rectangle(&edges, area) {
        notes.say("the outline of the board is not a rectangle; the rectangle around it is taken");
    }
    Some(area)
}

/// The area that a part takes, of the lines around it: the line itself if they
/// are one, or else the rectangle around them.
pub(crate) fn area_of(edges: &[Curve]) -> Option<Contour> {
    let area = Area::around(edges.iter().flat_map(Curve::points))?;
    if let (closed, true) = loops(edges)
        && let [only] = &closed[..]
        && only.as_rectangle().is_none()
    {
        return Some(only.clone());
    }
    let is_flat = area.from.x == area.to.x || area.from.y == area.to.y;
    (!is_flat).then(|| Contour::rectangle(area.from, area.to))
}

/// Puts lines that end where others start together, to closed ones. Also says
/// whether that took all of them.
pub(crate) fn loops(edges: &[Curve]) -> (Vec<Contour>, bool) {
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
    for (index, (from, _, to)) in pieces.iter().enumerate() {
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
            there.retain(|index| !is_used[*index]);
            let found = (there.iter().copied()).find(|index| {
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
    let mut is_all = true;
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
            is_all = false;
        }
    }
    (closed, is_all)
}

/// Whether every line runs along the edge of the area.
fn is_rectangle(
    edges: &[Vec<Point>],
    Area {
        from: low,
        to: high,
    }: Area,
) -> bool {
    (edges.iter().flat_map(|points| lines(points))).all(|(a, b)| {
        (a.x == b.x && (a.x == low.x || a.x == high.x))
            || (a.y == b.y && (a.y == low.y || a.y == high.y))
    })
}

/// Adds a line of copper. The first piece gets the ID `wanted`.
pub(crate) fn add_tracks(
    board: &mut Board,
    ids: &mut Ids,
    curve: &Curve,
    width: i64,
    side: Side,
    mut wanted: Option<&str>,
) {
    for (from, to) in lines(&curve.points()) {
        let track = Track {
            from,
            to,
            width,
            side,
        };
        board.tracks.insert(ids.take(wanted.take()), track);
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
    for (id, symbol) in &project.schematic.symbols {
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
        let (closed, is_all) = loops(&slot);
        assert!(is_all);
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
        let (closed, is_all) = loops(&edges);
        assert_eq!((closed.len(), is_all), (1, false));
        assert!(!area_of(&edges).unwrap().corners.is_empty());
        assert_eq!(area_of(&slot[..1]), None);
    }
}
