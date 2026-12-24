//! Reading and saving `.nva_sch` schematics.
//!
//! ```text
//! (schematic
//!   (format 1)
//!   (symbol "1111…" :lib "R_0603/Resistor/0603" :ref "R1" :value "330" :at 25.4mm 25.4mm :turn 0deg)
//!   (wire "3333…" :from 25.4mm 29.21mm :to 25.4mm 36.83mm)
//!   (label "4444…" :name "VCC" :kind power :at 25.4mm 21.59mm)
//!   (nc "5555…" :at 25.4mm 44.45mm)
//!   (drawing "6666…" :text "Status light" :at 12.7mm 12.7mm :size 2mm))
//! ```
//!
//! A symbol may also have `:footprint "…"` and, if it is mirrored, `:flip yes`.
//! The kind of a label is `signal`, `power` or `ground`; `signal` is left out.
//!
//! A drawing is a text or a figure for the reader. It is written as on a board,
//! but its `:width` can be left out, for a line like the others.
//!
//! Every object has a UUID, which stays the same when the object is moved or
//! renamed. A file is saved with the symbols first, then the wires, the labels,
//! the no-connect marks and the drawings, each in ID order, so that editing one
//! object changes one line.
//!
//! [`parse_sch`] reads a file and [`save_sch`] writes one. See [`sexpr`] for
//! the text rules.

use std::collections::HashSet;
use std::path::Path;

use uuid::Uuid;

use crate::parser::figures::{plain_ink, plain_ink_parts};
use crate::parser::sexpr::{self, FileError, Form, Node, check_written};
use crate::utils::fs::write_replacing;

pub use nova_core::{Label, LabelKind, NoConnect, PlacedSymbol, Schematic, Sketch, Wire};

/// The words for the kinds of labels.
const LABEL_KINDS: [(LabelKind, &str); 3] = [
    (LabelKind::Signal, "signal"),
    (LabelKind::Power, "power"),
    (LabelKind::Ground, "ground"),
];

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
    let mut used = HashSet::new();
    for node in lists {
        let mut item = Form::new(node)?;
        let name = item.name();
        if !matches!(name, "symbol" | "wire" | "label" | "nc" | "drawing") {
            return Err(node.error(format!("unknown entry `{name}`")).into());
        }
        let id_node = item.value("an ID")?;
        let id = id_node.as_id()?;
        if !used.insert(id) {
            return Err(id_node.error(format!("the ID {id} is used twice")).into());
        }
        match name {
            "symbol" => {
                let lib = item.optional_string(":lib")?;
                let reference = item.required_string(":ref")?;
                let value = item.required_string(":value")?;
                let footprint = item.optional_string(":footprint")?;
                let at = item.point(":at")?;
                let [turn] = item.required(":turn")?;
                let flip = match item.optional::<1>(":flip")? {
                    Some([word]) if word.as_atom()? == "yes" => true,
                    Some([word]) => return Err(word.error("`:flip` is only ever `yes`").into()),
                    None => false,
                };
                let symbol = PlacedSymbol {
                    lib,
                    reference,
                    value,
                    footprint,
                    at,
                    turn: turn.as_angle()?,
                    flip,
                };
                schematic.symbols.insert(id, symbol);
            }
            "wire" => {
                let wire = Wire {
                    from: item.point(":from")?,
                    to: item.point(":to")?,
                };
                schematic.wires.insert(id, wire);
            }
            "label" => {
                let [name] = item.required(":name")?;
                let text = name.as_string()?;
                if text.is_empty() {
                    return Err(name.error("the name of a label must not be empty").into());
                }
                let kind = match item.optional::<1>(":kind")? {
                    Some([word]) => label_kind(word)?,
                    None => LabelKind::Signal,
                };
                let at = item.point(":at")?;
                let label = Label {
                    name: text,
                    kind,
                    at,
                };
                schematic.labels.insert(id, label);
            }
            "nc" => {
                let at = item.point(":at")?;
                schematic.no_connects.insert(id, NoConnect { at });
            }
            _ => {
                let ink = plain_ink(&mut item)?;
                schematic.sketches.insert(id, Sketch { ink });
            }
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
    let labels: Vec<_> = schematic.labels.iter().collect();
    let marks: Vec<_> = schematic.no_connects.iter().collect();
    let sketches: Vec<_> = schematic.sketches.iter().collect();
    let mut text = sexpr::document_start("schematic");
    sexpr::write_lines(&symbols, |&(id, symbol)| symbol_node(id, symbol), &mut text);
    sexpr::write_lines(&wires, |&(id, wire)| wire_node(id, wire), &mut text);
    sexpr::write_lines(&labels, |&(id, label)| label_node(id, label), &mut text);
    sexpr::write_lines(&marks, |&(id, mark)| mark_node(id, mark), &mut text);
    sexpr::write_lines(
        &sketches,
        |&(id, sketch)| sketch_node(id, sketch),
        &mut text,
    );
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
    if let Some(footprint) = &symbol.footprint {
        parts.extend([Node::atom(":footprint"), Node::string(footprint)]);
    }
    parts.extend(Node::point(":at", symbol.at));
    parts.extend([Node::atom(":turn"), Node::angle(symbol.turn)]);
    if symbol.flip {
        parts.extend([Node::atom(":flip"), Node::atom("yes")]);
    }
    Node::list("symbol", parts)
}

fn label_kind(word: &Node) -> Result<LabelKind, sexpr::ParseError> {
    let text = word.as_atom()?;
    (LABEL_KINDS.iter())
        .find(|(_, name)| *name == text)
        .map(|(kind, _)| *kind)
        .ok_or_else(|| word.error("`:kind` is one of signal, power, ground"))
}

fn label_node<'a>(id: &Uuid, label: &'a Label) -> Node<'a> {
    let mut parts = vec![Node::string(id.to_string())];
    parts.extend([Node::atom(":name"), Node::string(&label.name)]);
    let word = (LABEL_KINDS.iter()).find(|(kind, _)| *kind == label.kind);
    if let Some((_, word)) = word.filter(|_| label.kind != LabelKind::Signal) {
        parts.extend([Node::atom(":kind"), Node::atom(*word)]);
    }
    parts.extend(Node::point(":at", label.at));
    Node::list("label", parts)
}

fn mark_node(id: &Uuid, mark: &NoConnect) -> Node<'static> {
    let mut parts = vec![Node::string(id.to_string())];
    parts.extend(Node::point(":at", mark.at));
    Node::list("nc", parts)
}

fn sketch_node<'a>(id: &Uuid, sketch: &'a Sketch) -> Node<'a> {
    let mut parts = vec![Node::string(id.to_string())];
    parts.extend(plain_ink_parts(&sketch.ink));
    Node::list("drawing", parts)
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
