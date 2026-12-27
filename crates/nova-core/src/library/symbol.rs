//! Symbols: the drawings and properties of parts, in nested groups.
//!
//! The types hold exactly what a library says, so that saving one does not copy
//! shared parts into every symbol. To get a symbol with what it takes over from
//! its groups filled in, use [`SymbolLibrary::resolve`].

use crate::Spice;
use crate::geometry::{Contour, Text, arc_points};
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
    /// What it is in a simulation.
    pub spice: Spice,
    /// Properties the user defines, with unique names.
    pub fields: Vec<Field>,
    /// The drawing and the pins, in drawing order. Of a part with units it is
    /// what all of them show, and the pins here belong to the first one.
    pub shapes: Vec<Shape>,
    /// The units of a part that is drawn in pieces, such as the gates of a
    /// logic chip. Each can be placed by itself. A part in one piece has none.
    pub units: Vec<SymbolUnit>,
}

/// A piece of a part that is placed by itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SymbolUnit {
    /// The name, such as `A`. It is not empty and no other unit has it.
    pub name: String,
    /// The drawing and the pins of this unit alone.
    pub shapes: Vec<Shape>,
}

/// Why a symbol cannot be put into a library.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlaceError {
    /// A name is empty or has a `/`.
    #[error("{0:?} cannot be a name: it must not be empty or contain `/`")]
    BadName(String),
    /// Where a group is needed there is a symbol.
    #[error("{0:?} is a symbol, not a group")]
    IsSymbol(String),
    /// Where the symbol is to go there is a group.
    #[error("{0:?} is a group, not a symbol")]
    IsGroup(String),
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
    /// A part of a circle.
    Arc {
        /// One end.
        from: Point,
        /// A point between the ends.
        over: Point,
        /// The other end.
        to: Point,
    },
    /// A circle.
    Circle {
        /// The middle.
        at: Point,
        /// The distance to the edge, more than zero.
        radius: i64,
        /// Whether the inside is filled.
        filled: bool,
    },
    /// A closed line.
    Polygon {
        /// The line.
        contour: Contour,
        /// Whether the inside is filled.
        filled: bool,
    },
    /// A text that is the same for every part.
    Text(Text),
    /// A connection point.
    Pin(Pin),
}

impl Shape {
    /// The pin, if it is one.
    pub fn pin(&self) -> Option<&Pin> {
        match self {
            Shape::Pin(pin) => Some(pin),
            _ => None,
        }
    }

    /// The shape with every point moved. A pin keeps its direction, and a text
    /// its turn.
    pub fn map(&self, point: impl Fn(Point) -> Point) -> Self {
        let mut shape = self.clone();
        match &mut shape {
            Shape::Box { from, to } | Shape::Stroke { from, to } => {
                *from = point(*from);
                *to = point(*to);
            }
            Shape::Arc { from, over, to } => {
                *from = point(*from);
                *over = point(*over);
                *to = point(*to);
            }
            Shape::Circle { at, .. } => *at = point(*at),
            Shape::Polygon { contour, .. } => *contour = contour.map(point),
            Shape::Text(text) => text.at = point(text.at),
            Shape::Pin(pin) => pin.at = point(pin.at),
        }
        shape
    }

    /// Points that everything of the shape is between. Of a pin and a text it
    /// is only where they are.
    pub fn reach(&self) -> Vec<Point> {
        match self {
            Shape::Box { from, to } | Shape::Stroke { from, to } => vec![*from, *to],
            Shape::Arc { from, over, to } => arc_points(*from, *over, *to),
            Shape::Circle { at, radius, .. } => [-radius, *radius]
                .map(|by| Point {
                    x: at.x.saturating_add(by),
                    y: at.y.saturating_add(by),
                })
                .to_vec(),
            Shape::Polygon { contour, .. } => contour.points(),
            Shape::Text(text) => vec![text.at],
            Shape::Pin(pin) => vec![pin.at],
        }
    }
}

