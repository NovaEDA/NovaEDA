//! Writing a STEP file, which is a text as ISO 10303-21 describes it, with
//! what ISO 10303-214 has for solid bodies and for products made of others.

use std::fmt::{self, Arguments, Write};
use std::time::SystemTime;

use super::rim::{Plate, Spot, Way};
use crate::fab::civil_time;

/// A place or a direction, where `z` is out of the front of the board.
pub(super) type Vector = [f64; 3];

const UP: Vector = [0.0, 0.0, 1.0];
const RIGHT: Vector = [1.0, 0.0, 0.0];

/// The number of a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Link(u64);

impl fmt::Display for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// Records with a comma between them.
struct Links<'l>(&'l [Link]);

impl fmt::Display for Links<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, link) in self.0.iter().enumerate() {
            let comma = if index == 0 { "" } else { "," };
            write!(f, "{comma}{link}")?;
        }
        Ok(())
    }
}

/// A number, which always has a point.
struct Real(f64);

impl fmt::Display for Real {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Directions need that many places on a large board.
        let text = format!("{:.12}", self.0);
        match text.trim_end_matches('0') {
            "-0." => f.write_str("0."),
            text => f.write_str(text),
        }
    }
}

/// Something as it is written between two apostrophes.
pub(super) struct Text<'t>(pub &'t str);

impl fmt::Display for Text<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for letter in self.0.chars() {
            match letter {
                '\'' => f.write_str("''")?,
                '\\' => f.write_str("\\\\")?,
                letter => write_letter(f, letter)?,
            }
        }
        Ok(())
    }
}

/// Writes a letter in a text, of which the format only knows the old ones.
/// Those that nobody can see are left out.
pub(super) fn write_letter(to: &mut impl Write, letter: char) -> fmt::Result {
    match letter {
        ' '..='~' => to.write_char(letter),
        letter if letter.is_control() => Ok(()),
        letter if u32::from(letter) <= 0xffff => {
            write!(to, "\\X2\\{:04X}\\X0\\", u32::from(letter))
        }
        letter => write!(to, "\\X4\\{:08X}\\X0\\", u32::from(letter)),
    }
}

/// A product, and the shape that it has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Product {
    /// The record that says what it is.
    pub definition: Link,
    /// The record with its shape.
    pub shape: Link,
    /// The record with the origin in its shape.
    pub origin: Link,
}

/// Where a product is in another one, and how it is turned.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pose {
    pub at: Vector,
    pub up: Vector,
    pub right: Vector,
}

impl Pose {
    pub const HERE: Pose = Pose {
        at: [0.0; 3],
        up: UP,
        right: RIGHT,
    };
}

/// A file that is being written.
#[derive(Debug)]
pub(super) struct File {
    text: String,
    last: u64,
    /// The units of what is made here.
    units: Link,
    /// What the products are for.
    context: Link,
    /// The same for how they are looked at.
    view: Link,
}

impl File {
    /// Begins a file that is about something of this name.
    pub fn new(name: &str, made: SystemTime) -> Self {
        let [year, month, day, hour, minute, second] = civil_time(made);
        let name = Text(name);
        let text = format!(
            "ISO-10303-21;\nHEADER;\n\
             FILE_DESCRIPTION(('A board with its parts'),'2;1');\n\
             FILE_NAME('{name}','{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}',\
             (''),(''),'NovaEDA','NovaEDA','');\n\
             FILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));\n\
             ENDSEC;\nDATA;\n"
        );
        let mut file = File {
            text,
            last: 0,
            units: Link(0),
            context: Link(0),
            view: Link(0),
        };
        let context = file.add(format_args!(
            "APPLICATION_CONTEXT('core data for automotive mechanical design processes')"
        ));
        file.add(format_args!(
            "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,\
             {context})"
        ));
        file.context = file.add(format_args!("PRODUCT_CONTEXT('',{context},'mechanical')"));
        file.view = file.add(format_args!(
            "PRODUCT_DEFINITION_CONTEXT('part definition',{context},'design')"
        ));
        let length = file.add(format_args!(
            "(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))"
        ));
        let angle = file.add(format_args!(
            "(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))"
        ));
        let solid = file.add(format_args!(
            "(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())"
        ));
        let least = file.add(format_args!(
            "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-06),{length},\
             'distance_accuracy_value','')"
        ));
        file.units = file.add(format_args!(
            "(GEOMETRIC_REPRESENTATION_CONTEXT(3)\
             GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT(({least}))\
             GLOBAL_UNIT_ASSIGNED_CONTEXT(({length},{angle},{solid}))\
             REPRESENTATION_CONTEXT('',''))"
        ));
        file
    }

