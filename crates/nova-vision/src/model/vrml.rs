//! VRML 2 files: surfaces with colors, in groups that are turned and moved.
//! What else there can be in them, such as lights, is passed over.

use std::collections::HashMap;
use std::iter::Peekable;
use std::rc::Rc;

use super::{ModelError, PLAIN, add, broken};
use crate::Mesh;
use crate::vector::{Vector, dot, minus, plus, times, unit};

/// How deep nodes may be in each other.
const DEEPEST: usize = 100;

/// The length that 1 stands for in the models of parts, in millimeters.
const UNIT: f32 = 2.54;

/// What a node is, as far as it is of use.
#[derive(Debug, Clone)]
enum Node {
    Surface(Rc<Mesh>),
    Color([u8; 4]),
    Points(Rc<Vec<Vector>>),
    Other,
}

pub(super) fn read(text: &str) -> Result<Mesh, ModelError> {
    let head = text.trim_start_matches('\u{feff}');
    if !head.starts_with("#VRML V2.0") {
        return Err(broken("this is not a VRML 2 file"));
    }
    let mut reader = Reader {
        words: Words { rest: head }.peekable(),
        known: HashMap::new(),
        depth: 0,
        made: 0,
        cut: 0,
    };
    let mut mesh = Mesh::default();
    while reader.words.peek().is_some() {
        reader.child(&mut mesh)?;
    }
    for corner in &mut mesh.corners {
        corner.place = times(corner.place, UNIT);
    }
    Ok(mesh)
}

/// The words of a file: names, numbers and brackets. Commas are spaces.
struct Words<'t> {
    rest: &'t str,
}

impl<'t> Iterator for Words<'t> {
    type Item = &'t str;

    fn next(&mut self) -> Option<&'t str> {
        loop {
            let blank = |sign: char| sign.is_whitespace() || sign == ',';
            self.rest = self.rest.trim_start_matches(blank);
            if !self.rest.starts_with('#') {
                break;
            }
            self.rest = self.rest.split_once('\n').map_or("", |(_, rest)| rest);
        }
        let first = self.rest.chars().next()?;
        let length = match first {
            '{' | '}' | '[' | ']' => 1,
            '"' => {
                let mut is_escaped = false;
                let end = self.rest[1..].find(|sign: char| {
                    let is_end = sign == '"' && !is_escaped;
                    is_escaped = sign == '\\' && !is_escaped;
                    is_end
                });
                end.map_or(self.rest.len(), |end| end + 2)
            }
            _ => {
                let is_end = |sign: char| {
                    sign.is_whitespace() || matches!(sign, ',' | '{' | '}' | '[' | ']' | '"' | '#')
                };
                self.rest.find(is_end).unwrap_or(self.rest.len())
            }
        };
        let (word, rest) = self.rest.split_at(length);
        self.rest = rest;
        Some(word)
    }
}

struct Reader<'t> {
    words: Peekable<Words<'t>>,
    /// The nodes that have a name, to be used again.
    known: HashMap<&'t str, Node>,
    depth: usize,
    /// How many triangles were copied so far, as the same can be used again
    /// and again in itself.
    made: usize,
    /// How many triangles all faces were cut into so far, also those of nodes
    /// that are passed over.
    cut: usize,
}

