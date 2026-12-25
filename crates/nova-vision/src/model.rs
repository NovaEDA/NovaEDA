//! Reading the models of parts from files.
//!
//! A model stands on the board at `z` 0, with `x` to the right and `y` to the
//! back as in the drawing of its footprint, and with its origin where that of
//! the footprint is.

mod stl;
mod vrml;

use std::fmt;

use crate::Mesh;
use crate::vector::Vector;

/// The most triangles of one model.
const MOST: usize = 2_000_000;

/// The color of what a file gives none for.
const PLAIN: [u8; 4] = [0x8c, 0x90, 0x98, 0x40];

/// What a part looks like.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Model {
    /// Its surface, in millimeters.
    pub mesh: Mesh,
}

/// Why a model cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    /// It is not in a format that is known. This is the ending of its name.
    Unknown(String),
    /// What is wrong in the file.
    Broken(String),
    /// There are more triangles in it than can be shown.
    TooLarge,
    /// There is no surface in it.
    Empty,
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ModelError::Unknown(ending) => {
                write!(f, "models in the format `{ending}` cannot be shown yet")
            }
            ModelError::Broken(what) => f.write_str(what),
            ModelError::TooLarge => write!(f, "it has more than {MOST} triangles"),
            ModelError::Empty => f.write_str("there is no surface in it"),
        }
    }
}

impl std::error::Error for ModelError {}

impl Model {
    /// Reads an STL file, of text or of numbers, or a VRML 2 file. Which of
    /// them it is, is known by its name.
    ///
    /// An STL file is in millimeters. A VRML file is in tenths of an inch, as
    /// is usual for the models of parts.
    ///
    /// # Errors
    ///
    /// Returns [`ModelError`] if the format is not known, or if the file does
    /// not keep to it.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_vision::Model;
    ///
    /// let text = b"solid
    ///     facet normal 0 0 1 outer loop
    ///         vertex 0 0 1 vertex 2 0 1 vertex 0 2 1
    ///     endloop endfacet
    /// endsolid";
    /// let model = Model::read("chip.stl", text)?;
    /// assert_eq!(model.mesh.triangles.len(), 1);
    /// # Ok::<(), nova_vision::ModelError>(())
    /// ```
    pub fn read(name: &str, bytes: &[u8]) -> Result<Self, ModelError> {
        let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
        let ending = ending.to_ascii_lowercase();
        let mesh = match &*ending {
            "stl" => stl::read(bytes)?,
            "wrl" | "vrml" => vrml::read(&String::from_utf8_lossy(bytes))?,
            _ => return Err(ModelError::Unknown(ending)),
        };
        match mesh.triangles.is_empty() {
            true => Err(ModelError::Empty),
            false => Ok(Model { mesh }),
        }
    }
}

/// Adds a triangle, unless there are too many or it is not at a place that
/// can be shown.
fn add(mesh: &mut Mesh, places: [Vector; 3], color: [u8; 4]) -> Result<(), ModelError> {
    if mesh.triangles.len() >= MOST {
        return Err(ModelError::TooLarge);
    }
    let mut parts = places.iter().flatten();
    if !parts.all(|part| part.abs() < 1e5) {
        return Err(ModelError::Broken(
            "it goes further than a hundred meters".to_string(),
        ));
    }
    mesh.add_triangle(places, color);
    Ok(())
}
