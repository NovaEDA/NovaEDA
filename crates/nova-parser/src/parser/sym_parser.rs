//! Reading and saving `.nva_sym` symbol libraries.
//!
//! A library holds symbols, sorted into groups that can be nested:
//!
//! ```text
//! (symbols "basic"
//!   (format 1)
//!   (group "Resistor" :prefix "R"
//!     (box :from -1.016mm -2.54mm :to 1.016mm 2.54mm)
//!     (pin 1 :passive :at 0mm -3.81mm :len 1.27mm :toward down)
//!     (symbol "0603" :footprint "R_0603")))
//! ```
//!
//! A part that is drawn in several pieces, such as the gates of a chip, has a
//! `(unit "A" …)` with a drawing and pins for each. What is beside the units is
//! shown by all of them, and pins there belong to the first one. A number is
//! used by one pin of the whole part.
//!
//! What a symbol is in a simulation can be said too, as in
//! `(spice :model "1N4148" :pins "2" "1")`.
//!
//! The types here hold exactly what the file says, so that saving a library
//! does not copy shared parts into every symbol. To get a symbol with what it
//! takes over from its groups filled in, use [`SymbolLibrary::resolve`].
//!
//! [`parse_sym`] reads a file and [`save_sym`] writes one. See
//! [`sexpr`] for the text rules.

use std::collections::HashSet;
use std::path::Path;

use crate::parser::figures::{
    arc_parts, circle_parts, contour, ends, filled, filled_polygon_parts, positive, text,
    text_parts,
};
use crate::parser::sexpr::{
    self, FileError, Form, Keyword, Node, ParseError, check_written, keywords, set_once,
};
use crate::parser::spice::{read_spice, spice_node};
use crate::utils::fs::write_replacing;
use crate::utils::path::{check_stored_path, is_url};

pub use nova_core::{
    Direction, Entry, Field, Group, Link, LinkKind, Order, Pin, PinKind, Shape, SymbolInfo,
    SymbolLibrary, SymbolUnit,
};

keywords! {
    PinKind {
        Passive => ":passive",
        Input => ":input",
        Output => ":output",
        Bidirectional => ":bidirectional",
        PowerIn => ":power-in",
        PowerOut => ":power-out",
        OpenDrain => ":open-drain",
        TriState => ":tri-state",
        Unconnected => ":unconnected",
    }
}

keywords! {
    Direction {
        Up => "up",
        Down => "down",
        Left => "left",
        Right => "right",
    }
}

keywords! {
    LinkKind {
        Datasheet => ":datasheet",
        Note => ":note",
    }
}

/// Reads a symbol library file.
///
/// # Errors
///
/// Returns [`FileError::Io`] if the file cannot be read, and otherwise the
/// errors of [`parse_sym_str`].
pub fn parse_sym(path: impl AsRef<Path>) -> Result<SymbolLibrary, FileError> {
    parse_sym_str(&std::fs::read_to_string(path)?)
}

/// Reads a symbol library from text.
///
/// # Errors
///
/// - [`FileError::UnsupportedVersion`] if `(format …)` is not 1.
/// - [`FileError::Parse`], with line and column, for broken text, unknown or
///   repeated entries, repeated names or pin numbers, and link paths that are
///   not relative.
///
/// # Examples
///
/// ```
/// use nova_parser::parser::sym_parser::{Entry, parse_sym_str};
///
/// let library = parse_sym_str(r#"(symbols "mine" (format 1) (symbol "LED"))"#)?;
/// assert!(matches!(&library.entries[0], Entry::Symbol(s) if s.name == "LED"));
/// # Ok::<(), nova_parser::parser::sexpr::FileError>(())
/// ```
pub fn parse_sym_str(text: &str) -> Result<SymbolLibrary, FileError> {
    let root = sexpr::parse(text)?;
    let (mut form, lists) = sexpr::open_file(&root, "symbols")?;
    let name = form.value("a library name")?.as_string()?;
    form.end()?;

    let mut names = HashSet::new();
    let entries = lists
        .into_iter()
        .map(|list| entry(list, &mut names))
        .collect::<Result<_, _>>()?;
    Ok(SymbolLibrary { name, entries })
}

/// Writes a library as `.nva_sym` text, in the fixed order and layout.
///
/// Within a symbol or group the order is: tags, links, order, simulation,
/// fields, shapes, units, and then the members of a group.
///
/// # Errors
///
/// Returns [`FileError::Invalid`] if the text could not be read back as the
/// same library, for example because of an absolute link path.
pub fn serialize_sym(library: &SymbolLibrary) -> Result<String, FileError> {
    check_written(sym_text(library), library, parse_sym_str)
}

/// The text of a library, without checking that it reads back. Only for a
/// caller that checks the file the text goes into.
pub(crate) fn sym_text(library: &SymbolLibrary) -> String {
    let mut items = vec![
        Node::string(&library.name),
        Node::list("format", [Node::atom(sexpr::FORMAT.to_string())]),
    ];
    items.extend(library.entries.iter().map(entry_node));
    sexpr::write(&Node::list("symbols", items))
}

