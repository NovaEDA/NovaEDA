//! Lists of the parts of a design: what to buy, and where to put it.

use std::collections::{BTreeSet, HashMap};

use crate::reference::natural_cmp;
use crate::{Id, Point, Project, Side, whole};

/// A part to buy, with all symbols that need it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BomLine {
    /// The references of the symbols, in their natural order.
    pub references: Vec<String>,
    /// The value, such as `10k`.
    pub value: String,
    /// The footprint, or nothing.
    pub footprint: String,
    /// The library symbol, or nothing.
    pub symbol: String,
    /// Who makes it, or nothing.
    pub maker: String,
    /// Under what it is ordered there, or nothing.
    pub code: String,
}

/// The bill of materials: one line for each part to buy, in the order of their
/// first references. Symbols of a sheet that is used several times count each
/// time, and those that are left out do not. For a variant of the design give
/// it [as it is built there](Project::in_variant).
pub fn bom(project: &Project) -> Vec<BomLine> {
    let whole = whole(&project.schematic);
    let symbols = whole.schematic.symbols.iter();
    let mut symbols: Vec<_> = (symbols.filter(|(_, symbol)| !symbol.build.is_left_out)).collect();
    symbols.sort_by(|(_, a), (_, b)| natural_cmp(&a.reference, &b.reference));

    // What is on the board is what gets assembled.
    let on_board: HashMap<_, _> = (project.board.parts.values())
        .filter_map(|part| Some((part.symbol?, part.footprint.as_ref()?)))
        .collect();
    let mut lines: Vec<BomLine> = Vec::new();
    let mut line_of = HashMap::new();
    for (id, symbol) in symbols {
        let lib = symbol.lib.as_deref();
        let found = lib.and_then(|lib| project.libraries.symbol(lib));
        let footprint = (on_board.get(id).copied().cloned())
            .or_else(|| symbol.footprint.clone())
            .or_else(|| found.as_ref()?.footprint.clone());
        let order = found.and_then(|found| found.order);
        let (maker, code) = order.map_or_else(Default::default, |order| (order.maker, order.code));
        let line = BomLine {
            references: Vec::new(),
            value: symbol.value.clone(),
            footprint: footprint.unwrap_or_default(),
            symbol: symbol.lib.clone().unwrap_or_default(),
            maker,
            code,
        };
        let key = [
            &line.value,
            &line.footprint,
            &line.symbol,
            &line.maker,
            &line.code,
        ]
        .map(String::clone);
        let index = *line_of.entry(key).or_insert_with(|| {
            lines.push(line);
            lines.len() - 1
        });
        lines[index].references.push(symbol.reference.clone());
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
