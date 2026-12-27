//! Reading and saving `.nva_sch` files, each of which is one sheet of a
//! schematic.
//!
//! ```text
//! (schematic
//!   (format 1)
//!   (name "Power")
//!   (symbol "1111…" :lib "R_0603/Resistor/0603" :ref "R1" :value "330" :at 25.4mm 25.4mm :turn 0deg)
//!   (unit "2222…" :symbol "aaaa…" :unit "B" :at 50.8mm 25.4mm :turn 0deg)
//!   (wire "3333…" :from 25.4mm 29.21mm :to 25.4mm 36.83mm)
//!   (label "4444…" :name "VCC" :kind power :at 25.4mm 21.59mm)
//!   (nc "5555…" :at 25.4mm 44.45mm)
//!   (bus "7777…" :from 50.8mm 25.4mm :to 50.8mm 50.8mm)
//!   (block "8888…" :name "Left" :sheet "sheets/Channel.nva_sch" :at 63.5mm 25.4mm :size 25.4mm 25.4mm
//!     (pin "D[0..7]" :at 63.5mm 30.48mm)
//!     (ref "R7" "9999…"))
//!   (drawing "6666…" :text "Status light" :at 12.7mm 12.7mm :size 2mm))
//! ```
//!
//! The name is that of the sheet and can be left out. So can the paper that it is
//! drawn on, `(paper :at 0mm 0mm :size 297mm 210mm)`, with its top left corner. A symbol may also have
//! `:footprint "…"` and, if it is mirrored, `:flip yes`. The kind of a label is
//! `signal`, `global`, `port`, `power` or `ground`; `signal` is left out.
//!
//! Of a part that is drawn in several units, the symbol is the first one, or
//! what it says as `:unit "…"`. Each further `unit` names its symbol by the ID,
//! also if that is on another sheet, and says which one it is.
//!
//! A `bus` stands for several nets, which a label on it names. A `block` shows
//! another sheet of the project, given by its file; the name can be left out.
//! Its pins lead to the ports of that sheet. A `ref` is the reference that a
//! symbol has when it is reached through the block, with the IDs of the blocks
//! inside that lead there and of the symbol.
//!
//! What is not put on the board has `:fit no`. In a symbol or a block, a
//! `variant` says what is different in one of the variants of the design, which
//! the project file lists: `(variant "Lite" :fit no)`, and for a symbol also
//! `:value "…"` and `:lib "…"`.
//!
//! What else is known about a part is in a `field` of its symbol, with a name
//! and a text: `(field "Manufacturer" "Acme")`. It counts more than what the
//! library says under that name. A variant can have fields as well.
//!
//! What a symbol is in a simulation can be said in it, as in
//! `(spice :model "1N4148" :pins "2" "1")` or `(spice :as none)`.
//!
//! Pins of a symbol that have changed places are in a `swap`: with
//! `(swap "1" "2")` each is where the library has the other. In a longer one
//! every pin is where the one before it is in the library, and the first where
//! the last one is.
//!
//! A drawing is a text or a figure for the reader. It is written as on a board,
//! but its `:width` can be left out, for a line like the others.
//!
//! A `group` has a name and says what on the sheet goes together, as in
//! `(group "…" "Power" :of "…" "…")`.
//!
//! The first sheet also says how bad it is in the design to be against an
//! electrical rule, `(level "net-name-conflict" off)`, and what is fine as it is:
//! an `exception` with its `:rule`, the objects it is `:about`, what the check
//! `:says` and a `:note`. If this is in another sheet, it is moved to the first
//! one when the design is saved.
//!
//! Every object has a UUID, which stays the same when the object is moved or
//! renamed. A file is saved with the symbols first, then the further units, the
//! wires, the buses, the labels, the no-connect marks, the blocks, the drawings,
//! the groups and the exceptions, each in ID order, so that editing one object changes one
//! line.
//!
//! [`parse_sch`] reads a file and [`save_sch`] writes one. Which files belong
//! to a design is in its project file, see [`project`]. See [`sexpr`] for the
//! text rules.
//!
//! [`project`]: crate::parser::project

use std::collections::HashSet;
use std::path::Path;

use nova_core::{Bundle, Exception, Frame, Point, Swaps, is_field_name};
use uuid::Uuid;

