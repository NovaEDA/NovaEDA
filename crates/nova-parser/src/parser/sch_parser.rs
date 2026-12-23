//! Reading and saving `.nva_sch` schematics.
//!
//! ```text
//! (schematic
//!   (format 1)
//!   (symbol "1111…" :lib "R_0603/Resistor/0603" :ref "R1" :value "330" :at 25.4mm 25.4mm :turn 0deg)
//!   (wire "3333…" :from 25.4mm 29.21mm :to 25.4mm 36.83mm))
//! ```
//!
//! Every object has a UUID, which stays the same when the object is moved or
//! renamed. A file is saved with the symbols first and then the wires, each in
//! ID order, so that editing one object changes one line.
//!
//! [`parse_sch`] reads a file and [`save_sch`] writes one. See [`sexpr`] for
//! the text rules.

use std::collections::BTreeMap;
use std::path::Path;

use uuid::Uuid;

use crate::parser::sexpr::{self, FileError, Form, Node, check_written, vacant_id};
use crate::utils::fs::write_replacing;
use crate::utils::units::Point;

/// The contents of one `.nva_sch` file. An ID is used by one object only.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Schematic {
    /// The parts on the sheet.
    pub symbols: BTreeMap<Uuid, PlacedSymbol>,
    /// The connections between them.
    pub wires: BTreeMap<Uuid, Wire>,
}

/// A symbol placed on a schematic.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedSymbol {
    /// Which library symbol it is, such as `R_0603/Resistor/0603`.
    pub lib: Option<String>,
    /// Reference designator, such as `R1`.
    pub reference: String,
    /// Value shown beside the part, such as `330`.
    pub value: String,
    /// Position of the symbol's origin.
    pub at: Point,
    /// Rotation in millidegrees, below `360_000`.
    pub turn: u32,
}

/// A straight connection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wire {
    /// One end.
    pub from: Point,
    /// The other end.
    pub to: Point,
}

/// Reads a schematic file.
///
/// # Errors
///
/// Returns [`FileError::Io`] if the file cannot be read, and otherwise the
/// errors of [`parse_sch_str`].
pub fn parse_sch(path: impl AsRef<Path>) -> Result<Schematic, FileError> {
    parse_sch_str(&std::fs::read_to_string(path)?)
}

/// Reads a schematic from text.
///
/// # Errors
///
/// - [`FileError::UnsupportedVersion`] if `(format …)` is not 1.
/// - [`FileError::Parse`], with line and column, for broken text, unknown or
///   missing entries, wrong values, and an ID used twice.
///
/// # Examples
///
/// ```
/// use nova_parser::parser::sch_parser::parse_sch_str;
///
/// let schematic = parse_sch_str("(schematic (format 1))")?;
/// assert!(schematic.symbols.is_empty());
/// # Ok::<(), nova_parser::parser::sexpr::FileError>(())
/// ```
pub fn parse_sch_str(text: &str) -> Result<Schematic, FileError> {
    let root = sexpr::parse(text)?;
    let (form, lists) = sexpr::open_file(&root, "schematic")?;
    form.end()?;

    let mut schematic = Schematic::default();
    for node in lists {
        let mut item = Form::new(node)?;
        match item.name() {
            "symbol" => {
                let id = item.value("an ID")?;
                let wires = &schematic.wires;
                let slot = vacant_id(&mut schematic.symbols, id, |id| wires.contains_key(id))?;
                let lib = item.optional_string(":lib")?;
                let reference = item.required_string(":ref")?;
                let value = item.required_string(":value")?;
                let at = item.point(":at")?;
                let [turn] = item.required(":turn")?;
                let symbol = PlacedSymbol {
                    lib,
                    reference,
                    value,
                    at,
                    turn: turn.as_angle()?,
                };
                slot.insert(symbol);
            }
            "wire" => {
                let id = item.value("an ID")?;
                let symbols = &schematic.symbols;
                let slot = vacant_id(&mut schematic.wires, id, |id| symbols.contains_key(id))?;
                let wire = Wire {
                    from: item.point(":from")?,
                    to: item.point(":to")?,
                };
                slot.insert(wire);
            }
            other => return Err(node.error(format!("unknown entry `{other}`")).into()),
        }
        item.end()?;
    }
    Ok(schematic)
}

/// Writes a schematic as `.nva_sch` text.
///
/// # Errors
///
/// Returns [`FileError::Invalid`] if the text could not be read back as the
/// same schematic, for example if a wire and a symbol share an ID.
pub fn serialize_sch(schematic: &Schematic) -> Result<String, FileError> {
    let mut items = vec![Node::list(
        "format",
        [Node::atom(sexpr::FORMAT.to_string())],
    )];
    for (id, symbol) in &schematic.symbols {
        let mut parts = vec![Node::string(id.to_string())];
        if let Some(lib) = &symbol.lib {
            parts.extend([Node::atom(":lib"), Node::string(lib)]);
        }
        parts.extend([
            Node::atom(":ref"),
            Node::string(&symbol.reference),
            Node::atom(":value"),
            Node::string(&symbol.value),
        ]);
        parts.extend(Node::point(":at", symbol.at));
        parts.extend([Node::atom(":turn"), Node::angle(symbol.turn)]);
        items.push(Node::list("symbol", parts));
    }
    for (id, wire) in &schematic.wires {
        let mut parts = vec![Node::string(id.to_string())];
        parts.extend(Node::point(":from", wire.from));
        parts.extend(Node::point(":to", wire.to));
        items.push(Node::list("wire", parts));
    }

    let text = sexpr::write(&Node::list("schematic", items));
    check_written(text, schematic, parse_sch_str)
}

/// Saves a schematic, replacing the file in one step.
///
/// # Errors
///
/// Returns the errors of [`serialize_sch`], and [`FileError::Io`] if writing
/// fails. The old file is then kept.
pub fn save_sch(path: impl AsRef<Path>, schematic: &Schematic) -> Result<(), FileError> {
    let text = serialize_sch(schematic)?;
    write_replacing(path.as_ref(), &text)?;
    Ok(())
}