/// Saves a library, replacing the file in one step.
///
/// # Errors
///
/// Returns the errors of [`serialize_sym`], and [`FileError::Io`] if writing
/// fails. The old file is then kept.
pub fn save_sym(path: impl AsRef<Path>, library: &SymbolLibrary) -> Result<(), FileError> {
    let text = serialize_sym(library)?;
    write_replacing(path.as_ref(), &text)?;
    Ok(())
}

/// Reads a `group` or `symbol` list. `names` are those of its siblings.
fn entry(node: &Node, names: &mut HashSet<String>) -> Result<Entry, ParseError> {
    let form = Form::new(node)?;
    let is_group = match form.name() {
        "group" => true,
        "symbol" => false,
        other => return Err(node.error(format!("unknown entry `{other}`"))),
    };
    let group = definition(form, is_group)?;
    let name = &group.info.name;
    if !names.insert(name.clone()) {
        return Err(node.error(format!("the name \"{name}\" is used twice here")));
    }
    Ok(if is_group {
        Entry::Group(group)
    } else {
        Entry::Symbol(group.info)
    })
}

/// Reads the contents of a group or symbol. A symbol has no members.
fn definition(mut form: Form, is_group: bool) -> Result<Group, ParseError> {
    let name_node = form.value("a name")?;
    let mut info = SymbolInfo {
        name: name_node.as_string()?,
        ..SymbolInfo::default()
    };
    if info.name.is_empty() || info.name.contains('/') {
        return Err(name_node.error("a name must not be empty or contain `/`"));
    }
    info.prefix = form.optional_string(":prefix")?;
    info.about = form.optional_string(":about")?;
    info.footprint = form.optional_string(":footprint")?;

    let mut entries = Vec::new();
    let mut names = HashSet::new();
    let mut pins = HashSet::new();
    let mut fields = HashSet::new();
    let mut tags = None;
    let mut spice = None;
    for node in form.finish()? {
        let mut item = Form::new(node)?;
        match item.name() {
            "spice" => {
                set_once(&mut spice, read_spice(node, item)?, node)?;
                continue;
            }
            "group" | "symbol" if is_group => {
                entries.push(entry(node, &mut names)?);
                continue;
            }
            "tags" => {
                let words = item.rest().iter().map(Node::as_string);
                set_once(&mut tags, words.collect::<Result<_, _>>()?, node)?;
            }
            "link" => info.links.push(link(&mut item)?),
            "order" => {
                let order = Order {
                    maker: item.required_string(":maker")?,
                    code: item.required_string(":code")?,
                };
                set_once(&mut info.order, order, node)?;
            }
            "field" => {
                let field = Field {
                    name: item.value("a name")?.as_string()?,
                    value: item.value("a value")?.as_string()?,
                };
                if !fields.insert(field.name.clone()) {
                    return Err(node.error(format!("field \"{}\" is given twice", field.name)));
                }
                info.fields.push(field);
            }
            "unit" => {
                let unit = unit(item, &mut pins)?;
                if info.units.iter().any(|known| known.name == unit.name) {
                    return Err(node.error(format!("unit {:?} is given twice", unit.name)));
                }
                info.units.push(unit);
                continue;
            }
            _ => {
                info.shapes.push(shape(node, item, &mut pins)?);
                continue;
            }
        }
        item.end()?;
    }
    info.tags = tags.unwrap_or_default();
    info.spice = spice.unwrap_or_default();
    Ok(Group { info, entries })
}

/// Reads a piece of a part. `pins` are the numbers that the part has already.
fn unit(mut form: Form, pins: &mut HashSet<String>) -> Result<SymbolUnit, ParseError> {
    let name_node = form.value("a name")?;
    let name = name_node.as_string()?;
    if name.is_empty() {
        return Err(name_node.error("the name of a unit must not be empty"));
    }
    let nodes = form.finish()?.iter();
    let shapes = nodes.map(|node| shape(node, Form::new(node)?, pins));
    let shapes = shapes.collect::<Result<_, _>>()?;
    Ok(SymbolUnit { name, shapes })
}

/// Reads one thing of a drawing. `pins` are the numbers that are used already.
fn shape(node: &Node, mut item: Form, pins: &mut HashSet<String>) -> Result<Shape, ParseError> {
    let shape = match item.name() {
        "box" => Shape::Box {
            from: item.point(":from")?,
            to: item.point(":to")?,
        },
        "stroke" => Shape::Stroke {
            from: item.point(":from")?,
            to: item.point(":to")?,
        },
        "arc" => Shape::Arc {
            from: item.point(":from")?,
            over: item.point(":over")?,
            to: item.point(":to")?,
        },
        "circle" => Shape::Circle {
            at: item.point(":at")?,
            radius: positive(&mut item, ":radius")?,
            filled: filled(&mut item)?,
        },
        "polygon" => Shape::Polygon {
            contour: contour(&mut item)?,
            filled: filled(&mut item)?,
        },
        "text" => {
            let says = item.value("a text")?.as_string()?;
            Shape::Text(text(&mut item, says)?)
        }
        "pin" => {
            let pin = pin(&mut item)?;
            if !pins.insert(pin.number.clone()) {
                return Err(node.error(format!("pin {} is given twice", pin.number)));
            }
            Shape::Pin(pin)
        }
        other => return Err(node.error(format!("unknown entry `{other}`"))),
    };
    item.end()?;
    Ok(shape)
}