    /// The whole text of the file.
    pub fn finish(mut self) -> String {
        self.text.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        self.text
    }

    /// The numbers for so many records, which are then added one by one.
    pub fn reserve(&mut self, count: usize) -> impl Iterator<Item = Link> + use<> {
        let first = self.last + 1;
        self.last += count as u64;
        (first..=self.last).map(Link)
    }

    /// Adds a record under a number that was reserved. `write` writes it.
    pub fn add_as(&mut self, link: Link, write: impl FnOnce(&mut String) -> fmt::Result) {
        // Writing into a text cannot fail.
        let _ = write!(self.text, "{link}=");
        let _ = write(&mut self.text);
        self.text.push_str(";\n");
    }

    pub fn add(&mut self, record: Arguments) -> Link {
        self.last += 1;
        let link = Link(self.last);
        self.add_as(link, |text| text.write_fmt(record));
        link
    }

    fn point(&mut self, [x, y, z]: Vector) -> Link {
        let [x, y, z] = [x, y, z].map(Real);
        self.add(format_args!("CARTESIAN_POINT('',({x},{y},{z}))"))
    }

    fn direction(&mut self, [x, y, z]: Vector) -> Link {
        let [x, y, z] = [x, y, z].map(Real);
        self.add(format_args!("DIRECTION('',({x},{y},{z}))"))
    }

    /// Adds an origin with its axes.
    pub fn frame(&mut self, pose: Pose) -> Link {
        let at = self.point(pose.at);
        let (up, right) = (self.direction(pose.up), self.direction(pose.right));
        self.add(format_args!("AXIS2_PLACEMENT_3D('',{at},{up},{right})"))
    }

    /// Adds a product with this shape.
    fn product(&mut self, name: &str, shape: Link, origin: Link) -> Product {
        let (context, view, name) = (self.context, self.view, Text(name));
        let product = self.add(format_args!("PRODUCT('{name}','{name}','',({context}))"));
        let kind = "PRODUCT_RELATED_PRODUCT_CATEGORY";
        self.add(format_args!("{kind}('part',$,({product}))"));
        let kind = "PRODUCT_DEFINITION_FORMATION";
        let formation = self.add(format_args!("{kind}('','',{product})"));
        let definition = self.add(format_args!(
            "PRODUCT_DEFINITION('design','',{formation},{view})"
        ));
        let about = self.add(format_args!("PRODUCT_DEFINITION_SHAPE('','',{definition})"));
        let kind = "SHAPE_DEFINITION_REPRESENTATION";
        self.add(format_args!("{kind}({about},{shape})"));
        Product {
            definition,
            shape,
            origin,
        }
    }

    /// Adds a product that is made of plates which go from one height to
    /// another, all in one color.
    pub fn body(
        &mut self,
        name: &str,
        plates: &[Plate],
        heights: [f64; 2],
        color: [u8; 3],
    ) -> Product {
        let origin = self.frame(Pose::HERE);
        let solids: Vec<Link> = (plates.iter())
            .map(|plate| self.solid(plate, heights))
            .collect();
        let units = self.units;
        let items = Links(&solids);
        let shape = self.add(format_args!(
            "ADVANCED_BREP_SHAPE_REPRESENTATION('',({origin},{items}),{units})"
        ));
        self.paint(&solids, color);
        self.product(name, shape, origin)
    }

