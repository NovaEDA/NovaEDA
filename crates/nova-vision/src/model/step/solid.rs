//! Solids, down to the lines around their faces.

use std::collections::{BTreeSet, BinaryHeap, HashMap, HashSet};
use std::rc::Rc;

use super::curve::{Conic, Curve, Spline};
use super::face::Face;
use super::file::{File, Part, Record};
use super::space::{Frame, Place, length};
use super::spline::Knots;
use super::surface::{Round, Sheet, Surface};
use super::unit::Units;
use crate::Mesh;
use crate::model::{ModelError, broken};
use crate::vector::{minus, times};

/// How far a flat piece may be from the surface, in millimeters.
const FINE: f64 = 0.01;

/// How deep curves, surfaces and shells may be made of others.
const DEEPEST: usize = 5;

/// The solids of one representation.
pub(super) struct Solids<'a, 'f> {
    file: &'a File<'f>,
    colors: &'a HashMap<u64, [u8; 4]>,
    units: Units,
    /// The places along each edge, which are the same for both faces there.
    edges: HashMap<u64, Rc<[Place]>>,
    /// The faces with lines that go the wrong way around them.
    wrong: HashSet<u64>,
    pub mesh: Mesh,
    /// How many faces cannot be shown.
    pub left_out: usize,
    /// What was wrong with the first of them.
    pub problem: Option<ModelError>,
}

impl<'a, 'f> Solids<'a, 'f> {
    pub(super) fn new(file: &'a File<'f>, colors: &'a HashMap<u64, [u8; 4]>, units: Units) -> Self {
        Solids {
            file,
            colors,
            units,
            edges: HashMap::new(),
            wrong: HashSet::new(),
            mesh: Mesh::default(),
            left_out: 0,
            problem: None,
        }
    }

    /// How far flat pieces may be from a surface, as the file measures.
    fn fine(&self) -> f64 {
        FINE / self.units.length
    }

    /// Adds an item of the representation, if it is something with a surface.
    pub(super) fn add(&mut self, id: u64, color: [u8; 4]) -> Result<(), ModelError> {
        self.add_item(id, color, 0)
    }

    fn add_item(&mut self, id: u64, color: [u8; 4], depth: usize) -> Result<(), ModelError> {
        let record = self.file.record(id);
        // What it is made of, or nothing if it is a face.
        let made_of = record.and_then(|record| {
            let part = &record.parts[0];
            Ok(match part.name {
                "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS" | "FACETED_BREP" => {
                    // What is hollow inside cannot be seen.
                    Some(vec![part.link(1)?])
                }
                "SHELL_BASED_SURFACE_MODEL" | "FACE_BASED_SURFACE_MODEL" => Some(part.links(1)?),
                "CLOSED_SHELL" | "OPEN_SHELL" | "CONNECTED_FACE_SET" => {
                    let faces = part.links(1)?;
                    let wrong = self.wrong_ways(&faces)?;
                    self.wrong.extend(wrong);
                    Some(faces)
                }
                "ORIENTED_CLOSED_SHELL" | "ORIENTED_OPEN_SHELL" | "ORIENTED_FACE" => {
                    Some(vec![part.link(2)?])
                }
                "ADVANCED_FACE" | "FACE_SURFACE" => None,
                name if is_without_surface(name) => Some(Vec::new()),
                name => return Err(broken(format!("#{id}: {name} cannot be shown"))),
            })
        });
        let color = self.colors.get(&id).copied().unwrap_or(color);
        let size = (self.mesh.corners.len(), self.mesh.triangles.len());
        let added = match made_of {
            Ok(Some(_)) if depth > DEEPEST => Err(broken(format!("#{id} is in itself"))),
            Ok(Some(all)) => {
                return (all.into_iter()).try_for_each(|id| self.add_item(id, color, depth + 1));
            }
            Ok(None) => self.add_face(id, color),
            Err(error) => Err(error),
        };
        match added {
            Err(ModelError::Broken(what)) => {
                self.mesh.corners.truncate(size.0);
                self.mesh.triangles.truncate(size.1);
                self.left_out += 1;
                self.problem.get_or_insert(ModelError::Broken(what));
                Ok(())
            }
            added => added,
        }
    }

