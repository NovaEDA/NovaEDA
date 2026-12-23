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
//! The types here hold exactly what the file says, so that saving a library
//! does not copy shared parts into every symbol. To get a symbol with what it
//! takes over from its groups filled in, use [`SymbolLibrary::resolve`].
//!
//! [`parse_sym`] reads a file and [`save_sym`] writes one. See
//! [`sexpr`] for the text rules.

use std::collections::HashSet;
use std::path::Path;

use crate::parser::sexpr::{
    self, FileError, Form, Keyword, Node, ParseError, check_written, keywords, set_once,
};
use crate::utils::fs::write_replacing;
use crate::utils::path::{check_stored_path, is_url};
use crate::utils::units::Point;

keywords! {
    /// The electrical type of a pin, written like `:passive`.
    PinKind {
        /// Resistors, capacitors and other parts with no signal direction.
        Passive => ":passive",
        /// A signal input.
        Input => ":input",
        /// A signal output.
        Output => ":output",
        /// Input and output.
        Bidirectional => ":bidirectional",
        /// Takes power, such as `VCC` on a chip.
        PowerIn => ":power-in",
        /// Supplies power, such as a regulator output.
        PowerOut => ":power-out",
        /// An output that can only pull low.
        OpenDrain => ":open-drain",
        /// An output that can be switched off.
        TriState => ":tri-state",
        /// Not connected inside the part.
        Unconnected => ":unconnected",
    }
}

keywords! {
    /// The direction from the end of a pin towards the body of the symbol.
    Direction {
        /// Towards smaller `y`.
        Up => "up",
        /// Towards larger `y`.
        Down => "down",
        /// Towards smaller `x`.
        Left => "left",
        /// Towards larger `x`.
        Right => "right",
    }
}

keywords! {
    /// What a link leads to.
    LinkKind {
        /// The data sheet of the part.
        Datasheet => ":datasheet",
        /// Any other document.
        Note => ":note",
    }
}

/// The contents of one `.nva_sym` file.
#[derive(Debug, Clone, PartialEq)]
pub struct SymbolLibrary {
    /// Name of the library, the first part of a symbol's full name.
    pub name: String,
    /// Groups and symbols, in file order.
    pub entries: Vec<Entry>,
}

/// A group or a symbol. Their names are unique among their siblings.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    /// A folder of related symbols.
    Group(Group),
    /// A part that can be placed on a schematic.
    Symbol(SymbolInfo),
}

/// A group, with what its members share.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Group {
    /// The group's name and the properties and shapes it passes on.
    pub info: SymbolInfo,
    /// Groups and symbols inside this group.
    pub entries: Vec<Entry>,
}

/// The name, properties and shapes of a symbol or group.
///
/// Everything except the name may be left out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SymbolInfo {
    /// Name, not empty and without `/`.
    pub name: String,
    /// Start of reference designators, such as `R`.
    pub prefix: Option<String>,
    /// Short description.
    pub about: Option<String>,
    /// Name of the footprint to use on a board.
    pub footprint: Option<String>,
    /// Words to search by.
    pub tags: Vec<String>,
    /// Data sheets and notes.
    pub links: Vec<Link>,
    /// What to order.
    pub order: Option<Order>,
    /// Properties the user defines, with unique names.
    pub fields: Vec<Field>,
    /// The drawing and the pins, in drawing order.
    pub shapes: Vec<Shape>,
}

/// A link to a document.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// What the link leads to.
    pub kind: LinkKind,
    /// An `http` or `https` address, or a path with `/`, relative to the
    /// folder of the library.
    pub target: String,
    /// What the document is.
    pub about: Option<String>,
}

/// The maker's order number.
#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    /// Manufacturer.
    pub maker: String,
    /// Order or part code.
    pub code: String,
}

/// A property the user defines, such as a tolerance.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// Name of the property.
    pub name: String,
    /// Its value, as text.
    pub value: String,
}

/// One part of the drawing of a symbol.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// A rectangle between two corners.
    Box {
        /// One corner.
        from: Point,
        /// The opposite corner.
        to: Point,
    },
    /// A straight line.
    Stroke {
        /// Start of the line.
        from: Point,
        /// End of the line.
        to: Point,
    },
    /// A connection point.
    Pin(Pin),
}