use crate::parser::figures::{plain_ink, plain_ink_parts};
use crate::parser::remarks;
use crate::parser::sexpr::{self, FileError, Form, Node, ParseError, check_written, set_once};
use crate::parser::spice::{read_spice, spice_node};
use crate::utils::fs::write_replacing;

pub use nova_core::{
    Block, BlockPin, Build, FIRST_SHEET, Fields, Label, LabelKind, NoConnect, PlacedSymbol,
    PlacedUnit, Schematic, Sheet, Size, Sketch, Variation, Wire,
};

/// The words for the kinds of labels.
const LABEL_KINDS: [(LabelKind, &str); 5] = [
    (LabelKind::Signal, "signal"),
    (LabelKind::Global, "global"),
    (LabelKind::Port, "port"),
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

/// Reads a schematic from text. All of it is on the first sheet.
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
    let mut is_named = false;
    for node in lists {
        let mut item = Form::new(node)?;
        let name = item.name();
        if name == "name" {
            if std::mem::replace(&mut is_named, true) {
                return Err(node.error("`name` is there twice").into());
            }
            let value = item.value("the name of the sheet")?;
            let text = value.as_string()?;
            if text.is_empty() {
                return Err(value.error("the name of a sheet must not be empty").into());
            }
            for sheet in &mut schematic.sheets {
                sheet.name.clone_from(&text);
            }
            item.end()?;
            continue;
        }
        if name == "paper" {
            let frame = read_paper(&mut item)?;
            item.end()?;
            for sheet in &mut schematic.sheets {
                if sheet.frame.replace(frame).is_some() {
                    return Err(node.error("`paper` is there twice").into());
                }
            }
            continue;
        }
        if name == "level" {
            remarks::read_level(&mut item, &mut schematic.levels)?;
            item.end()?;
            continue;
        }
        let is_known = matches!(
            name,
            "symbol"
                | "unit"
                | "wire"
                | "bus"
                | "label"
                | "nc"
                | "block"
                | "drawing"
                | "group"
                | "exception"
        );
        if !is_known {
            return Err(node.error(format!("unknown entry `{name}`")).into());
        }
        let id_node = item.value("an ID")?;
        let id = id_node.as_id()?;
        if !used.insert(id) {
            return Err(id_node.error(format!("the ID {id} is used twice")).into());
        }
        let sheet = FIRST_SHEET;
        match name {
            "symbol" => {
                schematic.symbols.insert(id, read_symbol(item)?);
            }
            "unit" => {
                schematic.units.insert(id, read_unit(item)?);
            }
            "block" => {
                schematic.blocks.insert(id, read_block(item)?);
            }
            "wire" => {
                schematic.wires.insert(id, read_line(item)?);
            }
            "bus" => {
                schematic.buses.insert(id, read_line(item)?);
            }
            "label" => {
                schematic.labels.insert(id, read_label(item)?);
            }
            "group" => {
                let group = remarks::read_group(&mut item)?;
                item.end()?;
                schematic.groups.insert(id, group);
            }
            "exception" => {
                let exception = remarks::read_exception(&mut item)?;
                item.end()?;
                schematic.exceptions.insert(id, exception);
            }
            "nc" => {
                let at = item.point(":at")?;
                item.end()?;
                schematic.no_connects.insert(id, NoConnect { sheet, at });
            }
            _ => {
                let ink = plain_ink(&mut item)?;
                item.end()?;
                schematic.sketches.insert(id, Sketch { sheet, ink });
            }
        }
    }
    Ok(schematic)
}

/// Reads the paper that a sheet is drawn on.
fn read_paper(item: &mut Form) -> Result<Frame, ParseError> {
    let at = item.point(":at")?;
    let [width, height] = item.required(":size")?;
    let size = Size {
        width: width.as_length()?,
        height: height.as_length()?,
    };
    // A kilometer, which is far beyond any drawing.
    let is_near = |length: i64| length.unsigned_abs() <= 1_000_000_000_000;
    if !Frame::is_possible(size) {
        return Err(item.error("the sides of a paper are between 50mm and 5000mm"));
    }
    if !is_near(at.x) || !is_near(at.y) {
        return Err(item.error("the paper is too far away"));
    }
    Ok(Frame { at, size })
}