    fn add_face(&mut self, id: u64, color: [u8; 4]) -> Result<(), ModelError> {
        let part = self.file.part(id)?;
        let surface = self.surface(part.link(2)?, 0)?;
        let lines = self.lines(&part.links(1)?)?;
        let face = Face {
            surface: &surface,
            is_outward: part.is_true(3)? != surface.is_turned(),
            is_left: !self.wrong.contains(&id),
            color,
            fine: self.fine(),
            scale: self.units.length,
            work: &self.file.work,
        };
        let before = self.mesh.triangles.len();
        face.fill(&lines, &mut self.mesh)?;
        // The whole of a file is not to be much larger than one model may be.
        let added = self.mesh.triangles.len() - before;
        self.file.work.spend(added * 200)
    }

    /// The edges along a line around a face, each with whether the line goes
    /// the same way. There are none if something else is around it.
    fn ring(&self, bound: &Part) -> Result<Vec<(u64, bool)>, ModelError> {
        let is_along = bound.is_true(2)?;
        let ring = self.file.part(bound.link(1)?)?;
        if ring.name != "EDGE_LOOP" {
            return Ok(Vec::new());
        }
        let edges = ring.links(1)?.into_iter().map(|id| {
            let edge = self.file.part_of(id, "ORIENTED_EDGE")?;
            Ok((edge.link(3)?, edge.is_true(4)? == is_along))
        });
        let mut edges = edges.collect::<Result<Vec<_>, ModelError>>()?;
        if !is_along {
            edges.reverse();
        }
        Ok(edges)
    }

    /// Finds the faces with lines that go the wrong way around them, which some
    /// programs write. Two faces that meet go along their edge in opposite
    /// directions, and a face is wrong if it does so at the fewer of its edges.
    fn wrong_ways(&self, faces: &[u64]) -> Result<Vec<u64>, ModelError> {
        let mut uses: HashMap<u64, Vec<(usize, bool)>> = HashMap::new();
        for (number, id) in faces.iter().enumerate() {
            let bounds = self.file.part(*id).and_then(|part| part.links(1));
            for bound in bounds.unwrap_or_default() {
                // What is wrong here is said when the face is added.
                let bound = self.file.part(bound);
                let ring = bound.and_then(|bound| self.ring(&bound));
                for (edge, is_along) in ring.unwrap_or_default() {
                    uses.entry(edge).or_default().push((number, is_along));
                }
            }
        }
        // For the faces beside each one, how many more edges are wrong than are
        // right.
        let mut beside: HashMap<usize, HashMap<usize, i64>> = HashMap::new();
        let mut doubtful = BTreeSet::new();
        for both in uses.values() {
            if let [(a, a_along), (b, b_along)] = both[..]
                && a != b
            {
                let is_right = a_along != b_along;
                for [face, other] in [[a, b], [b, a]] {
                    let others = beside.entry(face).or_default();
                    *others.entry(other).or_default() += if is_right { -1 } else { 1 };
                }
                if !is_right {
                    doubtful.extend([a, b]);
                }
            }
        }
        let mut wrong: HashSet<usize> = HashSet::new();
        // How many more edges are right if a face is turned.
        let gain = |face: usize, wrong: &HashSet<usize>| {
            self.file.work.spend(1 + 5 * beside[&face].len())?;
            let gains = beside[&face].iter().map(|(other, much)| {
                let is_same = wrong.contains(&face) == wrong.contains(other);
                if is_same { *much } else { -much }
            });
            Ok::<i64, ModelError>(gains.sum())
        };
        // Those of which it is the clearest are first.
        let doubtful = (doubtful.into_iter()).map(|face| Ok((gain(face, &wrong)?, face)));
        let mut doubtful = doubtful.collect::<Result<BinaryHeap<_>, ModelError>>()?;
        while let Some((expected, face)) = doubtful.pop() {
            let much = gain(face, &wrong)?;
            if much <= 0 {
                continue;
            }
            if much < expected {
                doubtful.push((much, face));
                continue;
            }
            // More edges are right each time, so this ends.
            if !wrong.remove(&face) {
                wrong.insert(face);
            }
            for other in beside[&face].keys() {
                doubtful.push((gain(*other, &wrong)?, *other));
            }
        }
        Ok(wrong.into_iter().map(|number| faces[number]).collect())
    }