/// A pin of a symbol.
#[derive(Debug, Clone, PartialEq)]
pub struct Pin {
    /// Matches the number of a footprint land, such as `1` or `A1`. It is
    /// unique among the pins of one symbol or group, over all of its units.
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
    /// | `shapes`, `units` | The symbol's own. If it has neither, both of the nearest group that has some |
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
        let (groups, symbol) = self.find(path)?;
        Some(inherit(&groups, symbol))
    }

    /// Returns the symbol at `path` as the library says it, without what it
    /// takes over from its groups. `path` is as for
    /// [`SymbolLibrary::resolve`].
    pub fn get(&self, path: &str) -> Option<&SymbolInfo> {
        self.find(path).map(|(_, symbol)| symbol)
    }

    /// What a symbol in the group named by the path `group` takes over: a
    /// symbol without a name. Groups that are not there add nothing, and an
    /// empty path means outside of all groups.
    pub fn inherited(&self, group: &str) -> SymbolInfo {
        let mut entries = &self.entries;
        let mut groups = Vec::new();
        for name in group.split('/') {
            let Some(Entry::Group(group)) =
                (entries.iter()).find(|entry| entry.info().name == name)
            else {
                break;
            };
            groups.push(&group.info);
            entries = &group.entries;
        }
        inherit(&groups, &SymbolInfo::default())
    }

    /// Puts a symbol into the group named by the path `group`, in the place of
    /// the one of its name or else after the others. Groups that are not there
    /// are made, and an empty path means outside of all groups.
    ///
    /// # Errors
    ///
    /// Returns [`PlaceError`], and changes nothing, if a name cannot be used
    /// or the path is taken by something else.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{SymbolInfo, SymbolLibrary};
    ///
    /// let mut library = SymbolLibrary { name: "mine".into(), entries: Vec::new() };
    /// let symbol = SymbolInfo { name: "LDR".into(), ..SymbolInfo::default() };
    /// library.put("Sensor/Light", symbol)?;
    /// assert!(library.get("Sensor/Light/LDR").is_some());
    /// # Ok::<(), nova_core::PlaceError>(())
    /// ```
    pub fn put(&mut self, group: &str, symbol: SymbolInfo) -> Result<(), PlaceError> {
        let groups: Vec<&str> = match group {
            "" => Vec::new(),
            path => path.split('/').collect(),
        };
        // Everything is checked first, so that no group is made in vain.
        let names = groups.iter().copied().chain([symbol.name.as_str()]);
        if let Some(bad) = { names }.find(|name| name.is_empty() || name.contains('/')) {
            return Err(PlaceError::BadName(bad.to_string()));
        }
        let mut entries = Some(&self.entries);
        for name in &groups {
            let found = entries.and_then(|all| all.iter().find(|entry| entry.info().name == *name));
            entries = match found {
                Some(Entry::Group(group)) => Some(&group.entries),
                Some(Entry::Symbol(_)) => return Err(PlaceError::IsSymbol(name.to_string())),
                None => None,
            };
        }
        let is_group =
            |entry: &Entry| matches!(entry, Entry::Group(group) if group.info.name == symbol.name);
        if entries.is_some_and(|entries| entries.iter().any(is_group)) {
            return Err(PlaceError::IsGroup(symbol.name));
        }

        let mut entries = &mut self.entries;
        for name in groups {
            let at = (entries.iter()).position(|entry| entry.info().name == name);
            let at = at.unwrap_or_else(|| {
                let info = SymbolInfo {
                    name: name.to_string(),
                    ..SymbolInfo::default()
                };
                entries.push(Entry::Group(Group {
                    info,
                    entries: Vec::new(),
                }));
                entries.len() - 1
            });
            let Entry::Group(group) = &mut entries[at] else {
                return Err(PlaceError::IsSymbol(name.to_string()));
            };
            entries = &mut group.entries;
        }
        match (entries.iter_mut()).find(|entry| entry.info().name == symbol.name) {
            Some(entry) => *entry = Entry::Symbol(symbol),
            None => entries.push(Entry::Symbol(symbol)),
        }
        Ok(())
    }

    /// The symbol at `path` with the groups it is in, outermost first.
    fn find(&self, path: &str) -> Option<(Vec<&SymbolInfo>, &SymbolInfo)> {
        let mut entries = &self.entries;
        let mut groups = Vec::new();
        let mut names = path.split('/').peekable();
        while let Some(name) = names.next() {
            let is_last = names.peek().is_none();
            match entries.iter().find(|entry| entry.info().name == name)? {
                Entry::Symbol(symbol) if is_last => return Some((groups, symbol)),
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

impl SymbolInfo {
    /// The symbol with what it takes over from a group filled in, by the rules
    /// of [`SymbolLibrary::resolve`]. `group` is as from
    /// [`SymbolLibrary::inherited`].
    pub fn taking_over(&self, group: &SymbolInfo) -> SymbolInfo {
        inherit(&[group], self)
    }

    /// Whether it has a drawing of its own, in one piece or in units.
    pub fn is_drawn(&self) -> bool {
        !(self.shapes.is_empty() && self.units.is_empty())
    }

    /// All pins of the part.
    pub fn pins(&self) -> impl Iterator<Item = &Pin> {
        self.pins_by_unit().map(|(_, pin)| pin)
    }

    /// All pins of the part, each with the name of the unit that shows it, if
    /// it has units.
    pub fn pins_by_unit(&self) -> impl Iterator<Item = (Option<&str>, &Pin)> {
        let first = self.unit_name(None);
        let shared = self.shapes.iter().map(move |shape| (first, shape));
        let own = self.units.iter().flat_map(|unit| {
            let name = Some(unit.name.as_str());
            unit.shapes.iter().map(move |shape| (name, shape))
        });
        (shared.chain(own)).filter_map(|(unit, shape)| Some((unit, shape.pin()?)))
    }

    /// The name of the unit that is called so, or with `None` that of the first
    /// one. Returns `None` if there is no such unit, and for a part in one
    /// piece.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{SymbolInfo, SymbolUnit};
    ///
    /// let unit = |name: &str| SymbolUnit { name: name.into(), shapes: Vec::new() };
    /// let gates = SymbolInfo { units: vec![unit("A"), unit("B")], ..SymbolInfo::default() };
    /// assert_eq!(gates.unit_name(None), Some("A"));
    /// assert_eq!(gates.unit_name(Some("B")), Some("B"));
    /// assert_eq!(gates.unit_name(Some("C")), None);
    /// ```
    pub fn unit_name(&self, unit: Option<&str>) -> Option<&str> {
        let mut units = self.units.iter().map(|unit| unit.name.as_str());
        units.find(|name| unit.is_none_or(|unit| unit == *name))
    }

    /// Whether something that is placed as this unit shows a piece of the part.
    /// `None` is the first one, or the whole of a part in one piece.
    pub fn has_unit(&self, unit: Option<&str>) -> bool {
        unit.is_none() || self.unit_name(unit).is_some()
    }

    /// What is drawn of a unit, or with `None` of the first one or of a part in
    /// one piece. Nothing if there is no such unit.
    pub fn shapes_of(&self, unit: Option<&str>) -> impl Iterator<Item = &Shape> {
        let name = self.unit_name(unit);
        let is_first = name == self.unit_name(None);
        let shared = self.has_unit(unit).then_some(&self.shapes);
        let shared = shared.into_iter().flatten();
        let own = self.units.iter().find(|unit| Some(&*unit.name) == name);
        let own = own.into_iter().flat_map(|unit| &unit.shapes);
        (shared.filter(move |shape| is_first || shape.pin().is_none())).chain(own)
    }

    /// The pins of a unit in drawing order, as [`SymbolInfo::shapes_of`].
    pub fn pins_of(&self, unit: Option<&str>) -> impl Iterator<Item = &Pin> {
        self.shapes_of(unit).filter_map(Shape::pin)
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

    let drawn = nearest_first().find(|info| info.is_drawn());
    SymbolInfo {
        name: symbol.name.clone(),
        prefix: nearest_first().find_map(|info| info.prefix.clone()),
        about: symbol.about.clone(),
        footprint: nearest_first().find_map(|info| info.footprint.clone()),
        tags,
        links,
        order: symbol.order.clone(),
        spice: nearest_first().fold(Spice::default(), |spice, info| spice.or(&info.spice)),
        fields,
        shapes: drawn.map_or_default(|info| info.shapes.clone()),
        units: drawn.map_or_default(|info| info.units.clone()),
    }
}
