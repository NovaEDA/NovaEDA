//! What a board is made from: pictures of its layers, places to drill, and the
//! files that say both to a factory.

mod drill;
mod gerber;
mod pack;
mod picture;
mod read;

use std::collections::{BTreeMap, HashMap};

use nova_core::{Footprint, Id, InkShape, Layer, Plane, Point, Project, Side};

use crate::copper::Metal;
use crate::letters::unknown_letters;
use crate::{Bore, Island, Owner, fill};

pub use pack::{PackError, pack, unpack};
pub use picture::{Form, Picture, Piece, Role, Sheet};
pub use read::{Plot, PlotKind, Plotted, ReadError, read_plot};

/// Holes that are drilled at once.
#[derive(Debug, Clone, PartialEq)]
pub struct Drilling {
    /// The first layer that they go through, counted from the front.
    pub from: usize,
    /// The last one.
    pub to: usize,
    /// Whether they get copper inside.
    pub is_plated: bool,
    /// The holes.
    pub bores: Vec<Bore>,
}

/// All that a board is made from.
#[derive(Debug, Clone)]
pub struct Fabrication<'p> {
    /// The pictures: the copper from the front to the back, where the solder
    /// mask is open, the solder paste, the print, and the edge if there is one.
    pub pictures: Vec<Picture>,
    /// The holes.
    pub drillings: Vec<Drilling>,
    /// The names of the nets.
    pub nets: Vec<String>,
    /// What is missing or cannot be made as it is shown.
    pub notes: Vec<String>,
    /// How many layers of copper there are.
    layers: usize,
    /// The reference and the footprint of each part.
    parts: HashMap<Id, (&'p str, Option<&'p Footprint>)>,
}

impl<'p> Fabrication<'p> {
    /// Gathers what the board of a design is made from.
    pub fn new(project: &'p Project) -> Self {
        let board = &project.board;
        let mut known: HashMap<&str, Option<&Footprint>> = HashMap::new();
        let mut missing: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut parts = HashMap::new();
        for (id, part) in &board.parts {
            let footprint = part.footprint.as_deref().and_then(|name| {
                let found =
                    *(known.entry(name)).or_insert_with(|| project.libraries.footprint(name));
                if found.is_none() {
                    missing.entry(name).or_default().push(&part.reference);
                }
                found
            });
            parts.insert(*id, (part.reference.as_str(), footprint));
        }
        let metal = Metal::new(project);
        let fills = fill(project, &metal);

        let mut notes = Vec::new();
        if board.outline.is_none() {
            notes.push("The board has no outline".to_string());
        }
        notes.extend(missing.iter().map(|(name, references)| {
            let references = references.join(", ");
            format!("No library has the footprint {name} of {references}")
        }));
        let captions = board.parts.values().filter(|part| part.caption.is_some());
        let mut texts: Vec<&str> = captions.map(|part| part.reference.as_str()).collect();
        let printed = board
            .drawings
            .values()
            .filter(|own| own.plane != Plane::Note);
        let inks = printed.map(|drawing| &drawing.ink);
        let footprints = known.values().flatten();
        for ink in inks.chain(footprints.flat_map(|footprint| &footprint.ink)) {
            if let InkShape::Text(text) = &ink.shape {
                texts.push(&text.text);
            }
        }
        texts.sort_unstable();
        texts.dedup();
        for text in texts {
            if unknown_letters(text).next().is_some() {
                notes.push(format!(
                    "The text {text:?} has letters that cannot be printed; there are boxes for them"
                ));
            }
        }

        let mut groups: BTreeMap<_, Vec<Bore>> = BTreeMap::new();
        let layers = board.copper().count();
        for bore in &metal.bores {
            let Some((from, to)) = bore.layers.ends() else {
                continue;
            };
            let is_through = (from, to) == (0, layers - 1);
            let group = (!bore.is_plated, !is_through, from, to);
            groups.entry(group).or_default().push(bore.clone());
        }
        let drillings = groups
            .into_iter()
            .map(|((unplated, _, from, to), bores)| Drilling {
                from,
                to,
                is_plated: !unplated,
                bores,
            });
        Fabrication {
            drillings: drillings.collect(),
            pictures: picture::pictures(project, &metal, &fills, &parts),
            nets: metal.nets,
            notes,
            layers,
            parts,
        }
    }

    /// The reference of the part and the number of the land that this is.
    pub fn land(&self, owner: Owner) -> Option<(&'p str, &'p str)> {
        let Owner::Land(id, at) = owner else {
            return None;
        };
        let (reference, footprint) = self.parts.get(&id)?;
        Some((reference, &footprint.as_ref()?.lands.get(at)?.number))
    }

    /// The Gerber file of a picture.
    pub fn gerber(&self, picture: &Picture) -> String {
        gerber::gerber(self, picture)
    }

    /// The Excellon file of what is drilled at once.
    pub fn drill(&self, drilling: &Drilling) -> String {
        drill::drill(self, drilling)
    }