    /// The lines around a face.
    fn lines(&mut self, bounds: &[u64]) -> Result<Vec<Vec<Place>>, ModelError> {
        let mut lines = Vec::new();
        let mut rings = Vec::new();
        for id in bounds {
            let bound = self.file.part(*id)?;
            let ring = self.file.part(bound.link(1)?)?;
            match ring.name {
                "EDGE_LOOP" => rings.push(self.ring(&bound)?),
                "POLY_LOOP" => {
                    let points = ring.links(1)?.into_iter();
                    let mut line = points
                        .map(|id| point(self.file, id))
                        .collect::<Result<Vec<_>, _>>()?;
                    line.extend(line.first().copied());
                    if !bound.is_true(2)? {
                        line.reverse();
                    }
                    lines.push(line);
                }
                // The end of a cone or a sphere, around which nothing goes.
                "VERTEX_LOOP" => {}
                name => return Err(broken(format!("a face with {name} around it"))),
            }
        }

        // Where a face meets itself, as a cylinder does that goes all around,
        // it goes on.
        let mut ways: HashMap<u64, [usize; 2]> = HashMap::new();
        for (edge, is_along) in rings.iter().flatten() {
            ways.entry(*edge).or_default()[usize::from(*is_along)] += 1;
        }
        let is_seam = |edge: &(u64, bool)| ways[&edge.0] == [1, 1];
        for mut ring in rings {
            let seam = ring.iter().position(is_seam);
            ring.rotate_left(seam.unwrap_or_default());
            for run in ring.split(is_seam).filter(|run| !run.is_empty()) {
                let mut line: Vec<Place> = Vec::new();
                for (edge, is_along) in run {
                    let edge = self.edge(*edge)?;
                    self.file.work.spend(edge.len())?;
                    let begin = if *is_along { edge.first() } else { edge.last() };
                    // What does not meet is taken to go straight on.
                    let meets = |last: &Place| {
                        begin.is_some_and(|begin| length(minus(*last, *begin)) <= self.fine())
                    };
                    let skipped = usize::from(line.last().is_some_and(meets));
                    match is_along {
                        true => line.extend(edge.iter().skip(skipped)),
                        false => line.extend(edge.iter().rev().skip(skipped)),
                    }
                }
                if let (None, Some(first)) = (seam, line.first().copied()) {
                    line.push(first);
                }
                lines.push(line);
            }
        }
        Ok(lines)
    }

    /// Places along an edge that are as good as it.
    fn edge(&mut self, id: u64) -> Result<Rc<[Place]>, ModelError> {
        if let Some(edge) = self.edges.get(&id) {
            return Ok(edge.clone());
        }
        let part = self.file.part_of(id, "EDGE_CURVE")?;
        let end = |at| {
            let vertex = self.file.part_of(part.link(at)?, "VERTEX_POINT")?;
            point(self.file, vertex.link(1)?)
        };
        let (from, to) = (end(1)?, end(2)?);
        let curve = self.curve(part.link(3)?, 0)?;
        let is_along = part.is_true(4)?;
        self.file
            .work
            .spend(100 + curve.work() + curve.cut_work())?;

        let (start, mut end) = (curve.find(from), curve.find(to));
        if let Some(period) = curve.period() {
            let way = if is_along { 1.0 } else { -1.0 };
            let far = ((end - start) * way).rem_euclid(period);
            let is_whole = length(minus(to, from)) < 1e-4 * self.fine();
            end = start + way * if is_whole { period } else { far };
        }
        let cuts = curve.cuts(start, end, self.fine());
        let inner = cuts.into_iter().map(|t| curve.at(t).0);
        let edge: Rc<[Place]> = [from].into_iter().chain(inner).chain([to]).collect();
        self.file.work.spend(edge.len() * curve.place_work())?;
        self.edges.insert(id, edge.clone());
        Ok(edge)
    }

