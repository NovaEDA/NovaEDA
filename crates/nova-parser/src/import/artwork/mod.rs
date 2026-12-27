//! Taking over drawings: the outline of a board from a CAD program, or a logo.
//!
//! [`read_artwork`] reads the lines and areas of a `.dxf` or `.svg` file into
//! an [`Artwork`]. That gives them as [`Artwork::inks`], which can be printed
//! on a board, or as [`Artwork::contours`], along which a board can be cut.
//!
//! Texts, pictures and the like are left out, and so is what the file does not
//! show. [`Artwork::notes`] tells of it.

mod areas;
mod dxf;
mod lines;
mod svg;

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use nova_core::{Area, Contour, Corner, Ink, InkShape, Point};

use self::areas::{Effort, Rule, Surface, cut_white, surfaces};
use self::lines::{Line, Matrix};
use super::ImportError;
use super::build::Notes;
use super::build::board::{Chain, loops};
use super::curves::{Curve, Spot, spot};

/// The most lines that a drawing can have. A small file that uses the same
/// things again and again could fill the memory without a limit.
const MOST_LINES: usize = 200_000;

/// The furthest that something can be from the middle of a board, in
/// millimeters.
const FARTHEST: f64 = 1e6;

const TOO_MANY: &str = "the drawing has more than 200000 lines";

/// The most things of a file that are looked at. Those that are used again and
/// again count each time, even if nothing of them is drawn.
const MOST_VISITS: usize = 5_000_000;

/// The most corners that its lines can have on a board.
const MOST_CORNERS: usize = 2_000_000;

/// A drawing that is not on a board yet.
///
/// # Examples
///
/// ```no_run
/// use nova_parser::import::artwork::{Placing, read_artwork};
///
/// let logo = read_artwork("logo.svg")?;
/// let (width, _) = logo.size();
/// // It is to be 10 mm wide.
/// let placing = Placing { scale: 10.0 / width, ..Placing::default() };
/// for ink in logo.inks(&placing)? {
///     println!("{ink:?}");
/// }
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Artwork {
    figures: Vec<Figure>,
    /// The names of its layers. There are none if the file has none.
    pub layers: Vec<String>,
    /// What was left out or changed, for the user to read.
    pub notes: Vec<String>,
}

/// How a drawing is put on a board.
#[derive(Debug, Clone, PartialEq)]
pub struct Placing {
    /// How many times as large it is there.
    pub scale: f64,
    /// Where its top left is there. Without it, the drawing stays where it is
    /// in its file.
    pub at: Option<Point>,
    /// Whether it is mirrored left to right, as what is on the back has to be.
    pub is_mirrored: bool,
    /// The width of the lines that have none in the file.
    pub pen: i64,
    /// Whether the inside of lines that close is filled.
    pub fill: bool,
    /// The layers that are left out, by their numbers.
    pub without: BTreeSet<usize>,
}

impl Default for Placing {
    fn default() -> Self {
        Placing {
            scale: 1.0,
            at: None,
            is_mirrored: false,
            pen: 150_000,
            fill: false,
            without: BTreeSet::new(),
        }
    }
}

/// How something is painted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Paint {
    /// With a color that is seen on white.
    Ink,
    White,
}

/// Lines that are drawn together, in millimeters, where `y` grows downward.
#[derive(Debug, Clone, PartialEq)]
struct Figure {
    lines: Vec<Line>,
    /// How the lines are drawn, and their width if they have one.
    pen: Option<(Paint, Option<f64>)>,
    /// How the inside is filled.
    fill: Option<(Paint, Rule)>,
    layer: Option<usize>,
}

/// Reads a drawing.
///
/// # Errors
///
/// Returns [`ImportError`] if the file cannot be read, is no `.dxf` or `.svg`
/// file, or has nothing in it that could be drawn.
///
/// # Examples
///
/// ```no_run
/// use nova_parser::import::artwork::read_artwork;
///
/// let frame = read_artwork("case.dxf")?;
/// println!("{} mm wide", frame.size().0);
/// # Ok::<(), nova_parser::import::ImportError>(())
/// ```
pub fn read_artwork(path: impl AsRef<Path>) -> Result<Artwork, ImportError> {
    let file = path.as_ref();
    let bytes = std::fs::read(file).map_err(|error| ImportError::new(file, error))?;
    let ending = file.extension().and_then(|ending| ending.to_str());
    let read = match ending.unwrap_or_default().to_ascii_lowercase().as_str() {
        "dxf" => dxf::read(&bytes),
        "svg" => svg::read(&bytes),
        _ => Err("not a drawing that can be taken over; it can be a .dxf or .svg file".into()),
    };
    let sketched = read.map_err(|message| ImportError::new(file, message))?;
    sketched
        .finish()
        .map_err(|message| ImportError::new(file, message))
}