fn link(item: &mut Form) -> Result<Link, ParseError> {
    for &kind in LinkKind::ALL {
        let Some([target]) = item.optional(kind.as_str())? else {
            continue;
        };
        let text = target.as_string()?;
        if !is_url(&text) {
            check_stored_path(&text).map_err(|message| target.error(message))?;
        }
        return Ok(Link {
            kind,
            target: text,
            about: item.optional_string(":about")?,
        });
    }
    Err(item.error("`link` needs `:datasheet` or `:note`"))
}

fn pin(item: &mut Form) -> Result<Pin, ParseError> {
    let number = item.value("a number")?.as_atom()?.to_string();
    let kind = item.flag()?;
    let name = item.optional_string(":name")?;
    let at = item.point(":at")?;

    let [length_node] = item.required(":len")?;
    let length = length_node.as_length()?;
    if length < 0 {
        return Err(length_node.error("a pin length must not be negative"));
    }

    let toward = item.word(":toward")?;

    Ok(Pin {
        number,
        kind,
        name,
        at,
        length,
        toward,
    })
}

fn entry_node(entry: &Entry) -> Node<'_> {
    match entry {
        Entry::Group(group) => definition_node("group", &group.info, &group.entries),
        Entry::Symbol(info) => definition_node("symbol", info, &[]),
    }
}

fn definition_node<'a>(word: &'a str, info: &'a SymbolInfo, entries: &'a [Entry]) -> Node<'a> {
    let mut items = vec![Node::string(&info.name)];
    for (label, value) in [
        (":prefix", &info.prefix),
        (":about", &info.about),
        (":footprint", &info.footprint),
    ] {
        if let Some(value) = value {
            items.extend([Node::atom(label), Node::string(value)]);
        }
    }

    if !info.tags.is_empty() {
        items.push(Node::list("tags", info.tags.iter().map(Node::string)));
    }
    for link in &info.links {
        let mut parts = vec![Node::atom(link.kind.as_str()), Node::string(&link.target)];
        if let Some(about) = &link.about {
            parts.extend([Node::atom(":about"), Node::string(about)]);
        }
        items.push(Node::list("link", parts));
    }
    if let Some(order) = &info.order {
        items.push(Node::list(
            "order",
            [
                Node::atom(":maker"),
                Node::string(&order.maker),
                Node::atom(":code"),
                Node::string(&order.code),
            ],
        ));
    }
    items.extend(spice_node(&info.spice));
    for field in &info.fields {
        let parts = [Node::string(&field.name), Node::string(&field.value)];
        items.push(Node::list("field", parts));
    }
    items.extend(info.shapes.iter().map(shape_node));
    items.extend(info.units.iter().map(|unit| {
        let name = Node::string(&unit.name);
        let shapes = unit.shapes.iter().map(shape_node);
        Node::list("unit", [name].into_iter().chain(shapes))
    }));
    items.extend(entries.iter().map(entry_node));
    Node::list(word, items)
}

fn shape_node(shape: &Shape) -> Node<'_> {
    match shape {
        Shape::Box { from, to } => Node::list("box", ends(*from, *to)),
        Shape::Stroke { from, to } => Node::list("stroke", ends(*from, *to)),
        Shape::Arc { from, over, to } => Node::list("arc", arc_parts(*from, *over, *to)),
        Shape::Circle { at, radius, filled } => {
            Node::list("circle", circle_parts(*at, *radius, *filled))
        }
        Shape::Polygon { contour, filled } => {
            Node::list("polygon", filled_polygon_parts(contour, *filled))
        }
        Shape::Text(text) => {
            let mut parts = vec![Node::string(&text.text)];
            parts.extend(text_parts(text));
            Node::list("text", parts)
        }
        Shape::Pin(pin) => {
            let mut parts = vec![Node::atom(&pin.number), Node::atom(pin.kind.as_str())];
            if let Some(name) = &pin.name {
                parts.extend([Node::atom(":name"), Node::string(name)]);
            }
            parts.extend(Node::point(":at", pin.at));
            parts.extend([
                Node::atom(":len"),
                Node::length(pin.length),
                Node::atom(":toward"),
                Node::atom(pin.toward.as_str()),
            ]);
            Node::list("pin", parts)
        }
    }
}
