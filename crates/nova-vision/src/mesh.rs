//! Surfaces made of triangles.

use bytemuck::{Pod, Zeroable};

use crate::vector::{Vector, cross, minus, unit};

/// A corner of a triangle.
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct Corner {
    /// Where it is, in millimeters.
    pub place: [f32; 3],
    /// Straight out of the surface there.
    pub normal: [f32; 3],
    /// Red, green and blue, and last how much it shines like metal.
    pub color: [u8; 4],
}

/// A surface.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    /// The corners, each only once for all flat pieces that meet there.
    pub corners: Vec<Corner>,
    /// The triangles, by the numbers of their three corners.
    pub triangles: Vec<[u32; 3]>,
}

impl Mesh {
    /// Adds a flat piece with four corners in the order around it.
    pub(crate) fn add_quad(&mut self, places: [Vector; 4], normal: Vector, color: [u8; 4]) {
        let first = self.corners.len() as u32;
        let corners = places.map(|place| Corner {
            place,
            normal,
            color,
        });
        self.corners.extend(corners);
        // One that is a triangle has two corners at one place.
        if places[0] != places[1] {
            self.triangles.push([first, first + 1, first + 2]);
        }
        if places[2] != places[3] {
            self.triangles.push([first, first + 2, first + 3]);
        }
    }

    /// Adds a piece with four corners in the order around it, which each have a
    /// way that they face. Nothing is added if it has no width.
    pub(crate) fn add_piece(&mut self, corners: [Corner; 4]) {
        let first = self.corners.len() as u32;
        let is_same = |a: usize, b: usize| corners[a].place == corners[b].place;
        let known = self.triangles.len();
        for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
            if !(is_same(a, b) || is_same(b, c) || is_same(c, a)) {
                self.triangles.push([a, b, c].map(|at| first + at as u32));
            }
        }
        if self.triangles.len() > known {
            self.corners.extend(corners);
        }
    }

    /// Adds a triangle. Which way it faces is where its corners go around it
    /// counter-clockwise.
    pub(crate) fn add_triangle(&mut self, places: [Vector; 3], color: [u8; 4]) {
        let first = self.corners.len() as u32;
        let [a, b, c] = places;
        let normal = unit(cross(minus(b, a), minus(c, a)));
        self.corners.extend(places.map(|place| Corner {
            place,
            normal,
            color,
        }));
        self.triangles.push([first, first + 1, first + 2]);
    }

    /// Adds all of another one.
    pub(crate) fn append(&mut self, other: Mesh) {
        let first = self.corners.len() as u32;
        self.corners.extend(other.corners);
        let triangles = other.triangles.into_iter();
        let triangles = triangles.map(|corners| corners.map(|corner| corner + first));
        self.triangles.extend(triangles);
    }

    /// A box from the origin to 1 on each axis.
    pub(crate) fn cube(color: [u8; 4]) -> Self {
        let mut mesh = Mesh::default();
        for axis in 0..3 {
            for side in [0.0, 1.0] {
                let mut normal = [0.0; 3];
                normal[axis] = 2.0 * side - 1.0;
                let places = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(a, b)| {
                    let mut place = [side; 3];
                    (place[(axis + 1) % 3], place[(axis + 2) % 3]) = (a, b);
                    place
                });
                mesh.add_quad(places, normal, color);
            }
        }
        mesh
    }

    /// The box around it, or nothing if it is empty.
    pub fn bounds(&self) -> Option<Bounds> {
        Bounds::around(self.corners.iter().map(|corner| corner.place))
    }
}

/// A box along the axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// The least of each axis.
    pub from: [f32; 3],
    /// The most of each axis.
    pub to: [f32; 3],
}

impl Bounds {
    /// The smallest box around places, or nothing if there are none.
    pub fn around(places: impl IntoIterator<Item = [f32; 3]>) -> Option<Self> {
        let places = places.into_iter().map(|place| Bounds {
            from: place,
            to: place,
        });
        places.reduce(|a, b| Bounds {
            from: std::array::from_fn(|at| a.from[at].min(b.from[at])),
            to: std::array::from_fn(|at| a.to[at].max(b.to[at])),
        })
    }

    /// The eight corners.
    pub fn corners(&self) -> [[f32; 3]; 8] {
        std::array::from_fn(|number| {
            std::array::from_fn(|axis| match number >> axis & 1 {
                0 => self.from[axis],
                _ => self.to[axis],
            })
        })
    }

    /// The place in the middle.
    pub fn middle(&self) -> [f32; 3] {
        std::array::from_fn(|at| (self.from[at] + self.to[at]) / 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::dot;

    #[test]
    fn a_cube_faces_outward_on_all_sides() {
        let cube = Mesh::cube([1, 2, 3, 4]);
        assert_eq!((cube.corners.len(), cube.triangles.len()), (24, 12));
        let bounds = cube.bounds().unwrap();
        assert_eq!((bounds.from, bounds.to), ([0.0; 3], [1.0; 3]));
        for corner in &cube.corners {
            assert!(dot(minus(corner.place, [0.5; 3]), corner.normal) > 0.0);
        }
        let mut both = cube.clone();
        both.append(cube.clone());
        assert_eq!(
            both.triangles[12],
            cube.triangles[0].map(|corner| corner + 24)
        );
    }

    #[test]
    fn nothing_is_around_no_places() {
        assert_eq!(Mesh::default().bounds(), None);
    }
}