/// A pin of a symbol.
#[derive(Debug, Clone, PartialEq)]
pub struct Pin {
    /// Matches the number of a footprint land, such as `1` or `A1`. It is
    /// unique among the pins of one symbol or group.
    pub number: String,
    /// Electrical type.
    pub kind: PinKind,
    /// Signal name, such as `A` or `VCC`.
    pub name: Option<String>,
    /// The end where a wire connects.
    pub at: Point,
    /// Length in nanometers, not negative.
    pub length: i64,
    /// Direction from `at` towards the body.
    pub toward: Direction,
}

impl SymbolLibrary {
    /// Returns the symbol at `path` as it is to be used, with what it takes
    /// over from its groups filled in. The library itself is not changed.
    ///
    /// `path` is the names of the groups and of the symbol, joined by `/`,
    /// such as `Resistor/0603`. The name of the library is not part of it.
    /// Returns `None` if no symbol has this path; a group is not a symbol.
    ///
    /// | Part | Rule |
    /// |---|---|
    /// | `shapes` | The symbol's own. If it has none, those of the nearest group that has some |
    /// | `prefix`, `footprint` | The nearest one |
    /// | `tags` | All of them, outermost group first, each word once |
    /// | `links` | All of them, the symbol's own first, then outwards, each link once |
    /// | `fields` | All of them; for the same name the nearer value wins |
    /// | `name`, `about`, `order` | The symbol's own only |
    ///
    /// A description or an order code belongs to one thing, so a group's
    /// `about` and `order` are not handed down.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_parser::parser::sym_parser::parse_sym_str;
    ///
    /// let library = parse_sym_str(
    ///     r#"(symbols "mine" (format 1)
    ///          (group "Resistor" :prefix "R" (symbol "0603")))"#,
    /// )?;
    /// let symbol = library.resolve("Resistor/0603").unwrap();
    /// assert_eq!(symbol.prefix.as_deref(), Some("R"));
    /// # Ok::<(), nova_parser::parser::sexpr::FileError>(())
    /// ```
    pub fn resolve(&self, path: &str) -> Option<SymbolInfo> {
        let mut entries = &self.entries;
        let mut groups = Vec::new();
        let mut names = path.split('/').peekable();
        while let Some(name) = names.next() {
            let is_last = names.peek().is_none();
            match entries.iter().find(|entry| entry.info().name == name)? {
                Entry::Symbol(symbol) if is_last => return Some(inherit(&groups, symbol)),
                Entry::Group(group) if !is_last => {
                    groups.push(&group.info);
                    entries = &group.entries;
                }
                _ => return None,
            }
        }
        None
    }

    /// Returns every symbol with its path, in file order, resolved as by
    /// [`SymbolLibrary::resolve`]. Use it to list or search a library.
    pub fn resolve_all(&self) -> Vec<(String, SymbolInfo)> {
        let mut all = Vec::new();
        collect(&self.entries, "", &mut Vec::new(), &mut all);
        all
    }

    /// Calls `visit` for every symbol, in file order, with the names leading to
    /// it and the footprint [`SymbolLibrary::resolve`] would give it. Unlike
    /// [`SymbolLibrary::resolve_all`], nothing is copied.
    pub(crate) fn for_each_footprint<'a>(
        &'a self,
        visit: &mut impl FnMut(&[&'a str], Option<&'a str>),
    ) {
        walk_footprints(&self.entries, None, &mut Vec::new(), visit);
    }
}

impl Entry {
    /// The name and properties of the group or symbol itself.
    fn info(&self) -> &SymbolInfo {
        match self {
            Entry::Group(group) => &group.info,
            Entry::Symbol(info) => info,
        }
    }
}

/// The work of [`SymbolLibrary::for_each_footprint`] below `entries`, which
/// take over `footprint` from the groups named by `path`.
fn walk_footprints<'a>(
    entries: &'a [Entry],
    footprint: Option<&'a str>,
    path: &mut Vec<&'a str>,
    visit: &mut impl FnMut(&[&'a str], Option<&'a str>),
) {
    for entry in entries {
        let info = entry.info();
        let footprint = info.footprint.as_deref().or(footprint);
        path.push(&info.name);
        match entry {
            Entry::Symbol(_) => visit(path, footprint),
            Entry::Group(group) => walk_footprints(&group.entries, footprint, path, visit),
        }
        path.pop();
    }
}