    /// The names and the content of all files, one for each picture and then
    /// one for each kind of hole. `name` is what their names begin with.
    pub fn files(&self, name: &str) -> Vec<(String, String)> {
        let pictures = self.pictures.iter().map(|picture| {
            let end = gerber::file_end(picture.sheet, self.layers);
            (format!("{name}-{end}"), self.gerber(picture))
        });
        let drillings = self.drillings.iter().map(|drilling| {
            let end = drill::file_end(drilling, self.layers);
            (format!("{name}-{end}"), self.drill(drilling))
        });
        pictures.chain(drillings).collect()
    }
}

/// The line around an area and its holes in one: it goes to each hole, around
/// it, and back the same way.
pub(crate) fn one_line(island: &Island) -> Vec<Point> {
    if island.holes.is_empty() {
        return island.outline.clone();
    }
    // The points, and for each the one after it.
    let mut points = island.outline.clone();
    let mut next: Vec<usize> = (1..points.len()).chain([0]).collect();
    let leftmost = |hole: &Vec<Point>| {
        let points = hole.iter().enumerate();
        let first = points.min_by_key(|(_, point)| (point.x, point.y));
        first.map(|(at, point)| (point.x, point.y, at))
    };
    let mut holes: Vec<_> = (island.holes.iter())
        .filter_map(|hole| Some((leftmost(hole)?, hole)))
        .collect();
    holes.sort_by_key(|(first, _)| *first);
    for ((x, y, first), hole) in holes {
        // What is there to the left of the hole, nearest to it. All holes that
        // reach that far are a part of the line already.
        let mut best: Option<(f64, usize)> = None;
        for (at, &after) in next.iter().enumerate() {
            let (a, b) = (points[at], points[after]);
            if a.y == b.y || y < a.y.min(b.y) || y > a.y.max(b.y) {
                continue;
            }
            let part = (y - a.y) as f64 / (b.y - a.y) as f64;
            let at_x = a.x as f64 + part * (b.x - a.x) as f64;
            if at_x <= x as f64 && best.is_none_or(|(known, _)| at_x > known) {
                best = Some((at_x, at));
            }
        }
        let Some((at_x, at)) = best else {
            continue;
        };
        let start = Point {
            x: at_x.round() as i64,
            y,
        };
        let way = [start]
            .into_iter()
            .chain(hole[first..].iter().copied())
            .chain(hole[..=first].iter().copied())
            .chain([start]);
        let after = next[at];
        next[at] = points.len();
        points.extend(way);
        next.extend(next.len() + 1..points.len());
        next.push(after);
    }
    let mut line = Vec::with_capacity(points.len());
    let mut at = 0;
    loop {
        line.push(points[at]);
        at = next[at];
        if at == 0 {
            break;
        }
    }
    line.dedup();
    line
}

/// What a side of the board is called in files.
fn side_name(side: Side) -> &'static str {
    match side {
        Side::Top => "top",
        Side::Bottom => "bottom",
    }
}

/// The place of a layer, counted from the front.
fn layer_number(layer: Layer, layers: usize) -> usize {
    match layer {
        Layer::Top => 0,
        Layer::Inner(number) => usize::from(number),
        Layer::Bottom => layers.saturating_sub(1),
    }
}

/// A length in millimeters without its unit, with at least so many places.
fn decimal(length: i64, least: usize) -> String {
    let sign = if length < 0 { "-" } else { "" };
    let (whole, rest) = (
        length.unsigned_abs() / 1_000_000,
        length.unsigned_abs() % 1_000_000,
    );
    let mut places = format!("{rest:06}");
    while places.len() > least && places.ends_with('0') {
        places.pop();
    }
    match places.is_empty() {
        true => format!("{sign}{whole}"),
        false => format!("{sign}{whole}.{places}"),
    }
}

#[cfg(test)]
mod tests {
    use nova_core::is_inside;

    use super::*;

    #[test]
    fn holes_become_a_part_of_the_line_around() {
        let at = |x, y| Point { x, y };
        let square = |x, y, size| {
            vec![
                at(x, y),
                at(x, y + size),
                at(x + size, y + size),
                at(x + size, y),
            ]
        };
        let island = Island {
            outline: vec![at(0, 0), at(100, 0), at(100, 100), at(0, 100)],
            holes: vec![
                square(60, 10, 20),
                square(10, 10, 20),
                square(35, 15, 10),
                square(50, 60, 30),
            ],
        };
        let line = one_line(&island);
        for x in 0..100 {
            for y in 0..100 {
                // Between the corners, where nothing is on an edge.
                let (x, y) = (10 * x + 5, 10 * y + 5);
                let far: Vec<Point> = line.iter().map(|p| at(10 * p.x, 10 * p.y)).collect();
                let is_in = |points: &[Point]| {
                    let points: Vec<Point> =
                        points.iter().map(|p| at(10 * p.x, 10 * p.y)).collect();
                    is_inside(at(x, y), &points)
                };
                let wanted = !island.holes.iter().any(|hole| is_in(hole));
                assert_eq!(is_inside(at(x, y), &far), wanted, "{x} {y}");
            }
        }
    }

    #[test]
    fn lengths_have_the_places_that_are_asked_for() {
        assert_eq!(decimal(-1_500_000, 0), "-1.5");
        assert_eq!(decimal(300_000, 3), "0.300");
        assert_eq!(decimal(2_000_000, 0), "2");
        assert_eq!(decimal(-1, 1), "-0.000001");
    }
}