impl<'t> Reader<'t> {
    fn word(&mut self) -> Result<&'t str, ModelError> {
        self.words
            .next()
            .ok_or_else(|| broken("the file ends too soon"))
    }

    fn expect(&mut self, wanted: &str) -> Result<(), ModelError> {
        match self.word()? {
            word if word == wanted => Ok(()),
            word => Err(broken(format!("`{wanted}` expected, but found `{word}`"))),
        }
    }

    fn number(&mut self) -> Result<f32, ModelError> {
        let word = self.word()?;
        let number = word.parse::<f32>().ok().filter(|number| number.is_finite());
        number.ok_or_else(|| broken(format!("a number expected, but found `{word}`")))
    }

    fn numbers<const N: usize>(&mut self) -> Result<[f32; N], ModelError> {
        let mut numbers = [0.0; N];
        for number in &mut numbers {
            *number = self.number()?;
        }
        Ok(numbers)
    }

    /// Goes on for each entry of a list, or once for one without brackets.
    fn list(
        &mut self,
        mut entry: impl FnMut(&mut Self) -> Result<(), ModelError>,
    ) -> Result<(), ModelError> {
        if self.words.next_if_eq(&"[").is_none() {
            return entry(self);
        }
        while self.words.next_if_eq(&"]").is_none() {
            entry(self)?;
        }
        Ok(())
    }

    /// Reads a node of a group into its surface.
    fn child(&mut self, into: &mut Mesh) -> Result<(), ModelError> {
        // A line between nodes that says how they move, which nothing here does.
        if self.words.next_if_eq(&"ROUTE").is_some() {
            for _ in 0..3 {
                self.word()?;
            }
            return Ok(());
        }
        if let Node::Surface(mesh) = self.node()? {
            self.made += mesh.triangles.len() + 1;
            if self.made > super::MOST {
                return Err(ModelError::TooLarge);
            }
            into.append(Mesh::clone(&mesh));
        }
        Ok(())
    }

    fn node(&mut self) -> Result<Node, ModelError> {
        let mut word = self.word()?;
        if word == "NULL" {
            return Ok(Node::Other);
        }
        if word == "USE" {
            let name = self.word()?;
            let known = self.known.get(name).cloned();
            return known.ok_or_else(|| broken(format!("there is no node `{name}` to use")));
        }
        let mut name = None;
        if word == "DEF" {
            name = Some(self.word()?);
            word = self.word()?;
        }
        if word == "PROTO" || word == "EXTERNPROTO" {
            return Err(broken("nodes of its own kind cannot be read"));
        }
        self.depth += 1;
        if self.depth > DEEPEST {
            return Err(broken("the nodes are too deep in each other"));
        }
        self.expect("{")?;
        let node = match word {
            "Transform" | "Group" | "Anchor" | "Collision" | "Billboard" => self.group()?,
            "Shape" => self.shape()?,
            "Appearance" => self.appearance()?,
            "Material" => self.material()?,
            "IndexedFaceSet" => self.faces()?,
            "Coordinate" => self.points()?,
            _ => {
                self.skip_to_end()?;
                Node::Other
            }
        };
        self.depth -= 1;
        if let Some(name) = name {
            self.known.insert(name, node.clone());
        }
        Ok(node)
    }

    /// The name of the next field of a node, or nothing at the end of it.
    fn field(&mut self) -> Result<Option<&'t str>, ModelError> {
        Ok(Some(self.word()?).filter(|word| *word != "}"))
    }

    /// Passes over the rest of a node.
    fn skip_to_end(&mut self) -> Result<(), ModelError> {
        let mut open = 1_usize;
        while open > 0 {
            match self.word()? {
                "{" => open += 1,
                "}" => open -= 1,
                _ => {}
            }
        }
        Ok(())
    }

    /// Passes over what a field is set to.
    fn skip_value(&mut self) -> Result<(), ModelError> {
        // Where the next field or the end is cannot be known without knowing
        // the field, but a value is a list, a node, or some words that are not
        // names.
        loop {
            match self.words.peek() {
                Some(&"[") => {
                    let mut open = 0_usize;
                    loop {
                        match self.word()? {
                            "[" => open += 1,
                            "]" if open == 1 => return Ok(()),
                            "]" => open -= 1,
                            _ => {}
                        }
                    }
                }
                Some(&("DEF" | "USE" | "NULL")) => return self.node().map(|_| ()),
                Some(word) if is_value(word) => {
                    self.word()?;
                }
                Some(word) if word.starts_with(|sign: char| sign.is_ascii_uppercase()) => {
                    return self.node().map(|_| ());
                }
                _ => return Ok(()),
            }
        }
    }

    fn group(&mut self) -> Result<Node, ModelError> {
        let mut mesh = Mesh::default();
        let (mut shift, mut center, mut scale) = ([0.0; 3], [0.0; 3], [1.0; 3]);
        let mut turn = [0.0, 0.0, 1.0, 0.0];
        while let Some(field) = self.field()? {
            match field {
                "children" => self.list(|reader| reader.child(&mut mesh))?,
                "translation" => shift = self.numbers()?,
                "center" => center = self.numbers()?,
                "scale" => scale = self.numbers()?,
                "rotation" => turn = self.numbers()?,
                _ => self.skip_value()?,
            }
        }
        let axis = unit([turn[0], turn[1], turn[2]]);
        for corner in &mut mesh.corners {
            let place = minus(corner.place, center);
            let place = std::array::from_fn(|at| place[at] * scale[at]);
            corner.place = plus(plus(turned(place, axis, turn[3]), center), shift);
            let normal = std::array::from_fn(|at| {
                let by = if scale[at] == 0.0 { 1.0 } else { scale[at] };
                corner.normal[at] / by
            });
            corner.normal = turned(unit(normal), axis, turn[3]);
        }
        Ok(Node::Surface(Rc::new(mesh)))
    }

    fn shape(&mut self) -> Result<Node, ModelError> {
        let (mut color, mut surface) = (PLAIN, None);
        while let Some(field) = self.field()? {
            match field {
                "appearance" => {
                    if let Node::Color(given) = self.node()? {
                        color = given;
                    }
                }
                "geometry" => {
                    if let Node::Surface(mesh) = self.node()? {
                        surface = Some(mesh);
                    }
                }
                _ => self.skip_value()?,
            }
        }
        let Some(mesh) = surface else {
            return Ok(Node::Other);
        };
        self.made += mesh.triangles.len();
        if self.made > super::MOST {
            return Err(ModelError::TooLarge);
        }
        let mut mesh = Rc::unwrap_or_clone(mesh);
        mesh.corners
            .iter_mut()
            .for_each(|corner| corner.color = color);
        Ok(Node::Surface(Rc::new(mesh)))
    }

    fn appearance(&mut self) -> Result<Node, ModelError> {
        let mut color = Node::Other;
        while let Some(field) = self.field()? {
            match field {
                "material" => color = self.node()?,
                _ => self.skip_value()?,
            }
        }
        Ok(color)
    }

    fn material(&mut self) -> Result<Node, ModelError> {
        let (mut color, mut shine) = ([0.8; 3], [0.0; 3]);
        while let Some(field) = self.field()? {
            match field {
                "diffuseColor" => color = self.numbers()?,
                "specularColor" => shine = self.numbers()?,
                _ => self.skip_value()?,
            }
        }
        let byte = |part: f32| (part.clamp(0.0, 1.0) * 255.0).round() as u8;
        let shine = shine.into_iter().fold(0.0, f32::max);
        let [red, green, blue] = color.map(byte);
        Ok(Node::Color([red, green, blue, byte(shine)]))
    }

    fn points(&mut self) -> Result<Node, ModelError> {
        let mut points = Vec::new();
        while let Some(field) = self.field()? {
            match field {
                "point" => self.list(|reader| {
                    points.push(reader.numbers()?);
                    Ok(())
                })?,
                _ => self.skip_value()?,
            }
        }
        Ok(Node::Points(Rc::new(points)))
    }

    fn faces(&mut self) -> Result<Node, ModelError> {
        let mut points = Rc::default();
        let mut numbers: Vec<i64> = Vec::new();
        while let Some(field) = self.field()? {
            match field {
                "coord" => {
                    if let Node::Points(given) = self.node()? {
                        points = given;
                    }
                }
                "coordIndex" => self.list(|reader| {
                    let word = reader.word()?;
                    let number = word.parse();
                    let number = number.map_err(|_| {
                        broken(format!(
                            "the number of a point expected, but found `{word}`"
                        ))
                    })?;
                    numbers.push(number);
                    Ok(())
                })?,
                _ => self.skip_value()?,
            }
        }
        let mut mesh = Mesh::default();
        for face in numbers.split(|number| *number < 0) {
            let corners = face.iter().map(|number| {
                let place = usize::try_from(*number).ok().and_then(|at| points.get(at));
                place.copied().ok_or_else(|| {
                    broken(format!("there is no point {number} for a face to go over"))
                })
            });
            let corners = corners.collect::<Result<Vec<Vector>, _>>()?;
            // Faces are meant to bulge outward everywhere.
            let [first, rest @ ..] = &corners[..] else {
                continue;
            };
            self.cut += rest.len().saturating_sub(1);
            if self.cut > super::MOST {
                return Err(ModelError::TooLarge);
            }
            for pair in rest.windows(2) {
                add(&mut mesh, [*first, pair[0], pair[1]], PLAIN)?;
            }
        }
        Ok(Node::Surface(Rc::new(mesh)))
    }
}

/// Whether a word is a value on its own, and not the name of a field or a node.
fn is_value(word: &str) -> bool {
    matches!(word, "TRUE" | "FALSE")
        || word.starts_with(|sign: char| sign.is_ascii_digit() || "+-.\"".contains(sign))
}

/// Turns a place about an axis through the origin, by an angle.
fn turned(place: Vector, axis: Vector, angle: f32) -> Vector {
    let (sin, cos) = angle.sin_cos();
    let along = times(axis, dot(axis, place) * (1.0 - cos));
    let beside = times(crate::vector::cross(axis, place), sin);
    plus(plus(times(place, cos), beside), along)
}