/// Reads how something is turned and whether it is mirrored.
fn read_turn(item: &mut Form) -> Result<(u32, bool), ParseError> {
    let [turn] = item.required(":turn")?;
    let flip = match item.optional::<1>(":flip")? {
        Some([word]) if word.as_atom()? == "yes" => true,
        Some([word]) => return Err(word.error("`:flip` is only ever `yes`")),
        None => false,
    };
    Ok((turn.as_angle()?, flip))
}

/// Reads the name of a unit.
fn unit_name(node: &Node) -> Result<String, ParseError> {
    match node.as_string()? {
        name if name.is_empty() => Err(node.error("the name of a unit must not be empty")),
        name => Ok(name),
    }
}

/// Reads a further unit after its ID.
fn read_unit(mut item: Form) -> Result<PlacedUnit, ParseError> {
    let [symbol] = item.required(":symbol")?;
    let [unit] = item.required(":unit")?;
    let at = item.point(":at")?;
    let (turn, flip) = read_turn(&mut item)?;
    item.end()?;
    Ok(PlacedUnit {
        sheet: FIRST_SHEET,
        symbol: symbol.as_id()?,
        unit: unit_name(unit)?,
        at,
        turn,
        flip,
    })
}

fn read_symbol(mut item: Form) -> Result<PlacedSymbol, ParseError> {
    let lib = item.optional_string(":lib")?;
    let unit = item.optional::<1>(":unit")?;
    let unit = unit.map(|[unit]| unit_name(unit)).transpose()?;
    let reference = item.required_string(":ref")?;
    let value = item.required_string(":value")?;
    let footprint = item.optional_string(":footprint")?;
    let at = item.point(":at")?;
    let (turn, flip) = read_turn(&mut item)?;
    let is_left_out = left_out(&mut item)?;
    let mut spice = None;
    let mut swaps = Swaps::default();
    let mut variants = Vec::new();
    let mut fields = Fields::new();
    for node in item.finish()? {
        let item = Form::new(node)?;
        match item.name() {
            "field" => read_field(&mut fields, item, node)?,
            "spice" => set_once(&mut spice, read_spice(node, item)?, node)?,
            "swap" => read_swap(&mut swaps, item, node)?,
            _ => variants.push(node),
        }
    }
    Ok(PlacedSymbol {
        sheet: FIRST_SHEET,
        lib,
        unit,
        reference,
        value,
        footprint,
        fields,
        at,
        turn,
        flip,
        build: read_build(is_left_out, variants, true)?,
        spice: spice.unwrap_or_default(),
        swaps,
    })
}

/// Reads pins that have changed places among each other.
fn read_swap(swaps: &mut Swaps, mut item: Form, node: &Node) -> Result<(), ParseError> {
    let row: Result<Vec<String>, _> = item.rest().iter().map(Node::as_string).collect();
    let row = row?;
    item.end()?;
    match swaps.add_row(row) {
        true => Ok(()),
        false => Err(node.error("`swap` has two pins or more, each of them once in a symbol")),
    }
}

/// Reads something that is known about a part.
fn read_field(fields: &mut Fields, mut item: Form, node: &Node) -> Result<(), ParseError> {
    let name_node = item.value("the name of the field")?;
    let name = name_node.as_string()?;
    let text = item.value("the text of the field")?.as_string()?;
    item.end()?;
    if !is_field_name(&name) {
        return Err(name_node.error(format!("a field cannot be called {name:?}")));
    }
    match fields.insert(name, text) {
        Some(_) => Err(node.error("this field is there twice")),
        None => Ok(()),
    }
}

/// Reads a wire or a bus.
fn read_line(mut item: Form) -> Result<Wire, ParseError> {
    let wire = Wire {
        sheet: FIRST_SHEET,
        from: item.point(":from")?,
        to: item.point(":to")?,
    };
    item.end()?;
    Ok(wire)
}

fn read_label(mut item: Form) -> Result<Label, ParseError> {
    let [name] = item.required(":name")?;
    let text = name.as_string()?;
    if text.is_empty() {
        return Err(name.error("the name of a label must not be empty"));
    }
    let kind = match item.optional::<1>(":kind")? {
        Some([word]) => label_kind(word)?,
        None => LabelKind::Signal,
    };
    let at = item.point(":at")?;
    item.end()?;
    Ok(Label {
        sheet: FIRST_SHEET,
        name: text,
        kind,
        at,
    })
}