    /// Adds a product that others are put into. Its parts each have a name and
    /// a place.
    pub fn assembly(&mut self, name: &str, parts: &[(String, Product, Pose)]) {
        let origin = self.frame(Pose::HERE);
        let places: Vec<Link> = (parts.iter()).map(|(.., pose)| self.frame(*pose)).collect();
        let units = self.units;
        let items = Links(&places);
        let shape = self.add(format_args!(
            "SHAPE_REPRESENTATION('',({origin},{items}),{units})"
        ));
        let whole = self.product(name, shape, origin).definition;
        for (index, ((name, part, _), place)) in parts.iter().zip(places).enumerate() {
            let (from, own) = (part.origin, part.definition);
            let (number, name) = (index + 1, Text(name));
            let use_of = self.add(format_args!(
                "NEXT_ASSEMBLY_USAGE_OCCURRENCE('{number}','{name}','',{whole},{own},'{name}')"
            ));
            let about = self.add(format_args!("PRODUCT_DEFINITION_SHAPE('','',{use_of})"));
            let kind = "ITEM_DEFINED_TRANSFORMATION";
            let way = self.add(format_args!("{kind}('','',{from},{place})"));
            let own = part.shape;
            let relation = self.add(format_args!(
                "(REPRESENTATION_RELATIONSHIP('','',{own},{shape})\
                 REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION({way})\
                 SHAPE_REPRESENTATION_RELATIONSHIP())"
            ));
            let kind = "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION";
            self.add(format_args!("{kind}({relation},{about})"));
        }
    }

    /// Gives things a color.
    fn paint(&mut self, things: &[Link], color: [u8; 3]) {
        let [red, green, blue] = color.map(|part| Real(f64::from(part) / 255.0));
        let color = self.add(format_args!("COLOUR_RGB('',{red},{green},{blue})"));
        let fill = self.add(format_args!("FILL_AREA_STYLE_COLOUR('',{color})"));
        let fill = self.add(format_args!("FILL_AREA_STYLE('',({fill}))"));
        let fill = self.add(format_args!("SURFACE_STYLE_FILL_AREA({fill})"));
        let side = self.add(format_args!("SURFACE_SIDE_STYLE('',({fill}))"));
        let usage = self.add(format_args!("SURFACE_STYLE_USAGE(.BOTH.,{side})"));
        let style = self.add(format_args!("PRESENTATION_STYLE_ASSIGNMENT(({usage}))"));
        let styled: Vec<Link> = (things.iter())
            .map(|thing| self.add(format_args!("STYLED_ITEM('color',({style}),{thing})")))
            .collect();
        let (units, styled) = (self.units, Links(&styled));
        let kind = "MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION";
        self.add(format_args!("{kind}('',({styled}),{units})"));
    }

    /// Adds the solid body between two heights.
    fn solid(&mut self, plate: &Plate, heights: [f64; 2]) -> Link {
        let mut faces = Vec::new();
        let mut lines = [Vec::new(), Vec::new()];
        for rim in std::iter::once(&plate.outline).chain(&plate.holes) {
            let steps: Vec<_> = rim.steps().collect();
            let corners: Vec<[Link; 2]> = (steps.iter())
                .map(|(from, ..)| heights.map(|z| self.corner(*from, z)))
                .collect();
            let posts: Vec<Link> = (steps.iter().zip(&corners))
                .map(|((from, ..), corners)| {
                    let line = self.line([from[0], from[1], heights[0]], UP);
                    self.edge(*corners, line)
                })
                .collect();
            let next = |index: usize| (index + 1) % steps.len();
            let mut around = [Vec::new(), Vec::new()];
            for (index, (from, way, to)) in steps.iter().enumerate() {
                let edges = [0, 1].map(|side| {
                    let ends = [corners[index][side], corners[next(index)][side]];
                    let line = self.piece(*from, *way, *to, heights[side]);
                    self.edge(ends, line)
                });
                (0..2).for_each(|side| around[side].push(edges[side]));
                let ways = [
                    (edges[0], true),
                    (posts[next(index)], true),
                    (edges[1], false),
                    (posts[index], false),
                ];
                let bound = self.bound(&ways, true);
                faces.push(self.side(*from, *way, *to, heights[0], bound));
            }
            let is_outer = lines[0].is_empty();
            let [low, high] = around;
            let low: Vec<_> = low.into_iter().rev().map(|edge| (edge, false)).collect();
            let high: Vec<_> = high.into_iter().map(|edge| (edge, true)).collect();
            lines[0].push(self.bound(&low, is_outer));
            lines[1].push(self.bound(&high, is_outer));
        }
        for (side, up) in [(0, [0.0, 0.0, -1.0]), (1, UP)] {
            let frame = self.frame(Pose {
                at: [0.0, 0.0, heights[side]],
                up,
                right: RIGHT,
            });
            let plane = self.add(format_args!("PLANE('',{frame})"));
            let bounds = Links(&lines[side]);
            faces.push(self.add(format_args!("ADVANCED_FACE('',({bounds}),{plane},.T.)")));
        }
        let faces = Links(&faces);
        let shell = self.add(format_args!("CLOSED_SHELL('',({faces}))"));
        self.add(format_args!("MANIFOLD_SOLID_BREP('',{shell})"))
    }

