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
//! | Entry | What it is |
//! |---|---|
//! | `land` | Copper for a pin: `:rect`, `:circle`, `:oval` or `:polygon`, on the surface (`:smd`), on the other side (`:back`) or around a hole (`:thru`) |
//! | `hole` | A hole without copper |
//! | `ink` | Something printed: a line, or an `:arc`, `:circle`, `:polygon` or `:text` |
//! | `keepout` | The area of the part |
//!
//! [`parse_fp`] reads a file and [`save_fp`] writes one. See
//! [`sexpr`] for the text rules.

use std::path::Path;

use crate::parser::figures::{
    contour, contour_parts, drill, drill_parts, ink, ink_parts, polygon, polygon_parts, turn,
    turn_parts,
};
use crate::parser::sexpr::{
    self, FileError, Form, Keyword, Node, ParseError, check_written, keywords, set_once,
};
use crate::utils::fs::write_replacing;
use crate::utils::path::check_stored_path;

pub use nova_core::{Area, Contour, Footprint, Hole, Ink, Land, LandKind, LandShape, Size};

keywords! {
    LandKind {
        Smd => ":smd",
        Back => ":back",
        Thru => ":thru",
    }
}

keywords! {
    LandShape {
        Rect => ":rect",
        Circle => ":circle",
        Oval => ":oval",
        Polygon => ":polygon",
    }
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
        ..Footprint::default()
    };
    for node in lists {
        let mut item = Form::new(node)?;
        match item.name() {
            "about" => {
                let about = item.value("a text")?.as_string()?;
                set_once(&mut footprint.about, about, node)?;
            }
            "land" => footprint.lands.push(land(&mut item)?),
            "hole" => footprint.holes.push(hole(&mut item)?),
            "ink" => footprint.ink.push(ink(&mut item)?),
            "keepout" => set_once(&mut footprint.keepout, contour(&mut item)?, node)?,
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
/// lands, holes, ink, keepout, solid.
///
/// # Errors
///
/// Returns [`FileError::Invalid`] if the text could not be read back as the
/// same footprint, for example a through-hole land without a drill.
pub fn serialize_fp(footprint: &Footprint) -> Result<String, FileError> {
    check_written(fp_text(footprint), footprint, parse_fp_str)
}

/// The text of a footprint, without checking that it reads back. Only for a
/// caller that checks the file the text goes into.
pub(crate) fn fp_text(footprint: &Footprint) -> String {
    let mut items = vec![
        Node::string(&footprint.name),
        Node::list("format", [Node::atom(sexpr::FORMAT.to_string())]),
    ];
    if let Some(about) = &footprint.about {
        items.push(Node::list("about", [Node::string(about)]));
    }
    items.extend(footprint.lands.iter().map(land_node));
    for hole in &footprint.holes {
        items.push(hole_node(hole));
    }
    items.extend((footprint.ink.iter()).map(|ink| Node::list("ink", ink_parts(ink))));
    if let Some(keepout) = &footprint.keepout {
        items.push(Node::list("keepout", contour_parts(keepout)));
    }
    if let Some(solid) = &footprint.solid {
        items.push(Node::list("solid", [Node::string(solid)]));
    }

    sexpr::write(&Node::list("footprint", items))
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

fn land(item: &mut Form) -> Result<Land, ParseError> {
    let number = item.value("a number")?.as_atom()?.to_string();
    let kind = item.flag()?;
    let shape = item.flag()?;
    let at = item.point(":at")?;
    let outline = polygon(item)?;
    let size = match (shape, &outline) {
        (LandShape::Polygon, None) => {
            return Err(item.error("a `:polygon` land needs `:points`"));
        }
        (LandShape::Polygon, Some(_)) => Size::default(),
        (_, Some(_)) => return Err(item.error("`:points` is only for `:polygon` lands")),
        (_, None) => {
            let [width, height] = item.required(":size")?;
            Size {
                width: width.as_positive_length()?,
                height: height.as_positive_length()?,
            }
        }
    };
    let corner = match item.optional::<1>(":corner")? {
        None => 0,
        Some([node]) => {
            let corner = node.as_length()?;
            if shape != LandShape::Rect {
                return Err(node.error("`:corner` is only for `:rect` lands"));
            }
            if corner < 0 {
                return Err(node.error("a corner must not be negative"));
            }
            if corner > size.width.min(size.height) / 2 {
                return Err(node.error("a corner takes at most half of the land"));
            }
            corner
        }
    };
    let drill = drill(item)?;
    match (kind, drill) {
        (LandKind::Thru, None) => Err(item.error("a `:thru` land needs `:drill`")),
        (LandKind::Smd | LandKind::Back, Some(_)) => {
            Err(item.error("`:drill` is only for `:thru` lands"))
        }
        _ => Ok(Land {
            number,
            kind,
            shape,
            at,
            size,
            corner,
            outline: outline.unwrap_or_default(),
            turn: turn(item)?,
            drill,
        }),
    }
}

fn land_node(land: &Land) -> Node<'_> {
    let mut parts = vec![
        Node::atom(&land.number),
        Node::atom(land.kind.as_str()),
        Node::atom(land.shape.as_str()),
    ];
    parts.extend(Node::point(":at", land.at));
    if land.shape == LandShape::Polygon {
        parts.extend(polygon_parts(&land.outline));
    } else {
        parts.extend([
            Node::atom(":size"),
            Node::length(land.size.width),
            Node::length(land.size.height),
        ]);
    }
    if land.corner != 0 {
        parts.extend([Node::atom(":corner"), Node::length(land.corner)]);
    }
    parts.extend(turn_parts(land.turn));
    if let Some(drill) = land.drill {
        parts.extend(drill_parts(drill));
    }
    Node::list("land", parts)
}

fn hole(item: &mut Form) -> Result<Hole, ParseError> {
    Ok(Hole {
        at: item.point(":at")?,
        turn: turn(item)?,
        drill: drill(item)?.ok_or_else(|| item.error("`hole` needs `:drill`"))?,
    })
}

fn hole_node(hole: &Hole) -> Node<'static> {
    let at = Node::point(":at", hole.at).to_vec();
    Node::list(
        "hole",
        [at, turn_parts(hole.turn), drill_parts(hole.drill)].concat(),
    )
}