/// A drawing while it is read.
#[derive(Debug, Default)]
struct Sketched {
    figures: Vec<Figure>,
    layers: Vec<String>,
    notes: Notes,
    /// How many lines there are so far.
    count: usize,
    /// How many things were looked at.
    visits: usize,
}

impl Sketched {
    fn add(&mut self, figure: Figure) -> Result<(), String> {
        let legs = figure.lines.iter().map(|line| line.legs.len());
        self.count = self.count.saturating_add(legs.sum());
        if self.count > MOST_LINES {
            return Err(TOO_MANY.into());
        }
        let mut spots = figure.lines.iter().flat_map(Line::extremes);
        if !spots.all(|(x, y)| x.is_finite() && y.is_finite()) {
            return Err("a number in it cannot be read".into());
        }
        if figure.lines.iter().any(|line| !line.legs.is_empty()) {
            self.figures.push(figure);
        }
        Ok(())
    }

    /// Counts what is looked at.
    fn visit(&mut self, count: usize) -> Result<(), String> {
        self.visits = self.visits.saturating_add(count);
        match self.visits > MOST_VISITS {
            true => Err("it uses the same things too often".into()),
            false => Ok(()),
        }
    }

    /// The number of a layer, which is added if it is new.
    fn layer(&mut self, name: &str) -> usize {
        let known = self.layers.iter().position(|layer| layer == name);
        known.unwrap_or_else(|| {
            self.layers.push(name.to_string());
            self.layers.len() - 1
        })
    }

    fn finish(mut self) -> Result<Artwork, String> {
        let paints = |figure: &Figure| {
            let pen = figure.pen.map(|(paint, _)| paint);
            [pen, figure.fill.map(|(paint, _)| paint)]
        };
        let mut all = self.figures.iter().flat_map(paints).flatten();
        // A drawing that is only white is meant for a dark ground.
        if !all.any(|paint| paint == Paint::Ink) {
            for figure in &mut self.figures {
                figure.pen = figure.pen.map(|(_, width)| (Paint::Ink, width));
                figure.fill = figure.fill.map(|(_, rule)| (Paint::Ink, rule));
            }
        }
        for figure in &mut self.figures {
            if matches!(figure.pen, Some((Paint::White, _))) {
                figure.pen = None;
                let why = "a print has only one color";
                self.notes.left_out(("white line", why));
            }
        }
        let mut figures = self.figures;
        figures.retain(|figure| figure.pen.is_some() || figure.fill.is_some());
        let artwork = Artwork {
            figures,
            layers: self.layers,
            notes: self.notes.finish(),
        };
        let Some((from, to)) = artwork.bounds(&BTreeSet::new()) else {
            let mut message = "there is nothing in it that could be drawn".to_string();
            for note in &artwork.notes {
                message.push_str("; ");
                message.push_str(note);
            }
            return Err(message);
        };
        let far = [from.0, from.1, to.0, to.1];
        // A number that is none is not less than anything.
        if !far.iter().all(|side| side.abs() < 1e12) {
            return Err("the drawing is larger than any board".into());
        }
        Ok(artwork)
    }
}

impl Artwork {
    /// Its width and height in millimeters, without the width of its lines.
    pub fn size(&self) -> (f64, f64) {
        self.size_without(&BTreeSet::new())
    }

    /// The same without some of its layers.
    pub fn size_without(&self, layers: &BTreeSet<usize>) -> (f64, f64) {
        self.bounds(layers)
            .map_or((0.0, 0.0), |(from, to)| (to.0 - from.0, to.1 - from.1))
    }

    /// Whether some areas are filled in the file.
    pub fn is_filled(&self) -> bool {
        self.figures.iter().any(|figure| figure.fill.is_some())
    }

    /// Its top left and its bottom right.
    fn bounds(&self, without: &BTreeSet<usize>) -> Option<(Spot, Spot)> {
        let lines = self.shown(without).flat_map(|figure| &figure.lines);
        lines.flat_map(Line::extremes).fold(None, |bounds, (x, y)| {
            let (from, to) = bounds.unwrap_or(((x, y), (x, y)));
            Some(((from.0.min(x), from.1.min(y)), (to.0.max(x), to.1.max(y))))
        })
    }

    fn shown(&self, without: &BTreeSet<usize>) -> impl Iterator<Item = &Figure> {
        let is_shown = |figure: &&Figure| {
            let layer = figure.layer.as_ref();
            !layer.is_some_and(|layer| without.contains(layer))
        };
        self.figures.iter().filter(is_shown)
    }

