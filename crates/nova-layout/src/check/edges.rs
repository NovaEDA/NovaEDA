//! The edge of the board, and what is near it or beyond.

use std::collections::BTreeMap;

use nova_core::{Contour, Id, Point, Quantity, distance, distance_to_line, is_inside};

use super::{Check, Fault, Rule, is_less, less};
use crate::copper::{edge_lines, sides_of};
use crate::shape::Tree;
use crate::{Blob, BoardItem, Layers, Owner};

/// Lines that are found by where they are.
pub(super) struct Lines<T> {
    lines: Vec<(T, Blob)>,
    tree: Tree,
}

impl<T: Copy> Lines<T> {
    fn new(lines: Vec<(T, Blob)>) -> Self {
        let areas: Vec<_> = lines.iter().map(|(_, line)| line.area()).collect();
        let tree = Tree::new(&areas);
        Lines { lines, tree }
    }

    /// The line that is nearest to a blob, if one is nearer than `beyond`: how
    /// far it is and where.
    pub(super) fn nearest(&self, blob: &Blob, beyond: i64) -> Option<(T, f64, Point)> {
        let mut best: Option<(T, f64, Point)> = None;
        let area = crate::shape::grown(blob.area(), beyond);
        self.tree.near(&area, |number| {
            let (of, line) = &self.lines[number];
            let gap = line.gap(blob);
            if gap.width <= beyond as f64 && best.is_none_or(|(_, width, _)| gap.width < width) {
                best = Some((*of, gap.width, gap.at));
            }
        });
        best
    }
}

/// The lines that the board is cut along.
pub(super) fn edge(check: &Check) -> Lines<Option<Id>> {
    Lines::new(edge_lines(check.board))
}

fn item_of(edge: Option<Id>) -> BoardItem {
    edge.map_or(BoardItem::Outline, BoardItem::Object)
}

/// An edge that is not there or that no tool can follow.
pub(super) fn outline(check: &Check) -> Vec<Fault> {
    let board = check.board;
    let mut faults = Vec::new();
    let mut report = |items: Vec<BoardItem>, at: Option<Point>, message: &str| {
        faults.push(Fault {
            items,
            at,
            ..Fault::new(Rule::Outline, message.to_string())
        });
    };
    if board.outline.is_none() {
        let is_begun = check.scene.area().is_some() || !board.parts.is_empty();
        if is_begun {
            report(Vec::new(), None, "The board has no outline");
        }
        return faults;
    }
    let mut lines = Vec::new();
    for (id, contour) in board.edges() {
        let items = vec![item_of(id)];
        let what = id.map_or("The outline", |_| "A cutout");
        let first = contour.corners.first().map(|corner| corner.at);
        if is_flat(contour) {
            report(items, first, &format!("{what} is around nothing"));
        } else if let Some(at) = crosses_itself(contour) {
            report(items, Some(at), &format!("{what} crosses itself"));
        }
        let sides = sides_of(contour).map(|(from, to)| (id, Blob::line(from, to, 0)));
        lines.extend(sides);
    }
    // Each pair of lines that cross is said once.
    let mut crossed: BTreeMap<(Option<Id>, Option<Id>), Point> = BTreeMap::new();
    let lines = Lines::new(lines);
    for (id, line) in &lines.lines {
        lines.tree.near(&line.area(), |number| {
            let (other, across) = &lines.lines[number];
            let gap = line.gap(across);
            if id < other && gap.width <= 0.0 {
                crossed.entry((*id, *other)).or_insert(gap.at);
            }
        });
    }
    for ((one, two), at) in &crossed {
        let message = match one {
            None => "A cutout crosses the outline",
            Some(_) => "Two cutouts cross",
        };
        let items = [*two, *one].into_iter().map(item_of);
        report(items.collect(), Some(*at), message);
    }
    faults
}

/// Whether all of a contour is on one straight line.
fn is_flat(contour: &Contour) -> bool {
    let points = contour.points();
    let Some(first) = points.first() else {
        return true;
    };
    let far = |a: &&Point, b: &&Point| distance(*first, **a).total_cmp(&distance(*first, **b));
    let furthest = points.iter().max_by(far).unwrap_or(first);
    (points.iter()).all(|point| distance_to_line(*point, *first, *furthest) < 1.0)
}

/// Where two sides meet that do not follow each other.
fn crosses_itself(contour: &Contour) -> Option<Point> {
    let sides: Vec<_> = sides_of(contour).filter(|(from, to)| from != to).collect();
    let count = sides.len();
    let lines = sides.iter().enumerate();
    let lines = Lines::new(
        lines
            .map(|(number, (from, to))| (number, Blob::line(*from, *to, 0)))
            .collect(),
    );
    let mut found = None;
    for (number, line) in &lines.lines {
        lines.tree.near(&line.area(), |other| {
            let is_next = other == number + 1 || (*number == 0 && other == count - 1);
            if other > *number && !is_next {
                let gap = line.gap(&lines.lines[other].1);
                if gap.width <= 0.0 {
                    found = found.or(Some(gap.at));
                }
            }
        });
    }
    found
}