/// Reads `:fit no`, if it is there.
fn left_out(item: &mut Form) -> Result<bool, ParseError> {
    match item.optional::<1>(":fit")? {
        Some([word]) if word.as_atom()? == "no" => Ok(true),
        Some([word]) => Err(word.error("`:fit` is only ever `no` here")),
        None => Ok(false),
    }
}

/// Reads what is different in variants. Only a part can have another value or
/// be another one.
fn read_build<'a>(
    is_left_out: bool,
    variants: impl IntoIterator<Item = &'a Node<'a>>,
    is_part: bool,
) -> Result<Build, ParseError> {
    let mut build = Build {
        is_left_out,
        ..Build::default()
    };
    for node in variants {
        let mut item = Form::new(node)?;
        if item.name() != "variant" {
            return Err(node.error(format!("unknown entry `{}`", item.name())));
        }
        let name_node = item.value("the name of the variant")?;
        let name = name_node.as_string()?;
        if name.is_empty() {
            return Err(name_node.error("the name of a variant must not be empty"));
        }
        let is_fitted = match item.optional::<1>(":fit")? {
            Some([word]) => match word.as_atom()? {
                "yes" => Some(true),
                "no" => Some(false),
                _ => return Err(word.error("`:fit` is `yes` or `no`")),
            },
            None => None,
        };
        let mut variation = Variation {
            is_fitted,
            ..Variation::default()
        };
        if is_part {
            variation.value = item.optional_string(":value")?;
            variation.lib = item.optional_string(":lib")?;
        }
        for node in item.finish()? {
            let item = Form::new(node)?;
            match item.name() {
                "field" if is_part => read_field(&mut variation.fields, item, node)?,
                name => return Err(node.error(format!("unknown entry `{name}`"))),
            }
        }
        if variation.is_empty() {
            return Err(node.error("nothing is different in the variant"));
        }
        if build.variants.insert(name, variation).is_some() {
            return Err(name_node.error("this variant is there twice"));
        }
    }
    Ok(build)
}

/// Writes what [`left_out`] reads.
fn left_out_parts(build: &Build) -> Vec<Node<'static>> {
    match build.is_left_out {
        true => vec![Node::atom(":fit"), Node::atom("no")],
        false => Vec::new(),
    }
}

/// Writes what [`read_build`] reads.
fn variant_nodes(build: &Build) -> impl Iterator<Item = Node<'_>> {
    build.variants.iter().map(|(name, variation)| {
        let mut parts = vec![Node::string(name)];
        if let Some(is_fitted) = variation.is_fitted {
            let word = if is_fitted { "yes" } else { "no" };
            parts.extend([Node::atom(":fit"), Node::atom(word)]);
        }
        for (label, text) in [(":value", &variation.value), (":lib", &variation.lib)] {
            if let Some(text) = text {
                parts.extend([Node::atom(label), Node::string(text)]);
            }
        }
        parts.extend(field_nodes(&variation.fields));
        Node::list("variant", parts)
    })
}

/// Writes what [`read_field`] reads.
fn field_nodes(fields: &Fields) -> impl Iterator<Item = Node<'_>> {
    let fields = fields.iter();
    fields.map(|(name, text)| Node::list("field", [Node::string(name), Node::string(text)]))
}

/// Reads a block after its ID.
fn read_block(mut item: Form) -> Result<Block, ParseError> {
    let not_empty = |node: &Node, what: &str| match node.as_string()? {
        text if text.is_empty() => Err(node.error(format!("{what} must not be empty"))),
        text => Ok(text),
    };
    let [file] = item.required(":sheet")?;
    let [width, height] = item.required(":size")?;
    let mut block = Block {
        sheet: FIRST_SHEET,
        file: not_empty(file, "the file of a sheet")?,
        name: item.optional_string(":name")?.unwrap_or_default(),
        at: item.point(":at")?,
        size: Size {
            width: width.as_positive_length()?,
            height: height.as_positive_length()?,
        },
        pins: Vec::new(),
        references: Default::default(),
        build: Default::default(),
    };
    let is_left_out = left_out(&mut item)?;
    let mut variants = Vec::new();
    for node in item.finish()? {
        let mut item = Form::new(node)?;
        match item.name() {
            "variant" => {
                variants.push(node);
                continue;
            }
            "pin" => {
                let name = not_empty(item.value("a name")?, "the name of a pin")?;
                let at = item.point(":at")?;
                block.pins.push(BlockPin { name, at });
            }
            "ref" => {
                let reference = item.value("a reference")?.as_string()?;
                let path = item.rest().iter().map(Node::as_id);
                let path = path.collect::<Result<Vec<_>, _>>()?;
                if path.is_empty() {
                    return Err(node.error("a reference needs the ID of its symbol"));
                }
                if block.references.insert(path, reference).is_some() {
                    return Err(node.error("this symbol is there twice"));
                }
            }
            name => return Err(node.error(format!("unknown entry `{name}` in a block"))),
        }
        item.end()?;
    }
    block.build = read_build(is_left_out, variants, false)?;
    Ok(block)
}