    /// How a placing moves the drawing, to nanometers.
    fn way(&self, placing: &Placing) -> Result<Matrix, String> {
        let Some((from, to)) = self.bounds(&placing.without) else {
            return Err("nothing is left of the drawing".into());
        };
        let scale = placing.scale;
        if !(scale.is_finite() && scale > 0.0) {
            return Err("the drawing has to be larger than nothing".into());
        }
        let mirrored = if placing.is_mirrored { -1.0 } else { 1.0 };
        let (x, y) = match placing.at.map(spot) {
            Some(at) if placing.is_mirrored => (at.0 + to.0 * scale, at.1 - from.1 * scale),
            Some(at) => (at.0 - from.0 * scale, at.1 - from.1 * scale),
            // About its middle, so that it does not leave its place.
            None if placing.is_mirrored => ((from.0 + to.0) * scale, 0.0),
            None => (0.0, 0.0),
        };
        let place = Matrix([mirrored * scale, 0.0, 0.0, scale, x, y]);
        let (a, b) = (place.spot(from), place.spot(to));
        if [a.0, a.1, b.0, b.1]
            .iter()
            .any(|side| side.abs() > FARTHEST)
        {
            return Err("the drawing is larger than any board, or too far away from it".into());
        }
        let way = Matrix::scaled(1e6, 1e6).after(&place);
        let lines = self
            .shown(&placing.without)
            .flat_map(|figure| &figure.lines);
        let mut corners = 0;
        for line in lines {
            corners += line.placed(&way).corner_count();
            if corners > MOST_CORNERS {
                return Err("its curves are too many or too large".into());
            }
        }
        Ok(way)
    }

    /// What there is to print, first the areas and then the lines.
    ///
    /// White areas are cut out of those that they are on. All other colors
    /// are the same.
    ///
    /// # Errors
    ///
    /// The error says why the drawing cannot be placed like this, such as that
    /// it would be larger than any board.
    pub fn inks(&self, placing: &Placing) -> Result<Vec<Ink>, String> {
        let way = self.way(placing)?;
        let mut effort = Effort::default();
        if placing.fill {
            let (closed, open) = self.joined(placing, &way);
            let surfaces = surfaces(closed, Rule::EvenOdd, &mut effort)?;
            let mut inks = filled(surfaces, &mut effort)?;
            inks.extend(open.iter().flat_map(|chain| inks_of(chain, placing.pen)));
            return Ok(inks);
        }
        let mut areas: Vec<Surface> = Vec::new();
        let mut inks: Vec<Ink> = Vec::new();
        for figure in self.shown(&placing.without) {
            let lines = figure.lines.iter().map(|line| line.placed(&way));
            let lines: Vec<Line> = lines.collect();
            if let Some((paint, rule)) = figure.fill {
                // What is filled goes back to its start by itself.
                let contours = lines.iter().filter_map(|line| {
                    let is_closed = true;
                    let line = Line {
                        is_closed,
                        ..line.clone()
                    };
                    line.contour()
                });
                let own = surfaces(contours.collect(), rule, &mut effort)?;
                match paint {
                    Paint::Ink => areas.extend(own),
                    Paint::White => cut_white(&mut areas, own, &mut effort)?,
                }
            }
            if let Some((_, width)) = figure.pen {
                let own = width.map(|width| (width * placing.scale * 1e6).round() as i64);
                let width = own.filter(|width| *width > 0).unwrap_or(placing.pen);
                inks.extend(lines.iter().flat_map(|line| line.inks(width.max(1))));
            }
        }
        let mut all = filled(areas, &mut effort)?;
        all.append(&mut inks);
        Ok(all)
    }

    /// The closed lines of the drawing, the largest one first. Lines that end
    /// where others start are put together, even with gaps of 0.1 mm.
    ///
    /// # Errors
    ///
    /// The error says where lines end that do not close, or why the drawing
    /// cannot be placed like this.
    pub fn contours(&self, placing: &Placing) -> Result<Vec<Contour>, String> {
        let way = self.way(placing)?;
        let (mut closed, open) = self.joined(placing, &way);
        if let Some(chain) = open.first() {
            let place = |point: Point| {
                let (x, y) = spot(point);
                format!("{x:.3}, {y:.3}")
            };
            let start = chain.corners.first().map_or(chain.end, |corner| corner.at);
            let others = match open.len() - 1 {
                0 => String::new(),
                more => format!(", and {more} more"),
            };
            return Err(format!(
                "the lines do not close: one goes from {} to {}{others}",
                place(start),
                place(chain.end),
            ));
        }
        let size = |contour: &Contour| {
            let area = Area::around(contour.points()).unwrap_or_default();
            (area.to.x - area.from.x) as f64 * (area.to.y - area.from.y) as f64
        };
        closed.sort_by(|a, b| size(b).total_cmp(&size(a)));
        // Some files have a line twice.
        let mut known = HashSet::new();
        closed.retain(|contour| {
            let corners = contour.corners.iter();
            known.insert(
                corners
                    .map(|corner| (corner.at, corner.over))
                    .collect::<Vec<_>>(),
            )
        });
        Ok(closed)
    }