/// Copper and holes that are on the edge or too near to it.
pub(super) fn clearance(check: &Check) -> Vec<Fault> {
    let edge = edge(check);
    let (quantity, metal) = (Quantity::EdgeClearance, check.metal);
    let most = check.most(quantity);
    let copper = metal.copper.iter().enumerate();
    let copper = copper.map(|(number, copper)| {
        let wanted = check.of(quantity, metal.copper_case(number), copper.layers);
        (
            copper.owner,
            &copper.blob,
            check.layer(copper.layers),
            wanted,
        )
    });
    // The copper around the others is nearer than they are.
    let holes = metal.bores.iter().enumerate();
    let holes = holes.filter(|(_, bore)| !bore.is_plated);
    let holes = holes.map(|(number, bore)| {
        let wanted = check.of(quantity, metal.bore_case(number), bore.layers);
        (bore.owner, &bore.blob, None, wanted)
    });
    let mut nearest: BTreeMap<Owner, Fault> = BTreeMap::new();
    let mut widths: BTreeMap<Owner, f64> = BTreeMap::new();
    for (owner, blob, layer, wanted) in copper.chain(holes) {
        let Some((of, width, at)) = edge.nearest(blob, most) else {
            continue;
        };
        let known = widths.get(&owner);
        let is_near = width <= 0.0 || is_less(width, wanted.least);
        if !is_near || known.is_some_and(|known| *known <= width) {
            continue;
        }
        let name = check.name(owner);
        let message = match width {
            ..=0.0 => format!("On the edge: {name}"),
            width => {
                let (less, by) = (less(width, wanted.least), check.by(&wanted));
                format!("Too near: {name} and the edge, {less}{by}")
            }
        };
        let mut fault = Fault::new(Rule::EdgeClearance, message).of([owner]);
        fault.items.push(item_of(of));
        widths.insert(owner, width);
        nearest.insert(owner, fault.at(at).on(layer));
    }
    let mut faults: Vec<Fault> = nearest.into_values().collect();
    for fill in &check.scene.fills {
        let on = Layers::only(check.board, fill.layer);
        let wanted = check.of(quantity, metal.zone_case(fill.zone), on);
        let sides = edge.lines.iter().map(|(_, line)| line);
        let gaps = sides.map(|line| (fill.coast.gap(line, wanted.least), line.middle()));
        let Some((gap, at)) = gaps.min_by(|a, b| a.0.total_cmp(&b.0)) else {
            continue;
        };
        if is_less(gap, wanted.least) {
            let owner = Owner::Zone(fill.zone);
            let (name, by) = (check.name(owner), check.by(&wanted));
            let less = less(gap, wanted.least);
            let message = format!("Too near: {name} and the edge, {less}{by}");
            let fault = Fault::new(Rule::EdgeClearance, message).of([owner]);
            faults.push(fault.at(at).on(Some(fill.layer)));
        }
    }
    faults
}

/// What is not on the board. A part is one thing.
pub(super) fn outside(check: &Check) -> Vec<Fault> {
    let board = check.board;
    if board.outline.is_none() {
        return Vec::new();
    }
    // Lines beside each other are around boards of their own, and those within
    // others around what is cut out.
    let lines: Vec<Vec<Point>> = board.edges().map(|(_, line)| line.points()).collect();
    let is_on_board = |point: Point| {
        let around = lines.iter().filter(|line| is_inside(point, line));
        around.count() % 2 == 1
    };
    let edge = edge(check);
    let mut found: BTreeMap<BoardItem, (String, Point)> = BTreeMap::new();
    let copper = check.metal.copper.iter();
    let copper = copper.map(|copper| (copper.owner, &copper.blob));
    let holes = check
        .metal
        .bores
        .iter()
        .map(|bore| (bore.owner, &bore.blob));
    for (owner, blob) in copper.chain(holes) {
        let at = blob.middle();
        // Those on the edge are said to be there.
        if is_on_board(at) || edge.nearest(blob, 0).is_some() {
            continue;
        }
        let name = match board.parts.get(&owner.id()) {
            Some(part) => part.reference.clone(),
            None => check.name(owner),
        };
        let item = BoardItem::Object(owner.id());
        found.entry(item).or_insert((name, at));
    }
    for (id, part) in &board.parts {
        let has_copper = (check.footprints.get(id))
            .is_some_and(|footprint| !footprint.lands.is_empty() || !footprint.holes.is_empty());
        if !has_copper && !is_on_board(part.at) {
            let named = (part.reference.clone(), part.at);
            found.insert(BoardItem::Object(*id), named);
        }
    }
    let found = found.into_iter();
    found
        .map(|(item, (name, at))| {
            let message = format!("Outside of the board: {name}");
            let mut fault = Fault::new(Rule::Outside, message).at(at);
            fault.items.push(item);
            fault
        })
        .collect()
}
