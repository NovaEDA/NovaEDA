//! A board and its parts as surfaces.

use bytemuck::{Pod, Zeroable};
use nova_core::{Area, Point, Side, parallel, slabs};
use nova_layout::{Bulk, Cover, Island, Look, Place, Wall};

use crate::vector::{Vector, unit};
use crate::{Bounds, Mesh, Model};

/// How thick copper is, in millimeters.
const COPPER: f32 = 0.035;

/// How thick the solder mask is.
const MASK: f32 = 0.02;

/// How far the print is above what is highest below it.
const INK: f32 = 0.01;

/// How far pieces of a surface go over each other, so that nothing is seen
/// between them.
const OVERLAP: f32 = 0.000_5;

const PLATED: [u8; 4] = [0xe2, 0xb4, 0x5c, 0xd0];
const EDGE: [u8; 4] = [0xb4, 0xa0, 0x6c, 0x08];
const PART: [u8; 4] = [0x3a, 0x3d, 0x44, 0x30];

/// A color, and how much it shines like metal.
fn color(cover: Cover) -> [u8; 4] {
    match cover {
        Cover::Base => [0xc2, 0xae, 0x78, 0x08],
        Cover::Mask => [0x0e, 0x4e, 0x2c, 0x28],
        Cover::MaskedCopper => [0x1b, 0x70, 0x40, 0x38],
        Cover::Copper => PLATED,
        Cover::Ink => [0xf0, 0xf0, 0xea, 0x08],
    }
}

/// How a body is turned, mirrored, stretched and moved to its place: the rows
/// of a matrix.
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct Pose {
    /// What makes up `x`, `y` and `z` there: the parts of the three axes, and
    /// what is added.
    pub rows: [[f32; 4]; 3],
}

impl Pose {
    /// Stays where it is.
    pub const HERE: Pose = Pose {
        rows: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ],
    };

    /// Where a place of the body is.
    pub fn place(&self, place: [f32; 3]) -> [f32; 3] {
        (self.rows).map(|[x, y, z, more]| x * place[0] + y * place[1] + z * place[2] + more)
    }

    /// First goes from the cube to a box with these corners, and then this.
    fn of_box(&self, from: Vector, to: Vector) -> Self {
        let rows = self.rows.map(|row| {
            let at = |axis: usize| row[axis] * (to[axis] - from[axis]);
            let more = row[3] + (0..3).map(|axis| row[axis] * from[axis]).sum::<f32>();
            [at(0), at(1), at(2), more]
        });
        Pose { rows }
    }
}

/// A surface that is in one or several places.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Body {
    /// The surface.
    pub mesh: Mesh,
    /// The places.
    pub poses: Vec<Pose>,
    /// Whether it is a part, and not the board.
    pub is_part: bool,
}

/// A board with its parts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scene {
    /// Everything there is.
    pub bodies: Vec<Body>,
}

impl Scene {
    /// Puts together a board and its parts. `model_of` says by a number which
    /// of the models a part looks like. One without a model is a box.
    pub fn new(look: &Look, models: Vec<Model>, model_of: impl Fn(&Bulk) -> Option<usize>) -> Self {
        let Some(area) = look.area() else {
            return Scene::default();
        };
        let board = Heights::new(look, area);
        let mut bodies = vec![Body {
            mesh: board.mesh(look),
            poses: vec![Pose::HERE],
            is_part: false,
        }];
        let cube = Mesh::cube(PART);
        let meshes = models.into_iter().map(|model| model.mesh);
        bodies.extend(meshes.chain([cube]).map(|mesh| Body {
            mesh,
            poses: Vec::new(),
            is_part: true,
        }));
        let boxes = bodies.len() - 1;
        for bulk in &look.parts {
            let pose = board.pose(&bulk.place);
            // The board is the first of them.
            let body = model_of(bulk).map(|model| model + 1);
            match body.filter(|body| *body < boxes) {
                Some(body) => bodies[body].poses.push(pose),
                None => {
                    let Area { from, to } = bulk.area;
                    let height = millimeters(bulk.height);
                    // Up in a footprint is less.
                    let from = [millimeters(from.x), millimeters(from.y)];
                    let to = [millimeters(to.x), millimeters(to.y)];
                    let pose = pose.of_box([from[0], -to[1], 0.0], [to[0], -from[1], height]);
                    bodies[boxes].poses.push(pose);
                }
            }
        }
        bodies.retain(|body| !body.poses.is_empty() && !body.mesh.triangles.is_empty());
        Scene { bodies }
    }

    /// The box around all of it, or nothing if there is nothing.
    pub fn bounds(&self) -> Option<Bounds> {
        let corners = self.bodies.iter().flat_map(|body| {
            let corners = body.mesh.bounds().map(|bounds| bounds.corners());
            let poses = body.poses.iter();
            poses.flat_map(move |pose| corners.into_iter().flatten().map(|at| pose.place(at)))
        });
        Bounds::around(corners)
    }
}

fn millimeters(length: i64) -> f32 {
    (length as f64 / 1e6) as f32
}

