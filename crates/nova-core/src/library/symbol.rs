//! Symbols: the drawings and properties of parts, in nested groups.
//!
//! The types hold exactly what a library says, so that saving one does not copy
//! shared parts into every symbol. To get a symbol with what it takes over from
//! its groups filled in, use [`SymbolLibrary::resolve`].

use crate::units::Point;

/// The electrical type of a pin, written like `:passive`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinKind {
    /// Resistors, capacitors and other parts with no signal direction.
    Passive,
    /// A signal input.
    Input,
    /// A signal output.
    Output,
    /// Input and output.
    Bidirectional,
    /// Takes power, such as `VCC` on a chip.
    PowerIn,
    /// Supplies power, such as a regulator output.
    PowerOut,
    /// An output that can only pull low.
    OpenDrain,
    /// An output that can be switched off.
    TriState,
    /// Not connected inside the part.
    Unconnected,
}

/// The direction from the end of a pin towards the body of the symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Towards smaller `y`.
    Up,
    /// Towards larger `y`.
    Down,
    /// Towards smaller `x`.
    Left,
    /// Towards larger `x`.
    Right,
}

/// What a link leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// The data sheet of the part.
    Datasheet,
    /// Any other document.
    Note,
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
    /// use nova_core::{Entry, Group, SymbolInfo, SymbolLibrary};
    ///
    /// let symbol = SymbolInfo { name: "0603".into(), ..SymbolInfo::default() };
    /// let info = SymbolInfo {
    ///     name: "Resistor".into(),
    ///     prefix: Some("R".into()),
    ///     ..SymbolInfo::default()
    /// };
    /// let group = Group { info, entries: vec![Entry::Symbol(symbol)] };
    /// let library = SymbolLibrary { name: "mine".into(), entries: vec![Entry::Group(group)] };
    ///
    /// let resolved = library.resolve("Resistor/0603").unwrap();
    /// assert_eq!(resolved.prefix.as_deref(), Some("R"));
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
    pub fn for_each_footprint<'a>(&'a self, visit: &mut impl FnMut(&[&'a str], Option<&'a str>)) {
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