    /// All lines as closed ones, as far as they can be put together, and the
    /// rest.
    fn joined(&self, placing: &Placing, way: &Matrix) -> (Vec<Contour>, Vec<Chain>) {
        let mut closed = Vec::new();
        let mut pieces: Vec<Curve> = Vec::new();
        for line in self
            .shown(&placing.without)
            .flat_map(|figure| &figure.lines)
        {
            let line = line.placed(way);
            match line.contour() {
                Some(contour) => closed.push(contour),
                None => pieces.extend(curves(&line.corners())),
            }
        }
        let (more, open) = loops(&pieces);
        closed.extend(more);
        let open = bridged(open, &mut closed);
        (closed, open)
    }
}

/// The pieces between corners that follow one another.
fn curves(corners: &[Corner]) -> impl Iterator<Item = Curve> {
    let ends = corners.windows(2).map(|ends| (ends[0], ends[1].at));
    ends.map(|(corner, to)| match corner.over {
        Some(over) => Curve::Arc([spot(corner.at), spot(over), spot(to)]),
        None => Curve::Open(vec![spot(corner.at), spot(to)]),
    })
}

/// Puts chains together whose ends are near each other. Returns those that do
/// not close even so.
fn bridged(mut open: Vec<Chain>, closed: &mut Vec<Contour>) -> Vec<Chain> {
    /// The widest gap that is bridged.
    const GAP: f64 = 100_000.0;
    /// With more chains than this they are no line around something.
    const MOST: usize = 1_000;
    if open.len() > MOST {
        return open;
    }
    let is_near = |a: Point, b: Point| nova_core::distance(a, b) <= GAP;
    let mut left = Vec::new();
    while let Some(mut chain) = open.pop() {
        loop {
            let start = chain.corners.first().map_or(chain.end, |corner| corner.at);
            let next = open.iter().position(|other| {
                let from = other.corners.first().map_or(other.end, |corner| corner.at);
                is_near(from, chain.end) || is_near(other.end, chain.end)
            });
            // Short chains have both of their ends near each other.
            if chain.corners.len() > 2 && is_near(start, chain.end) {
                if start != chain.end {
                    let (at, over) = (chain.end, None);
                    chain.corners.push(Corner { at, over });
                }
                let corners = chain.corners;
                closed.push(Contour { corners });
                break;
            }
            let Some(next) = next else {
                left.push(chain);
                break;
            };
            let mut other = open.swap_remove(next);
            let from = other.corners.first().map_or(other.end, |corner| corner.at);
            if !is_near(from, chain.end) {
                other = reversed(other);
            }
            let (at, over) = (chain.end, None);
            chain.corners.push(Corner { at, over });
            chain.corners.extend(other.corners);
            chain.end = other.end;
        }
    }
    left
}

/// The chain from its end to its start.
fn reversed(chain: Chain) -> Chain {
    let end = chain.corners.first().map_or(chain.end, |corner| corner.at);
    let mut at = chain.end;
    let back = chain.corners.iter().rev().map(|corner| {
        let over = corner.over;
        let start = std::mem::replace(&mut at, corner.at);
        Corner { at: start, over }
    });
    Chain {
        corners: back.collect(),
        end,
    }
}

/// What is drawn for a chain.
fn inks_of(chain: &Chain, width: i64) -> Vec<Ink> {
    let nexts = chain.corners.iter().skip(1).map(|corner| corner.at);
    let ends = chain.corners.iter().zip(nexts.chain([chain.end]));
    let shapes = ends.map(|(corner, to)| match corner.over {
        Some(over) => InkShape::Arc {
            from: corner.at,
            over,
            to,
        },
        None => InkShape::Line {
            from: corner.at,
            to,
        },
    });
    shapes.map(|shape| Ink { shape, width }).collect()
}

/// Filled areas.
fn filled(surfaces: Vec<Surface>, effort: &mut Effort) -> Result<Vec<Ink>, String> {
    let inks = surfaces.into_iter().map(|surface| {
        let (contour, filled) = (surface.contour(effort)?, true);
        let shape = InkShape::Polygon { contour, filled };
        Ok(Ink { shape, width: 0 })
    });
    inks.collect()
}
