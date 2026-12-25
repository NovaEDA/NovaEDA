//! The parts of a board with what is bought for them, for the formats that
//! have all of a board in one.

use std::collections::{BTreeSet, HashMap};

use nova_core::reference::natural_cmp;
use nova_core::{Footprint, Id, Land, LandKind, Part, Project, SymbolInfo, whole};

/// A part of the board.
#[derive(Debug, Clone)]
pub(super) struct Placed<'p> {
    /// What it is known by.
    pub id: Id,
    /// The part.
    pub part: &'p Part,
    /// Its footprint, if a library has it.
    pub footprint: Option<&'p Footprint>,
    /// What is bought for it, by its place in [`Assembly::items`].
    pub item: usize,
    /// Whether it is put on the board.
    pub is_fitted: bool,
}

/// What is bought for some parts.
#[derive(Debug, Clone)]
pub(super) struct Item {
    /// What is said about it, without what is not known.
    pub about: Vec<(&'static str, String)>,
    /// The parts that it is for, by their place in [`Assembly::placed`].
    pub parts: Vec<usize>,
    /// How many of them are put on the board.
    pub count: usize,
}

/// All parts of a board in the natural order of their references, and what is
/// bought for them in the order in which it is needed first.
#[derive(Debug, Clone)]
pub(super) struct Assembly<'p> {
    pub placed: Vec<Placed<'p>>,
    pub items: Vec<Item>,
}

impl<'p> Assembly<'p> {
    /// Finds what is bought for the parts of a board, with their footprints.
    pub fn new(project: &'p Project, footprints: &super::Parts<'p>) -> Self {
        let whole = whole(&project.schematic);
        let mut parts: Vec<(&Id, &Part)> = project.board.parts.iter().collect();
        parts.sort_by(|(_, a), (_, b)| natural_cmp(&a.reference, &b.reference));

        let mut symbols: HashMap<String, Option<SymbolInfo>> = HashMap::new();
        let mut known: HashMap<[String; 5], usize> = HashMap::new();
        let mut assembly = Assembly {
            placed: Vec::new(),
            items: Vec::new(),
        };
        for (id, part) in parts {
            let symbol = part.symbol.and_then(|id| whole.schematic.symbols.get(&id));
            let lib = symbol.and_then(|symbol| symbol.lib.clone());
            let order = lib.as_ref().and_then(|lib| {
                let found =
                    (symbols.entry(lib.clone())).or_insert_with(|| project.libraries.symbol(lib));
                found.as_ref()?.order.clone()
            });
            let (maker, code) =
                order.map_or_else(Default::default, |order| (order.maker, order.code));
            let about = [
                symbol.map_or(String::new(), |symbol| symbol.value.clone()),
                part.footprint.clone().unwrap_or_default(),
                lib.unwrap_or_default(),
                maker,
                code,
            ];
            let is_fitted = !symbol.is_some_and(|symbol| symbol.build.is_left_out);
            let item = *known.entry(about.clone()).or_insert_with(|| {
                let names = [
                    "Value",
                    "Footprint",
                    "Symbol",
                    "Manufacturer",
                    "Part number",
                ];
                let about = names.into_iter().zip(about);
                assembly.items.push(Item {
                    about: about.filter(|(_, text)| !text.is_empty()).collect(),
                    parts: Vec::new(),
                    count: 0,
                });
                assembly.items.len() - 1
            });
            assembly.items[item].parts.push(assembly.placed.len());
            assembly.items[item].count += usize::from(is_fitted);
            let footprint = footprints.get(id).and_then(|(_, footprint)| *footprint);
            assembly.placed.push(Placed {
                id: *id,
                part,
                footprint,
                item,
                is_fitted,
            });
        }
        assembly
    }

    /// The footprints of all parts, each once.
    pub fn footprints(&self) -> Vec<&'p Footprint> {
        let mut seen = BTreeSet::new();
        let all = self.placed.iter().filter_map(|placed| placed.footprint);
        all.filter(|footprint| seen.insert(&footprint.name))
            .collect()
    }
}

impl Item {
    /// What is said about it under a name, or nothing.
    pub fn get(&self, name: &str) -> &str {
        let found = self.about.iter().find(|(own, _)| *own == name);
        found.map_or("", |(_, text)| text)
    }

    /// What it can be called: under what it is ordered, or what it is.
    pub fn name(&self) -> String {
        let code = self.get("Part number");
        if !code.is_empty() {
            return code.to_string();
        }
        let parts = [self.get("Value"), self.get("Footprint")];
        let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        parts.join("_")
    }
}

/// How a part is held on the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mount {
    /// On its surface.
    Surface,
    /// With pins through it.
    Through,
    /// Not with solder.
    Other,
}

impl Mount {
    /// Whether a footprint has pins, and of which kind.
    pub fn of(footprint: Option<&Footprint>) -> Self {
        let lands = footprint.map_or(&[][..], |footprint| &footprint.lands);
        if lands.is_empty() {
            Mount::Other
        } else if lands.iter().any(|land| land.kind == LandKind::Thru) {
            Mount::Through
        } else {
            Mount::Surface
        }
    }
}

/// The first land of each number that a footprint has.
pub(super) fn pins(footprint: &Footprint) -> Vec<&Land> {
    let mut seen = BTreeSet::new();
    let lands = footprint.lands.iter();
    lands
        .filter(|land| !land.number.is_empty() && seen.insert(&land.number))
        .collect()
}

/// Names of which each is there only once.
#[derive(Debug, Clone, Default)]
pub(super) struct Names {
    /// The names, each with the last number that was put behind it.
    given: HashMap<String, usize>,
}

impl Names {
    /// Gives a name, with a number behind it if it is there already.
    pub fn give(&mut self, wanted: &str) -> String {
        let mut name = wanted.to_string();
        let mut count = self.given.get(wanted).copied().unwrap_or(0);
        while self.given.contains_key(&name) {
            count += 1;
            name = format!("{wanted}_{count}");
        }
        self.given.insert(wanted.to_string(), count.max(1));
        self.given.entry(name.clone()).or_insert(1);
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_name_is_given_twice() {
        let mut names = Names::default();
        let given = ["A", "A_2", "A", "A", "B", "A_2"].map(|name| names.give(name));
        assert_eq!(given, ["A", "A_2", "A_3", "A_4", "B", "A_2_2"]);
    }
}