/// Writes a schematic of one sheet as `.nva_sch` text.
///
/// # Errors
///
/// Returns [`FileError::Invalid`] if the text could not be read back as the
/// same schematic, for example if a wire and a symbol share an ID, or if it
/// has several sheets.
pub fn serialize_sch(schematic: &Schematic) -> Result<String, FileError> {
    let [sheet] = &schematic.sheets[..] else {
        return Err(FileError::Invalid("a file holds one sheet".into()));
    };
    let symbols: Vec<_> = schematic.symbols.iter().collect();
    let units: Vec<_> = schematic.units.iter().collect();
    let wires: Vec<_> = schematic.wires.iter().collect();
    let buses: Vec<_> = schematic.buses.iter().collect();
    let labels: Vec<_> = schematic.labels.iter().collect();
    let blocks: Vec<_> = schematic.blocks.iter().collect();
    let marks: Vec<_> = schematic.no_connects.iter().collect();
    let sketches: Vec<_> = schematic.sketches.iter().collect();
    let groups: Vec<_> = schematic.groups.iter().collect();
    let exceptions: Vec<_> = schematic.exceptions.iter().collect();
    let mut text = sexpr::document_start("schematic");
    if !sheet.name.is_empty() {
        let name = Node::list("name", vec![Node::string(&sheet.name)]);
        sexpr::write_line(&name, &mut text);
    }
    if let Some(frame) = &sheet.frame {
        let mut parts = Node::point(":at", frame.at).to_vec();
        parts.extend([
            Node::atom(":size"),
            Node::length(frame.size.width),
            Node::length(frame.size.height),
        ]);
        sexpr::write_line(&Node::list("paper", parts), &mut text);
    }
    for level in remarks::level_nodes(&schematic.levels) {
        sexpr::write_line(&level, &mut text);
    }
    sexpr::write_lines(&symbols, |&(id, symbol)| symbol_node(id, symbol), &mut text);
    sexpr::write_lines(&units, |&(id, unit)| unit_node(id, unit), &mut text);
    sexpr::write_lines(&wires, |&(id, wire)| wire_node("wire", id, wire), &mut text);
    sexpr::write_lines(&buses, |&(id, bus)| wire_node("bus", id, bus), &mut text);
    sexpr::write_lines(&labels, |&(id, label)| label_node(id, label), &mut text);
    sexpr::write_lines(&marks, |&(id, mark)| mark_node(id, mark), &mut text);
    sexpr::write_lines(&blocks, |&(id, block)| block_node(id, block), &mut text);
    sexpr::write_lines(
        &sketches,
        |&(id, sketch)| sketch_node(id, sketch),
        &mut text,
    );
    sexpr::write_lines(&groups, |&(id, group)| group_node(id, group), &mut text);
    sexpr::write_lines(
        &exceptions,
        |&(id, exception)| exception_node(id, exception),
        &mut text,
    );
    text.push_str(")\n");
    check_written(text, schematic, |text| {
        let mut read = parse_sch_str(text)?;
        // Where the text is kept is not written in it.
        read.sheets[0].file.clone_from(&sheet.file);
        Ok(read)
    })
}

/// Writes one sheet of a schematic as `.nva_sch` text.
///
/// # Errors
///
/// Returns [`FileError::Invalid`] if there is no such sheet, and as
/// [`serialize_sch`] does.
pub fn serialize_sheet(schematic: &Schematic, sheet: Uuid) -> Result<String, FileError> {
    let known = (schematic.sheet(sheet))
        .ok_or_else(|| FileError::Invalid(format!("there is no sheet {sheet}")))?;
    let mut alone = Schematic::default();
    alone.sheets[0].name.clone_from(&known.name);
    alone.add_page(FIRST_SHEET, schematic.page(sheet));
    if sheet == FIRST_SHEET {
        alone.exceptions.clone_from(&schematic.exceptions);
        alone.levels.clone_from(&schematic.levels);
    }
    serialize_sch(&alone)
}

