//! Lists of the parts of a design: what to buy, and where to put it.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};

use crate::reference::natural_cmp;
use crate::{
    FOOTPRINT, Fields, Id, Libraries, MAKER, Order, PART_NUMBER, PlacedSymbol, Point, Project,
    QUANTITY, REFERENCES, SYMBOL, Side, VALUE, is_field_name, whole,
};

/// What is known about the parts of a design, by the design itself and by its
/// libraries.
#[derive(Debug)]
pub struct PartBook<'p> {
    libraries: &'p Libraries,
    /// What was looked up already.
    known: HashMap<String, Option<Known>>,
}

/// What a library says about all parts that are shown by a symbol of it.
#[derive(Debug, Clone, Default)]
struct Known {
    footprint: Option<String>,
    fields: Fields,
}

impl<'p> PartBook<'p> {
    /// Gets ready to say something about parts.
    pub fn new(libraries: &'p Libraries) -> Self {
        PartBook {
            libraries,
            known: HashMap::new(),
        }
    }

    fn known(&mut self, symbol: &PlacedSymbol) -> Option<&Known> {
        let lib = symbol.lib.as_deref()?;
        if !self.known.contains_key(lib) {
            let found = self.libraries.symbol(lib).map(|found| {
                let fields = found.fields.into_iter();
                let mut fields: Fields = fields.map(|own| (own.name, own.value)).collect();
                if let Some(Order { maker, code }) = found.order {
                    fields.extend([(MAKER.to_string(), maker), (PART_NUMBER.to_string(), code)]);
                }
                fields.retain(|name, text| is_field_name(name) && !text.is_empty());
                Known {
                    footprint: found.footprint,
                    fields,
                }
            });
            self.known.insert(lib.to_string(), found);
        }
        self.known.get(lib)?.as_ref()
    }

    /// The footprint of a part: its own one, or that of its library symbol.
    pub fn footprint(&mut self, symbol: &PlacedSymbol) -> Option<String> {
        let own = symbol.footprint.clone();
        own.or_else(|| self.known(symbol)?.footprint.clone())
    }

    /// What the library says about a part, by name.
    pub fn library_fields(&mut self, symbol: &PlacedSymbol) -> Fields {
        self.known(symbol)
            .map_or_default(|known| known.fields.clone())
    }

    /// All that is said about a part, by name. What the design says counts more
    /// than what the library says, also if it is that there is nothing to say.
    pub fn fields(&mut self, symbol: &PlacedSymbol) -> Fields {
        let mut fields = self.library_fields(symbol);
        let own = symbol.fields.iter();
        fields.extend(own.map(|(name, text)| (name.clone(), text.clone())));
        fields.retain(|_, text| !text.is_empty());
        fields
    }
}

/// PartBook to buy that share a line of the bill of materials.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BomLine {
    /// The references of the symbols, in their natural order.
    pub references: Vec<String>,
    /// What is said about them, by the names of columns. Where the parts are
    /// not the same, all that is said about any of them is there, with commas.
    pub about: Fields,
}

impl BomLine {
    /// What is in a column of this name.
    pub fn cell(&self, column: &str) -> Cow<'_, str> {
        match column {
            REFERENCES => self.references.join(" ").into(),
            QUANTITY => self.references.len().to_string().into(),
            name => self.about.get(name).map_or("", String::as_str).into(),
        }
    }
}

/// The bill of materials [as the design lays it out](crate::Schematic::bom). For a
/// variant of the design give it [as it is built there](Project::in_variant).
pub fn bom(project: &Project) -> Vec<BomLine> {
    bom_as(project, &project.schematic.bom.group_by)
}