    fn curve(&self, id: u64, depth: usize) -> Result<Curve, ModelError> {
        let record = self.file.record(id)?;
        if let Some(spline) = Pulled::new(&record, "CURVE", 1)? {
            let [knots] = spline.knots(&record, [spline.points.len()])?;
            return Ok(Curve::Spline(self.spline(knots, &spline)?));
        }
        let part = self.file.part(id)?;
        let conic = |kind, a, b| {
            let frame = frame(self.file, part.link(1)?)?;
            Ok(Curve::Conic {
                kind,
                at: frame.at,
                a: times(frame.axes[0], a),
                b: times(frame.axes[1], b),
            })
        };
        let size = |at| size(&part, at);
        match part.name {
            "LINE" => Ok(Curve::Line {
                at: point(self.file, part.link(1)?)?,
                along: vector(self.file, part.link(2)?)?,
            }),
            "CIRCLE" => conic(Conic::Ellipse, size(2)?, size(2)?),
            "ELLIPSE" => conic(Conic::Ellipse, size(2)?, size(3)?),
            "HYPERBOLA" => conic(Conic::Hyperbola, size(2)?, size(3)?),
            "PARABOLA" => conic(Conic::Parabola, size(2)?, size(2)?),
            "POLYLINE" => {
                let points = part.links(1)?;
                let points = points.into_iter().map(|id| {
                    let [x, y, z] = point(self.file, id)?;
                    Ok([x, y, z, 1.0])
                });
                let points = points.collect::<Result<Vec<_>, ModelError>>()?;
                self.file.work.spend(points.len() * 50)?;
                let knots = Knots::even(1, points.len(), true)?;
                Ok(Curve::Spline(Spline::new(knots, points)))
            }
            // Curves on surfaces are given in space too, and where one is cut
            // off is known by the ends of the edge.
            "SURFACE_CURVE" | "SEAM_CURVE" | "INTERSECTION_CURVE" | "TRIMMED_CURVE"
                if depth < DEEPEST =>
            {
                self.curve(part.link(1)?, depth + 1)
            }
            name => Err(broken(format!("#{id}: a line along {name}"))),
        }
    }

    fn spline(&self, knots: Knots, spline: &Pulled) -> Result<Spline, ModelError> {
        let each = 10 * (spline.degrees[0] + 1);
        self.file.work.spend(spline.points.len() * each)?;
        Ok(Spline::new(knots, spline.weighted(self.file)?))
    }

