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

use std::path::Path;

use uuid::Uuid;

use crate::parser::sexpr::{self, FileError, Form, Node, check_written, vacant_id};
use crate::utils::fs::write_replacing;

pub use nova_core::{PlacedSymbol, Schematic, Wire};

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
    let symbols: Vec<_> = schematic.symbols.iter().collect();
    let wires: Vec<_> = schematic.wires.iter().collect();
    let mut text = sexpr::document_start("schematic");
    sexpr::write_lines(&symbols, |&(id, symbol)| symbol_node(id, symbol), &mut text);
    sexpr::write_lines(&wires, |&(id, wire)| wire_node(id, wire), &mut text);
    text.push_str(")\n");
    check_written(text, schematic, parse_sch_str)
}

fn symbol_node<'a>(id: &Uuid, symbol: &'a PlacedSymbol) -> Node<'a> {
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
    Node::list("symbol", parts)
}

fn wire_node(id: &Uuid, wire: &Wire) -> Node<'static> {
    let mut parts = vec![Node::string(id.to_string())];
    parts.extend(Node::point(":from", wire.from));
    parts.extend(Node::point(":to", wire.to));
    Node::list("wire", parts)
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