/// Where the middle of a board is, and how high what is on it.
struct Heights {
    middle: Point,
    /// The board without copper.
    base: f32,
    /// The solder mask on it.
    mask: f32,
    /// The copper, which is where the parts are.
    copper: f32,
}

impl Heights {
    fn new(look: &Look, area: Area) -> Self {
        let copper = millimeters(look.thickness) / 2.0;
        let base = copper - COPPER.min(copper / 4.0);
        Heights {
            middle: Point {
                x: area.from.x + (area.to.x - area.from.x) / 2,
                y: area.from.y + (area.to.y - area.from.y) / 2,
            },
            base,
            mask: base + MASK,
            copper,
        }
    }

    /// Where a point of the board is, to the side and to the back.
    fn at(&self, point: Point) -> [f32; 2] {
        // Whole numbers keep small steps on a large board.
        let x = point.x.saturating_sub(self.middle.x);
        [
            millimeters(x),
            millimeters(self.middle.y.saturating_sub(point.y)),
        ]
    }

    /// The place of a part: from its model, with `y` to the back and `z` away
    /// from the board, to the board.
    fn pose(&self, place: &Place) -> Pose {
        let [x, y] = self.at(place.at);
        let (sin, cos) = (f64::from(place.turn) / 1000.0).to_radians().sin_cos();
        let (sin, cos) = (sin as f32, cos as f32);
        let side = match place.side {
            Side::Top => 1.0,
            Side::Bottom => -1.0,
        };
        Pose {
            rows: [
                [side * cos, -sin, 0.0, x],
                [side * sin, cos, 0.0, y],
                [0.0, 0.0, side, side * self.copper],
            ],
        }
    }

    fn mesh(&self, look: &Look) -> Mesh {
        /// A piece of the work, which are done at the same time.
        enum Work<'l> {
            Walls(&'l [Wall]),
            Flat(&'l [Island], f32, [u8; 4]),
            Step(&'l [Island], f32, f32, [u8; 4]),
        }
        let mut work = vec![Work::Walls(&look.walls)];
        for (side, sign) in [(Side::Top, 1.0), (Side::Bottom, -1.0)] {
            let base = color(Cover::Base);
            // Under everything, so that one cannot look between the rest.
            work.push(Work::Flat(&look.body, sign * self.base, base));
            for (cover, islands) in look.side(side) {
                let color = color(*cover);
                let (height, below) = match cover {
                    Cover::Base => continue,
                    Cover::Mask => (self.mask, None),
                    Cover::MaskedCopper => (self.copper + MASK, Some(self.mask)),
                    Cover::Copper => (self.copper, Some(self.base)),
                    Cover::Ink => (self.copper + MASK + INK, None),
                };
                work.push(Work::Flat(islands, sign * height, color));
                if let Some(below) = below {
                    work.push(Work::Step(islands, sign * below, sign * height, color));
                }
            }
        }
        let meshes = parallel::map(&work, usize::MAX, |work| {
            let mut mesh = Mesh::default();
            match *work {
                Work::Walls(walls) => {
                    for wall in walls {
                        let (height, color) = match wall.is_plated {
                            true => (self.copper, PLATED),
                            false => (self.mask, EDGE),
                        };
                        self.add_wall(&mut mesh, wall.from, wall.to, [-height, height], color);
                    }
                }
                Work::Flat(islands, height, color) => {
                    self.add_flat(&mut mesh, islands, height, color);
                }
                Work::Step(islands, from, to, color) => {
                    for line in islands.iter().flat_map(Island::lines) {
                        for (a, b) in line.iter().zip(line.iter().cycle().skip(1)) {
                            self.add_wall(&mut mesh, *a, *b, [from, to], color);
                        }
                    }
                }
            }
            mesh
        });
        let mut whole = Mesh::default();
        meshes.into_iter().for_each(|mesh| whole.append(mesh));
        whole
    }

    /// Adds what is inside of islands, all of it at one height.
    fn add_flat(&self, mesh: &mut Mesh, islands: &[Island], height: f32, color: [u8; 4]) {
        let normal = [0.0, 0.0, height.signum()];
        for island in islands {
            let lines: Vec<_> = island.lines().collect();
            for corners in slabs(&lines) {
                let [mut a, mut b, mut c, mut d] = corners.map(|corner| self.at(corner));
                (a[1], b[1]) = (a[1] + OVERLAP, b[1] + OVERLAP);
                (c[1], d[1]) = (c[1] - OVERLAP, d[1] - OVERLAP);
                let places = [a, b, c, d].map(|[x, y]| [x, y, height]);
                mesh.add_quad(places, normal, color);
            }
        }
    }

    /// Adds a piece of a wall along the edge of an island.
    fn add_wall(
        &self,
        mesh: &mut Mesh,
        from: Point,
        to: Point,
        [low, high]: [f32; 2],
        color: [u8; 4],
    ) {
        let ([ax, ay], [bx, by]) = (self.at(from), self.at(to));
        let normal = unit([ay - by, bx - ax, 0.0]);
        let places = [[ax, ay, low], [bx, by, low], [bx, by, high], [ax, ay, high]];
        mesh.add_quad(places, normal, color);
    }
}