    fn surface(&self, id: u64, depth: usize) -> Result<Surface, ModelError> {
        let record = self.file.record(id)?;
        if let Some(sheet) = Pulled::new(&record, "SURFACE", 2)? {
            let row = sheet.row;
            let across = sheet.points.len() / row.max(1);
            let knots = sheet.knots(&record, [across, row])?;
            let each = 10 * (sheet.degrees[0] + 1) * (sheet.degrees[1] + 1);
            self.file.work.spend(1000 + sheet.points.len() * each)?;
            let points = sheet.weighted(self.file)?;
            return Ok(Surface::Sheet(Box::new(Sheet::new(knots, points, row))));
        }
        let part = self.file.part(id)?;
        let round = |shape| {
            let frame = frame(self.file, part.link(1)?)?;
            Ok(Surface::Round { frame, shape })
        };
        let size = |at| size(&part, at);
        match part.name {
            "PLANE" => Ok(Surface::Plane(frame(self.file, part.link(1)?)?)),
            "CYLINDRICAL_SURFACE" => round(Round::Cylinder { radius: size(2)? }),
            "CONICAL_SURFACE" => {
                let slope = (part.number(3)? * self.units.angle).tan();
                if slope.is_nan() || slope.abs() > 1e6 {
                    return Err(broken(format!("#{id}: a cone that is flat")));
                }
                let radius = part.number(2)?.abs();
                round(Round::Cone { radius, slope })
            }
            "SPHERICAL_SURFACE" => round(Round::Sphere { radius: size(2)? }),
            "TOROIDAL_SURFACE" | "DEGENERATE_TOROIDAL_SURFACE" => round(Round::Torus {
                ring: part.number(2)?.abs(),
                radius: size(3)?,
            }),
            "SURFACE_OF_REVOLUTION" => {
                let curve = self.curve(part.link(1)?, 0)?;
                Ok(Surface::turned(frame(self.file, part.link(2)?)?, curve))
            }
            "SURFACE_OF_LINEAR_EXTRUSION" => {
                let curve = self.curve(part.link(1)?, 0)?;
                Ok(Surface::swept(curve, vector(self.file, part.link(2)?)?))
            }
            "RECTANGULAR_TRIMMED_SURFACE" if depth < DEEPEST => {
                self.surface(part.link(1)?, depth + 1)
            }
            name => Err(broken(format!("#{id}: a face on {name}"))),
        }
    }
}

/// Whether something has no surface that could be shown.
fn is_without_surface(name: &str) -> bool {
    matches!(
        name,
        "GEOMETRIC_CURVE_SET" | "GEOMETRIC_SET" | "CARTESIAN_POINT" | "DIRECTION" | "PLANE"
    ) || name.starts_with("AXIS")
        || name.ends_with("CURVE")
        || name.ends_with("LINE")
        || name.starts_with("CARTESIAN_TRANSFORMATION")
        || name.starts_with("EDGE_BASED")
        || name.ends_with("REPRESENTATION_ITEM")
}

/// A curve or a surface that is pulled by points, as a file gives it.
struct Pulled {
    kind: &'static str,
    degrees: Vec<usize>,
    points: Vec<u64>,
    /// How many of them are one after the other in a surface.
    row: usize,
    weights: Option<Vec<f64>>,
    /// Where the values are that belong to one kind only.
    own: usize,
}

impl Pulled {
    /// Finds what is said about one, if it is one. `axes` is in how many
    /// directions it goes.
    fn new(record: &Record, kind: &'static str, axes: usize) -> Result<Option<Self>, ModelError> {
        // One of several kinds says each thing where it belongs, and one of a
        // single kind says all in a row after its name.
        let base = record.part(&format!("B_SPLINE_{kind}"));
        let is_apart = base.is_some_and(|_| record.parts.len() > 1);
        let kinds = ["BEZIER", "UNIFORM", "QUASI_UNIFORM"].map(|name| format!("{name}_{kind}"));
        let with_knots = format!("B_SPLINE_{kind}_WITH_KNOTS");
        let one = record
            .parts
            .first()
            .filter(|part| part.name == with_knots || kinds.iter().any(|name| name == part.name));
        let Some(part) = (if is_apart { base } else { one }) else {
            return Ok(None);
        };
        let first = usize::from(!is_apart);
        let degrees = (0..axes).map(|axis| part.count(first + axis));
        let degrees = degrees.collect::<Result<Vec<_>, _>>()?;
        let at = first + axes;
        let mut row = 0;
        let points = match axes {
            1 => part.links(at)?,
            _ => {
                let mut all = Vec::new();
                for line in part.list(at)? {
                    let line = line.list().unwrap_or_default();
                    row = line.len();
                    all.extend(line.iter().filter_map(|value| value.link()));
                }
                if part.list(at)?.len() * row != all.len() {
                    return Err(broken("a surface with rows of points that are not as long"));
                }
                all
            }
        };
        let weights = record.part(&format!("RATIONAL_B_SPLINE_{kind}"));
        let weights = weights.map(|part| match axes {
            1 => part.numbers(0),
            _ => {
                let lines = part.list(0)?.iter();
                let all = lines.flat_map(|line| line.list().unwrap_or_default());
                Ok(all.filter_map(|value| value.number()).collect())
            }
        });
        let weights = weights.transpose()?;
        if let Some(weights) = &weights
            && (weights.len() != points.len() || weights.iter().any(|weight| *weight <= 0.0))
        {
            return Err(broken("a spline with wrong weights"));
        }
        Ok(Some(Pulled {
            kind,
            degrees,
            points,
            row,
            weights,
            // After the form, whether it is closed each way, and whether it
            // meets itself.
            own: if is_apart { 0 } else { at + 3 + axes },
        }))
    }