/// Adds the symbols below `entries` to `all`. `path` ends with `/` unless it
/// is empty, and `groups` are the groups it names.
fn collect<'a>(
    entries: &'a [Entry],
    path: &str,
    groups: &mut Vec<&'a SymbolInfo>,
    all: &mut Vec<(String, SymbolInfo)>,
) {
    for entry in entries {
        let name = &entry.info().name;
        match entry {
            Entry::Symbol(symbol) => all.push((format!("{path}{name}"), inherit(groups, symbol))),
            Entry::Group(group) => {
                groups.push(&group.info);
                collect(&group.entries, &format!("{path}{name}/"), groups, all);
                groups.pop();
            }
        }
    }
}

/// Fills in what `symbol` takes over from `groups`, given outermost first.
fn inherit(groups: &[&SymbolInfo], symbol: &SymbolInfo) -> SymbolInfo {
    let outermost_first = || groups.iter().copied().chain([symbol]);
    let nearest_first = || [symbol].into_iter().chain(groups.iter().rev().copied());

    let mut tags: Vec<String> = Vec::new();
    for tag in outermost_first().flat_map(|info| &info.tags) {
        if !tags.contains(tag) {
            tags.push(tag.clone());
        }
    }
    let mut links: Vec<Link> = Vec::new();
    for link in nearest_first().flat_map(|info| &info.links) {
        if !links.contains(link) {
            links.push(link.clone());
        }
    }
    // A field keeps the place where its name first appears.
    let mut fields: Vec<Field> = Vec::new();
    for field in outermost_first().flat_map(|info| &info.fields) {
        match fields.iter_mut().find(|known| known.name == field.name) {
            Some(known) => known.value.clone_from(&field.value),
            None => fields.push(field.clone()),
        }
    }

    SymbolInfo {
        name: symbol.name.clone(),
        prefix: nearest_first().find_map(|info| info.prefix.clone()),
        about: symbol.about.clone(),
        footprint: nearest_first().find_map(|info| info.footprint.clone()),
        tags,
        links,
        order: symbol.order.clone(),
        fields,
        shapes: nearest_first()
            .find(|info| !info.shapes.is_empty())
            .map(|info| info.shapes.clone())
            .unwrap_or_default(),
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
/// Within a symbol or group the order is: tags, links, order, fields, shapes,
/// and then the members of a group.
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
    for node in form.finish()? {
        let mut item = Form::new(node)?;
        match item.name() {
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
            "box" => info.shapes.push(Shape::Box {
                from: item.point(":from")?,
                to: item.point(":to")?,
            }),
            "stroke" => info.shapes.push(Shape::Stroke {
                from: item.point(":from")?,
                to: item.point(":to")?,
            }),
            "pin" => {
                let pin = pin(&mut item)?;
                if !pins.insert(pin.number.clone()) {
                    return Err(node.error(format!("pin {} is given twice", pin.number)));
                }
                info.shapes.push(Shape::Pin(pin));
            }
            other => return Err(node.error(format!("unknown entry `{other}`"))),
        }
        item.end()?;
    }
    info.tags = tags.unwrap_or_default();
    Ok(Group { info, entries })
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
    for field in &info.fields {
        let parts = [Node::string(&field.name), Node::string(&field.value)];
        items.push(Node::list("field", parts));
    }
    items.extend(info.shapes.iter().map(shape_node));
    items.extend(entries.iter().map(entry_node));
    Node::list(word, items)
}

fn shape_node(shape: &Shape) -> Node<'_> {
    let line = |word: &'static str, from, to| {
        let ends = [Node::point(":from", from), Node::point(":to", to)];
        Node::list(word, ends.into_iter().flatten())
    };
    match shape {
        Shape::Box { from, to } => line("box", *from, *to),
        Shape::Stroke { from, to } => line("stroke", *from, *to),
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
