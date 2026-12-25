//! Footprints: the copper and drawings of parts on a board.

use crate::geometry::{Contour, Ink, Size};
use crate::units::Point;

/// How a land is mounted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandKind {
    /// Soldered on the surface, on the side the part is on.
    Smd,
    /// Soldered on the surface of the other side, as at the edge of a card.
    Back,
    /// Soldered in a drilled hole, with copper on every layer.
    Thru,
}

/// The outline of a land.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandShape {
    /// A rectangle, whose corners may be round.
    Rect,
    /// A circle, or an ellipse if the two sizes differ.
    Circle,
    /// A rectangle with round ends.
    Oval,
    /// A shape of its own.
    Polygon,
}

/// How the names of files with a 3D model end, in lower case.
pub const SOLID_ENDINGS: [&str; 5] = ["step", "stp", "stl", "wrl", "vrml"];

/// The contents of one `.nva_fp` file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Footprint {
    /// Name that symbols refer to, not empty and without `/`.
    pub name: String,
    /// Short description.
    pub about: Option<String>,
    /// Copper areas the pins are soldered to.
    pub lands: Vec<Land>,
    /// Holes without copper, such as for the pegs of a connector.
    pub holes: Vec<Hole>,
    /// What is printed on the board.
    pub ink: Vec<Ink>,
    /// The area the part occupies, which other parts must stay out of.
    pub keepout: Option<Contour>,
    /// Path of the 3D model, relative to the footprint's folder, with `/`.
    pub solid: Option<String>,
}

/// A copper area for one pin.
#[derive(Debug, Clone, PartialEq)]
pub struct Land {
    /// Matches the number of a symbol pin. Several lands may share a number,
    /// for a pad made of several pieces.
    pub number: String,
    /// Surface or through-hole.
    pub kind: LandKind,
    /// Outline.
    pub shape: LandShape,
    /// Center.
    pub at: Point,
    /// Width and height, both more than zero. A polygon has none.
    pub size: Size,
    /// How round the corners of a rectangle are, in nanometers.
    pub corner: i64,
    /// The outline of a polygon, counted from the center. Other shapes have
    /// none.
    pub outline: Contour,
    /// Rotation in millidegrees, below `360_000`, counter-clockwise on the
    /// screen.
    pub turn: u32,
    /// The hole, which is a slot if the two sizes differ. It turns with the
    /// land. Present exactly for [`LandKind::Thru`].
    pub drill: Option<Size>,
}

impl Default for Land {
    /// A square surface land of one millimeter without a number.
    fn default() -> Self {
        Land {
            number: String::new(),
            kind: LandKind::Smd,
            shape: LandShape::Rect,
            at: Point::default(),
            size: Size {
                width: 1_000_000,
                height: 1_000_000,
            },
            corner: 0,
            outline: Contour::default(),
            turn: 0,
            drill: None,
        }
    }
}

/// A hole without copper.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Hole {
    /// Center.
    pub at: Point,
    /// Width and height, both more than zero. It is a slot if they differ.
    pub drill: Size,
    /// Rotation in millidegrees, below `360_000`, counter-clockwise on the
    /// screen.
    pub turn: u32,
}
