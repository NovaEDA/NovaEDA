//! Footprints: the copper and drawings of parts on a board.

use crate::units::Point;

/// How a land is mounted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandKind {
    /// Soldered on the surface.
    Smd,
    /// Soldered in a drilled hole.
    Thru,
}

/// The outline of a land.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandShape {
    /// A rectangle.
    Rect,
    /// A circle, or an ellipse if the two sizes differ.
    Circle,
    /// A rectangle with round ends.
    Oval,
}

/// The contents of one `.nva_fp` file.
#[derive(Debug, Clone, PartialEq)]
pub struct Footprint {
    /// Name that symbols refer to, not empty and without `/`.
    pub name: String,
    /// Short description.
    pub about: Option<String>,
    /// Copper areas the pins are soldered to.
    pub lands: Vec<Land>,
    /// Lines printed on the board.
    pub ink: Vec<Ink>,
    /// The area the part occupies, which other parts must stay out of.
    pub keepout: Option<Area>,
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
    /// Width and height, both more than zero.
    pub size: Size,
    /// Hole diameter in nanometers. Present exactly for [`LandKind::Thru`].
    pub drill: Option<i64>,
}

/// Width and height in nanometers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Size {
    /// Extent along `x`.
    pub width: i64,
    /// Extent along `y`.
    pub height: i64,
}

/// A printed line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ink {
    /// Start of the line.
    pub from: Point,
    /// End of the line.
    pub to: Point,
    /// Line width in nanometers, more than zero.
    pub width: i64,
}

/// A rectangle between two corners.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    /// One corner.
    pub from: Point,
    /// The opposite corner.
    pub to: Point,
}