    fn knots<const N: usize>(
        &self,
        record: &Record,
        points: [usize; N],
    ) -> Result<[Knots; N], ModelError> {
        let Pulled { kind, own, .. } = self;
        let has = |name: &str| record.part(&format!("{name}_{kind}")).is_some();
        let with_knots = record.part(&format!("B_SPLINE_{kind}_WITH_KNOTS"));
        let all = (0..N).map(|axis| {
            let (degree, points) = (self.degrees[axis], points[axis]);
            match with_knots {
                Some(part) => {
                    let counts = part.counts(own + axis)?;
                    Knots::new(degree, &part.numbers(own + N + axis)?, &counts, points)
                }
                None if has("BEZIER") => Knots::pieces(degree, points),
                None => Knots::even(degree, points, !has("UNIFORM")),
            }
        });
        let all = all.collect::<Result<Vec<_>, _>>()?;
        all.try_into().map_err(|_| broken("a spline without knots"))
    }

    /// The points, with their weights last.
    fn weighted(&self, file: &File) -> Result<Vec<[f64; 4]>, ModelError> {
        let points = self.points.iter().enumerate().map(|(at, id)| {
            let weight = self.weights.as_ref().map_or(1.0, |weights| weights[at]);
            let [x, y, z] = times(point(file, *id)?, weight);
            Ok([x, y, z, weight])
        });
        points.collect()
    }
}

/// A length that has to be one.
fn size(part: &Part, at: usize) -> Result<f64, ModelError> {
    let size = part.number(at)?.abs();
    match size > 0.0 {
        true => Ok(size),
        false => Err(broken(format!("{} without a size", part.name))),
    }
}

fn three(part: &Part) -> Result<Place, ModelError> {
    let numbers = part.numbers(1)?;
    let numbers = numbers.try_into();
    numbers.map_err(|_| broken(format!("{} without three numbers", part.name)))
}

fn point(file: &File, id: u64) -> Result<Place, ModelError> {
    three(&file.part_of(id, "CARTESIAN_POINT")?)
}

fn vector(file: &File, id: u64) -> Result<Place, ModelError> {
    let part = file.part_of(id, "VECTOR")?;
    let along = three(&file.part_of(part.link(1)?, "DIRECTION")?)?;
    // How long it is only changes the numbers of the places.
    let along = super::space::direction(along);
    let along = along.ok_or_else(|| broken(format!("#{id} goes nowhere")))?;
    Ok(times(along, size(&part, 2)?))
}

/// Axes at a place, as they are given for what is put there.
pub(super) fn frame(file: &File, id: u64) -> Result<Frame, ModelError> {
    let part = file.part(id)?;
    let direction = |at| {
        let link = part.link(at).ok()?;
        three(&file.part_of(link, "DIRECTION").ok()?).ok()
    };
    match part.name {
        "AXIS2_PLACEMENT_3D" => Ok(Frame::new(
            point(file, part.link(1)?)?,
            direction(2),
            direction(3),
        )),
        "AXIS1_PLACEMENT" => Ok(Frame::new(point(file, part.link(1)?)?, direction(2), None)),
        name => Err(broken(format!("#{id}: {name} is not a place"))),
    }
}