fn symbol_node<'a>(id: &Uuid, symbol: &'a PlacedSymbol) -> Node<'a> {
    let mut parts = vec![Node::string(id.to_string())];
    if let Some(lib) = &symbol.lib {
        parts.extend([Node::atom(":lib"), Node::string(lib)]);
    }
    if let Some(unit) = &symbol.unit {
        parts.extend([Node::atom(":unit"), Node::string(unit)]);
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
    parts.extend(placed_parts(symbol.at, symbol.turn, symbol.flip));
    parts.extend(left_out_parts(&symbol.build));
    parts.extend(field_nodes(&symbol.fields));
    parts.extend(spice_node(&symbol.spice));
    let swaps = symbol.swaps.rows().into_iter();
    parts.extend(swaps.map(|row| {
        let pins = row.into_iter().map(|pin| Node::string(pin.to_string()));
        Node::list("swap", pins.collect::<Vec<_>>())
    }));
    parts.extend(variant_nodes(&symbol.build));
    Node::list("symbol", parts)
}

/// Writes where a drawing is, as [`read_turn`] reads it.
fn placed_parts(at: Point, turn: u32, flip: bool) -> Vec<Node<'static>> {
    let mut parts = Node::point(":at", at).to_vec();
    parts.extend([Node::atom(":turn"), Node::angle(turn)]);
    if flip {
        parts.extend([Node::atom(":flip"), Node::atom("yes")]);
    }
    parts
}

fn unit_node<'a>(id: &Uuid, unit: &'a PlacedUnit) -> Node<'a> {
    let mut parts = vec![
        Node::string(id.to_string()),
        Node::atom(":symbol"),
        Node::string(unit.symbol.to_string()),
        Node::atom(":unit"),
        Node::string(&unit.unit),
    ];
    parts.extend(placed_parts(unit.at, unit.turn, unit.flip));
    Node::list("unit", parts)
}

fn label_kind(word: &Node) -> Result<LabelKind, sexpr::ParseError> {
    let text = word.as_atom()?;
    (LABEL_KINDS.iter())
        .find(|(_, name)| *name == text)
        .map(|(kind, _)| *kind)
        .ok_or_else(|| word.error("`:kind` is one of signal, global, port, power, ground"))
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

fn group_node<'a>(id: &Uuid, group: &'a Bundle) -> Node<'a> {
    let id = Node::string(id.to_string());
    let parts = remarks::group_parts(group);
    Node::list("group", [id].into_iter().chain(parts))
}

fn exception_node<'a>(id: &Uuid, exception: &'a Exception) -> Node<'a> {
    let id = Node::string(id.to_string());
    let parts = remarks::exception_parts(exception);
    Node::list("exception", [id].into_iter().chain(parts))
}

fn block_node<'a>(id: &Uuid, block: &'a Block) -> Node<'a> {
    let mut parts = vec![Node::string(id.to_string())];
    if !block.name.is_empty() {
        parts.extend([Node::atom(":name"), Node::string(&block.name)]);
    }
    parts.extend([Node::atom(":sheet"), Node::string(&block.file)]);
    parts.extend(Node::point(":at", block.at));
    let Size { width, height } = block.size;
    parts.extend([
        Node::atom(":size"),
        Node::length(width),
        Node::length(height),
    ]);
    parts.extend(left_out_parts(&block.build));
    parts.extend(block.pins.iter().map(|pin| {
        let [label, x, y] = Node::point(":at", pin.at);
        Node::list("pin", [Node::string(&pin.name), label, x, y])
    }));
    parts.extend(block.references.iter().map(|(path, reference)| {
        let path = path.iter().map(|id| Node::string(id.to_string()));
        Node::list("ref", [Node::string(reference)].into_iter().chain(path))
    }));
    parts.extend(variant_nodes(&block.build));
    Node::list("block", parts)
}

/// A wire or a bus.
fn wire_node(name: &'static str, id: &Uuid, wire: &Wire) -> Node<'static> {
    let mut parts = vec![Node::string(id.to_string())];
    parts.extend(Node::point(":from", wire.from));
    parts.extend(Node::point(":to", wire.to));
    Node::list(name, parts)
}

/// Saves a schematic of one sheet, replacing the file in one step.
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