/// The bill of materials with a line for all parts that have the same in all of
/// these columns, in the order of their first references. Symbols of a sheet
/// that is used several times count each time, and those that are left out do
/// not.
pub fn bom_as(project: &Project, group_by: &[String]) -> Vec<BomLine> {
    let whole = whole(&project.schematic);
    let symbols = whole.schematic.symbols.iter();
    let mut symbols: Vec<_> = (symbols.filter(|(_, symbol)| !symbol.build.is_left_out)).collect();
    symbols.sort_by(|(_, a), (_, b)| natural_cmp(&a.reference, &b.reference));

    // What is on the board is what gets assembled.
    let on_board: HashMap<_, _> = (project.board.parts.values())
        .filter_map(|part| Some((part.symbol?, part.footprint.as_ref()?)))
        .collect();
    let mut parts = PartBook::new(&project.libraries);
    let mut lines: Vec<BomLine> = Vec::new();
    let mut line_of = HashMap::new();
    // What a line says already.
    let mut said: HashSet<(usize, String, String)> = HashSet::new();
    for (id, symbol) in symbols {
        let mut about = parts.fields(symbol);
        let footprint = on_board.get(id).copied().cloned();
        let footprint = footprint.or_else(|| parts.footprint(symbol));
        let built_in = [
            (VALUE, Some(symbol.value.clone())),
            (FOOTPRINT, footprint),
            (SYMBOL, symbol.lib.clone()),
        ];
        let given = built_in.into_iter().filter_map(|(name, text)| {
            let text = text.filter(|text| !text.is_empty())?;
            Some((name.to_string(), text))
        });
        about.extend(given);
        let is_alone = group_by.is_empty() || group_by.iter().any(|name| name == REFERENCES);
        let own = is_alone.then_some(*id);
        let common = group_by.iter().map(|name| about.get(name).cloned());
        let key = (own, common.collect::<Vec<_>>());
        let index = *line_of.entry(key).or_insert_with(|| {
            lines.push(BomLine::default());
            lines.len() - 1
        });
        let line = &mut lines[index];
        line.references.push(symbol.reference.clone());
        for (name, text) in about {
            if !said.insert((index, name.clone(), text.clone())) {
                continue;
            }
            let all = line.about.entry(name).or_default();
            if !all.is_empty() {
                all.push_str(", ");
            }
            all.push_str(&text);
        }
    }
    lines
}

/// Where a part is on the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Position {
    /// Its reference, such as `R1`.
    pub reference: String,
    /// The value of its symbol, or nothing.
    pub value: String,
    /// Its footprint, or nothing.
    pub footprint: String,
    /// Where it is, with `y` growing upward, as in the files for a factory.
    pub at: Point,
    /// The turn in millidegrees, counter-clockwise as seen from the front.
    pub turn: u32,
    /// The side it is on.
    pub side: Side,
}

/// The parts of the board that nothing is put on, as their symbols are left
/// out.
pub fn left_out_parts(project: &Project) -> BTreeSet<Id> {
    let (symbols, blocks) = (&project.schematic.symbols, &project.schematic.blocks);
    let mut builds = (symbols.values().map(|symbol| &symbol.build))
        .chain(blocks.values().map(|block| &block.build));
    if !builds.any(|build| build.is_left_out) {
        return BTreeSet::new();
    }
    let whole = whole(&project.schematic);
    let is_left_out = |id: Id| {
        let symbol = whole.schematic.symbols.get(&id);
        symbol.is_some_and(|symbol| symbol.build.is_left_out)
    };
    let parts = project.board.parts.iter();
    parts
        .filter(|(_, part)| part.symbol.is_some_and(is_left_out))
        .map(|(id, _)| *id)
        .collect()
}

/// Where the parts of the board are, in the natural order of their references.
/// Those that are left out are not there.
pub fn positions(project: &Project) -> Vec<Position> {
    let left_out = left_out_parts(project);
    let parts = project.board.parts.iter();
    let parts = parts.filter(|(id, _)| !left_out.contains(id));
    let mut parts: Vec<_> = parts.map(|(_, part)| part).collect();
    parts.sort_by(|a, b| natural_cmp(&a.reference, &b.reference));
    let whole = whole(&project.schematic);
    let value = |part: &crate::Part| {
        let symbol = part.symbol.and_then(|id| whole.schematic.symbols.get(&id));
        symbol.map_or(String::new(), |symbol| symbol.value.clone())
    };
    let positions = parts.into_iter().map(|part| Position {
        reference: part.reference.clone(),
        value: value(part),
        footprint: part.footprint.clone().unwrap_or_default(),
        at: Point {
            x: part.at.x,
            y: part.at.y.saturating_neg(),
        },
        turn: part.turn,
        side: part.side,
    });
    positions.collect()
}