    /// Adds the wall above a piece of a line, which is seen from its right.
    fn side(&mut self, from: Spot, way: Way, to: Spot, low: f64, bound: Link) -> Link {
        let along = unit(from, to);
        let (surface, is_outward) = match way {
            Way::Straight => {
                let frame = self.frame(Pose {
                    at: [from[0], from[1], low],
                    up: [along[1], -along[0], 0.0],
                    right: [along[0], along[1], 0.0],
                });
                (self.add(format_args!("PLANE('',{frame})")), true)
            }
            Way::Round {
                middle,
                radius,
                is_left,
            } => {
                let right = unit(middle, from);
                let frame = self.frame(Pose {
                    at: [middle[0], middle[1], low],
                    up: UP,
                    right: [right[0], right[1], 0.0],
                });
                let radius = Real(radius);
                let kind = "CYLINDRICAL_SURFACE";
                (
                    self.add(format_args!("{kind}('',{frame},{radius})")),
                    is_left,
                )
            }
        };
        let is_outward = if is_outward { "T" } else { "F" };
        self.add(format_args!(
            "ADVANCED_FACE('',({bound}),{surface},.{is_outward}.)"
        ))
    }

    fn corner(&mut self, [x, y]: Spot, z: f64) -> Link {
        let point = self.point([x, y, z]);
        self.add(format_args!("VERTEX_POINT('',{point})"))
    }

    fn edge(&mut self, [from, to]: [Link; 2], line: Link) -> Link {
        self.add(format_args!("EDGE_CURVE('',{from},{to},{line},.T.)"))
    }

    /// Adds the straight line through a place.
    fn line(&mut self, at: Vector, along: Vector) -> Link {
        let (point, along) = (self.point(at), self.direction(along));
        let along = self.add(format_args!("VECTOR('',{along},1.)"));
        self.add(format_args!("LINE('',{point},{along})"))
    }

    /// Adds the line that a piece of a rim is on.
    fn piece(&mut self, from: Spot, way: Way, to: Spot, z: f64) -> Link {
        match way {
            Way::Straight => {
                let [x, y] = unit(from, to);
                self.line([from[0], from[1], z], [x, y, 0.0])
            }
            Way::Round {
                middle,
                radius,
                is_left,
            } => {
                let right = unit(middle, from);
                // A circle goes counter-clockwise around what is up for it.
                let up = if is_left { 1.0 } else { -1.0 };
                let frame = self.frame(Pose {
                    at: [middle[0], middle[1], z],
                    up: [0.0, 0.0, up],
                    right: [right[0], right[1], 0.0],
                });
                let radius = Real(radius);
                self.add(format_args!("CIRCLE('',{frame},{radius})"))
            }
        }
    }

    /// Adds a closed way along edges, each either forward or backward.
    fn bound(&mut self, edges: &[(Link, bool)], is_outer: bool) -> Link {
        let edges: Vec<Link> = (edges.iter())
            .map(|(edge, is_forward)| {
                let is_forward = if *is_forward { "T" } else { "F" };
                self.add(format_args!("ORIENTED_EDGE('',*,*,{edge},.{is_forward}.)"))
            })
            .collect();
        let edges = Links(&edges);
        let line = self.add(format_args!("EDGE_LOOP('',({edges}))"));
        let kind = if is_outer {
            "FACE_OUTER_BOUND"
        } else {
            "FACE_BOUND"
        };
        self.add(format_args!("{kind}('',{line},.T.)"))
    }
}

/// The direction from one place to another.
fn unit(from: Spot, to: Spot) -> Spot {
    let way = [to[0] - from[0], to[1] - from[1]];
    let length = way[0].hypot(way[1]);
    match length > 0.0 {
        true => way.map(|part| part / length),
        false => [1.0, 0.0],
    }
}
