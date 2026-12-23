//! Reading and saving `.nva_fp` footprints, one footprint to a file.
//!
//! ```text
//! (footprint "R_0603"
//!   (format 1)
//!   (land 1 :smd :rect :at -0.825mm 0mm :size 0.8mm 0.95mm)
//!   (keepout :from -1.48mm -0.73mm :to 1.48mm 0.73mm))
//! ```
//!
//! The origin is the center of the part, `x` grows to the right and `y` grows
//! downward.
//!
//! [`parse_fp`] reads a file and [`save_fp`] writes one. See
//! [`sexpr`] for the text rules.

use std::path::Path;

use crate::parser::sexpr::{
    self, FileError, Form, Keyword, Node, ParseError, check_written, keywords, set_once,
};
use crate::utils::fs::write_replacing;
use crate::utils::path::check_stored_path;
use crate::utils::units::Point;

keywords! {
    /// How a land is mounted.
    LandKind {
        /// Soldered on the surface.
        Smd => ":smd",
        /// Soldered in a drilled hole.
        Thru => ":thru",
    }
}

keywords! {
    /// The outline of a land.
    LandShape {
        /// A rectangle.
        Rect => ":rect",
        /// A circle, or an ellipse if the two sizes differ.
        Circle => ":circle",
        /// A rectangle with round ends.
        Oval => ":oval",
    }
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

/// Reads a footprint file.
///
/// # Errors
///
/// Returns [`FileError::Io`] if the file cannot be read, and otherwise the
/// errors of [`parse_fp_str`].
pub fn parse_fp(path: impl AsRef<Path>) -> Result<Footprint, FileError> {
    parse_fp_str(&std::fs::read_to_string(path)?)
}

/// Reads a footprint from text.
///
/// # Errors
///
/// - [`FileError::UnsupportedVersion`] if `(format …)` is not 1.
/// - [`FileError::Parse`], with line and column, for broken text, unknown or
///   repeated entries, sizes that are not more than zero, a `:drill` that does
///   not fit the land kind, and a model path that is not relative.
///
/// # Examples
///
/// ```
/// use nova_parser::parser::fp_parser::parse_fp_str;
///
/// let footprint = parse_fp_str(r#"(footprint "R_0603" (format 1))"#)?;
/// assert_eq!(footprint.name, "R_0603");
/// # Ok::<(), nova_parser::parser::sexpr::FileError>(())
/// ```
pub fn parse_fp_str(text: &str) -> Result<Footprint, FileError> {
    let root = sexpr::parse(text)?;
    let (mut form, lists) = sexpr::open_file(&root, "footprint")?;
    let name_node = form.value("a name")?;
    let name = name_node.as_string()?;
    if name.is_empty() || name.contains('/') {
        return Err(name_node
            .error("a name must not be empty or contain `/`")
            .into());
    }
    form.end()?;

    let mut footprint = Footprint {
        name,
        about: None,
        lands: Vec::new(),
        ink: Vec::new(),
        keepout: None,
        solid: None,
    };
    for node in lists {
        let mut item = Form::new(node)?;
        match item.name() {
            "about" => {
                let about = item.value("a text")?.as_string()?;
                set_once(&mut footprint.about, about, node)?;
            }
            "land" => footprint.lands.push(land(&mut item)?),
            "ink" => {
                let from = item.point(":from")?;
                let to = item.point(":to")?;
                let [width] = item.required(":width")?;
                let width = positive(width)?;
                footprint.ink.push(Ink { from, to, width });
            }
            "keepout" => {
                let area = Area {
                    from: item.point(":from")?,
                    to: item.point(":to")?,
                };
                set_once(&mut footprint.keepout, area, node)?;
            }
            "solid" => {
                let path_node = item.value("a path")?;
                let path = path_node.as_string()?;
                check_stored_path(&path).map_err(|message| path_node.error(message))?;
                set_once(&mut footprint.solid, path, node)?;
            }
            other => return Err(node.error(format!("unknown entry `{other}`")).into()),
        }
        item.end()?;
    }
    Ok(footprint)
}

/// Writes a footprint as `.nva_fp` text, in the fixed order and layout: about,
/// lands, ink, keepout, solid.
///
/// # Errors
///
/// Returns [`FileError::Invalid`] if the text could not be read back as the
/// same footprint, for example a through-hole land without a drill.
pub fn serialize_fp(footprint: &Footprint) -> Result<String, FileError> {
    let mut items = vec![
        Node::string(&footprint.name),
        Node::list("format", [Node::atom(sexpr::FORMAT.to_string())]),
    ];
    if let Some(about) = &footprint.about {
        items.push(Node::list("about", [Node::string(about)]));
    }
    items.extend(footprint.lands.iter().map(land_node));
    for ink in &footprint.ink {
        let mut parts = corners(ink.from, ink.to);
        parts.extend([Node::atom(":width"), Node::length(ink.width)]);
        items.push(Node::list("ink", parts));
    }
    if let Some(area) = footprint.keepout {
        items.push(Node::list("keepout", corners(area.from, area.to)));
    }
    if let Some(solid) = &footprint.solid {
        items.push(Node::list("solid", [Node::string(solid)]));
    }

    let text = sexpr::write(&Node::list("footprint", items));
    check_written(text, footprint, parse_fp_str)
}

/// Saves a footprint, replacing the file in one step.
///
/// # Errors
///
/// Returns the errors of [`serialize_fp`], and [`FileError::Io`] if writing
/// fails. The old file is then kept.
pub fn save_fp(path: impl AsRef<Path>, footprint: &Footprint) -> Result<(), FileError> {
    let text = serialize_fp(footprint)?;
    write_replacing(path.as_ref(), &text)?;
    Ok(())
}

/// A length that must be more than zero.
fn positive(node: &Node) -> Result<i64, ParseError> {
    let length = node.as_length()?;
    if length <= 0 {
        return Err(node.error("this length must be more than zero"));
    }
    Ok(length)
}

fn land(item: &mut Form) -> Result<Land, ParseError> {
    let number = item.value("a number")?.as_atom()?.to_string();
    let kind = item.flag()?;
    let shape = item.flag()?;
    let at = item.point(":at")?;
    let [width, height] = item.required(":size")?;
    let size = Size {
        width: positive(width)?,
        height: positive(height)?,
    };
    let drill = item
        .optional::<1>(":drill")?
        .map(|[node]| positive(node))
        .transpose()?;
    match (kind, drill) {
        (LandKind::Thru, None) => Err(item.error("a `:thru` land needs `:drill`")),
        (LandKind::Smd, Some(_)) => Err(item.error("`:drill` is only for `:thru` lands")),
        _ => Ok(Land {
            number,
            kind,
            shape,
            at,
            size,
            drill,
        }),
    }
}

fn land_node(land: &Land) -> Node {
    let mut parts = vec![
        Node::atom(&land.number),
        Node::atom(land.kind.as_str()),
        Node::atom(land.shape.as_str()),
        Node::atom(":at"),
        Node::length(land.at.x),
        Node::length(land.at.y),
        Node::atom(":size"),
        Node::length(land.size.width),
        Node::length(land.size.height),
    ];
    if let Some(drill) = land.drill {
        parts.extend([Node::atom(":drill"), Node::length(drill)]);
    }
    Node::list("land", parts)
}

/// `:from x y :to x y`
fn corners(from: Point, to: Point) -> Vec<Node> {
    vec![
        Node::atom(":from"),
        Node::length(from.x),
        Node::length(from.y),
        Node::atom(":to"),
        Node::length(to.x),
        Node::length(to.y),
    ]
}
