//! Looking for mistakes in a design that is written correctly.
//!
//! The parsers reject text that is not a Nova file. [`check_design`] looks at
//! what a well-formed design says, and [`check_libraries`] at whether parts and
//! their footprints go together. Electrical and manufacturing rules are not
//! checked here; they belong to the schematic and layout editors.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::nets::units_by_symbol;
use crate::reference::natural_cmp;
use crate::units::format_deg;
use crate::whole::{Whole, whole};
use crate::{Footprint, Id, Level, Libraries, PlacedSymbol, Project, Schematic, SymbolInfo};

/// The kinds of mistakes [`check_design`] and [`check_libraries`] find.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindingKind {
    /// Two symbols, or two parts, have the same reference.
    DuplicateReference,
    /// A wire or track ends where it starts.
    ZeroLength,
    /// A track is zero wide or less.
    NonPositiveWidth,
    /// Something is on a layer that the board does not have.
    MissingLayer,
    /// A symbol names a library symbol that no library has.
    MissingLibrarySymbol,
    /// A part, or a symbol of a library, names a footprint that no library
    /// has.
    MissingFootprint,
    /// A part, or a further unit, belongs to a symbol that is not on the
    /// schematic.
    MissingSymbol,
    /// A symbol is placed as a unit that the part does not have.
    UnknownUnit,
    /// Pins that the library symbol does not have are said to have changed
    /// places.
    UnknownPin,
    /// A unit of a part is on the schematic twice.
    UnitPlacedTwice,
    /// A unit of a part is on no sheet.
    UnitNotPlaced,
    /// A symbol has a pin that its footprint has no land for.
    PinWithoutLand,
    /// A footprint has a land that the symbol using it has no pin for.
    LandWithoutPin,
    /// A symbol is turned by an angle other than a multiple of 90 degrees, so
    /// its pins join nothing.
    UnsupportedTurn,
    /// A reference has no number, such as `R?`.
    UnnumberedReference,
    /// Nothing is connected to a pin, and it has no no-connect mark.
    PinNotConnected,
    /// A pin with a no-connect mark is connected.
    NoConnectConnected,
    /// A no-connect mark is not on a pin.
    StrayNoConnect,
    /// A label connects fewer than two pins.
    LabelConnectsNothing,
    /// One net has two names.
    NetNameConflict,
    /// A label that is only for its sheet has the name of one for all sheets.
    LocalAndGlobal,
    /// Outputs of different parts drive one net.
    OutputConflict,
    /// A power input is on a net that nothing supplies.
    PowerNotDriven,
    /// A bus that wires leave has no name.
    BusWithoutName,
    /// A wire that leaves a bus does not have the name of one of its nets.
    OffTheBus,
    /// A name for several nets is on no bus, or one for one net on a bus.
    MisplacedName,
    /// Two names of one bus stand for unlike numbers of nets.
    BusMismatch,
    /// A block shows a sheet that is not there.
    MissingSheet,
    /// A sheet is a part of itself.
    EndlessSheet,
    /// A pin of a block leads to no port of its sheet.
    PinWithoutPort,
    /// A port leads to no pin of a block.
    PortWithoutPin,
    /// Something is different in a variant that the design does not have.
    UnknownVariant,
    /// The pins of a part that a variant uses are not where they have to be.
    VariantPins,
    /// A part that a variant uses does not go on the footprint on the board.
    VariantFootprint,
}

impl FindingKind {
    /// How bad it is, if the design says nothing about it.
    pub fn level(self) -> Level {
        match self {
            FindingKind::LandWithoutPin
            | FindingKind::UnitNotPlaced
            | FindingKind::NoConnectConnected
            | FindingKind::StrayNoConnect
            | FindingKind::LabelConnectsNothing
            | FindingKind::NetNameConflict
            | FindingKind::LocalAndGlobal
            | FindingKind::BusWithoutName => Level::Warning,
            _ => Level::Error,
        }
    }

    /// What it is called in the output for other programs, such as
    /// `missing-layer`.
    pub fn name(self) -> &'static str {
        match self {
            FindingKind::DuplicateReference => "duplicate-reference",
            FindingKind::ZeroLength => "zero-length",
            FindingKind::NonPositiveWidth => "non-positive-width",
            FindingKind::MissingLayer => "missing-layer",
            FindingKind::MissingLibrarySymbol => "missing-library-symbol",
            FindingKind::MissingFootprint => "missing-footprint",
            FindingKind::MissingSymbol => "missing-symbol",
            FindingKind::UnknownUnit => "unknown-unit",
            FindingKind::UnknownPin => "unknown-pin",
            FindingKind::UnitPlacedTwice => "unit-placed-twice",
            FindingKind::UnitNotPlaced => "unit-not-placed",
            FindingKind::PinWithoutLand => "pin-without-land",
            FindingKind::LandWithoutPin => "land-without-pin",
            FindingKind::UnsupportedTurn => "unsupported-turn",
            FindingKind::UnnumberedReference => "unnumbered-reference",
            FindingKind::PinNotConnected => "pin-not-connected",
            FindingKind::NoConnectConnected => "no-connect-connected",
            FindingKind::StrayNoConnect => "stray-no-connect",
            FindingKind::LabelConnectsNothing => "label-connects-nothing",
            FindingKind::NetNameConflict => "net-name-conflict",
            FindingKind::LocalAndGlobal => "local-and-global",
            FindingKind::OutputConflict => "output-conflict",
            FindingKind::PowerNotDriven => "power-not-driven",
            FindingKind::BusWithoutName => "bus-without-name",
            FindingKind::OffTheBus => "off-the-bus",
            FindingKind::MisplacedName => "misplaced-name",
            FindingKind::BusMismatch => "bus-mismatch",
            FindingKind::MissingSheet => "missing-sheet",
            FindingKind::EndlessSheet => "endless-sheet",
            FindingKind::PinWithoutPort => "pin-without-port",
            FindingKind::PortWithoutPin => "port-without-pin",
            FindingKind::UnknownVariant => "unknown-variant",
            FindingKind::VariantPins => "variant-pins",
            FindingKind::VariantFootprint => "variant-footprint",
        }
    }
}

/// One mistake in a design.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The kind of mistake.
    pub kind: FindingKind,
    /// The objects it is about, for an editor to select. Those of the
    /// schematic have the IDs of the [whole design](whole()).
    pub ids: Vec<Id>,
    /// What is wrong, to show to the user.
    pub message: String,
}

/// Finds the mistakes in a design. The order is the same every time: the
/// schematic first, then the board as in [`check_board`].
///
/// A reference that is empty or ends in `?` is not numbered yet and may be used
/// more than once. A symbol that names no library symbol, or a part that names
/// no footprint, is not a mistake.
///
/// # Examples
///
/// ```
/// use nova_core::{Project, check_design};
///
/// assert!(check_design(&Project::default()).is_empty());
/// ```
pub fn check_design(project: &Project) -> Vec<Finding> {
    let whole = whole(&project.schematic);
    let mut findings = Vec::new();
    check_schematic(&whole, &project.libraries, &mut findings);
    keep_one_each(&whole, &mut findings);
    findings.append(&mut check_board(project));
    findings
}

/// Finds the symbols whose pins do not go with the lands of their footprint.
/// The order is the same every time: symbol libraries first, then modules.
///
/// A symbol that names no footprint is not looked at. The findings are about no
/// object, so they have no IDs.
///
/// # Examples
///
/// ```
/// use nova_core::{Libraries, check_libraries};
///
/// assert!(check_libraries(&Libraries::default()).is_empty());
/// ```
pub fn check_libraries(libraries: &Libraries) -> Vec<Finding> {
    let mut findings = Vec::new();
    let files = (libraries.symbols.iter()).map(|library| (&library.name, library, None));
    let modules = (libraries.modules.modules.iter())
        .map(|module| (&module.name, &module.symbols, Some(&module.footprint)));
    for (name, library, own) in files.chain(modules) {
        for (path, symbol) in library.resolve_all() {
            let part = format!("{name}/{path}");
            check_part(libraries, &part, &symbol, own, &mut findings);
        }
    }
    findings
}

/// Checks one symbol against its footprint. `own` is that of its module.
fn check_part(
    libraries: &Libraries,
    part: &str,
    symbol: &SymbolInfo,
    own: Option<&Footprint>,
    findings: &mut Vec<Finding>,
) {
    let Some(wanted) = &symbol.footprint else {
        return;
    };
    let mut report = |kind, message: String| {
        findings.push(Finding {
            kind,
            ids: Vec::new(),
            message: format!("{part}: {message}"),
        });
    };
    let modules = libraries.modules.modules.iter();
    let footprint = (own.into_iter())
        .chain(&libraries.footprints)
        .chain(modules.map(|module| &module.footprint))
        .find(|footprint| footprint.name == *wanted);
    let Some(footprint) = footprint else {
        let message = format!("no footprint {wanted:?} in the libraries");
        return report(FindingKind::MissingFootprint, message);
    };

    let pins: Vec<&str> = symbol.pins().map(|pin| pin.number.as_str()).collect();
    // Several lands may share a number, which is then looked at once.
    let mut lands: Vec<&str> = Vec::new();
    for land in &footprint.lands {
        if !lands.contains(&land.number.as_str()) {
            lands.push(&land.number);
        }
    }
    for pin in pins.iter().filter(|pin| !lands.contains(pin)) {
        let message = format!("pin {pin} has no land on footprint {wanted:?}");
        report(FindingKind::PinWithoutLand, message);
    }
    for land in lands.iter().filter(|land| !pins.contains(land)) {
        let message = format!("land {land} of footprint {wanted:?} has no pin");
        report(FindingKind::LandWithoutPin, message);
    }
}

/// The names of the footprints that the libraries have.
fn footprint_names(libraries: &Libraries) -> HashSet<&str> {
    let modules = libraries.modules.modules.iter();
    (libraries.footprints.iter())
        .chain(modules.map(|module| &module.footprint))
        .map(|footprint| footprint.name.as_str())
        .collect()
}

pub(crate) fn check_schematic(whole: &Whole, libraries: &Libraries, findings: &mut Vec<Finding>) {
    let schematic = &*whole.schematic;
    let references = schematic.symbols.iter();
    check_references(
        references.map(|(id, symbol)| (*id, symbol.reference.as_str())),
        "symbols",
        findings,
    );

    let known = library_symbols(libraries);
    let footprints = footprint_names(libraries);
    for (id, symbol) in &schematic.symbols {
        if let Some(name) = &symbol.footprint
            && !footprints.contains(name.as_str())
        {
            let message = format!("no footprint {name:?} in the libraries");
            let kind = FindingKind::MissingFootprint;
            findings.push(finding(kind, *id, &symbol.reference, message));
        }
        if let Some(lib) = &symbol.lib
            && !known.contains(lib)
        {
            let message = format!("no symbol {lib:?} in the libraries");
            let kind = FindingKind::MissingLibrarySymbol;
            findings.push(finding(kind, *id, &symbol.reference, message));
        }
        findings.extend(odd_turn(*id, &symbol.reference, symbol.turn));
        check_variants(schematic, *id, symbol, libraries, findings);
    }
    check_units(schematic, libraries, findings);
    for (id, wire) in &schematic.wires {
        if wire.from == wire.to {
            let message = "a wire has no length";
            findings.push(finding(FindingKind::ZeroLength, *id, "", message));
        }
    }
    check_blocks(whole, findings);
}

/// Finds out whether something is turned so that its pins have no place.
fn odd_turn(id: Id, reference: &str, turn: u32) -> Option<Finding> {
    let is_odd = !turn.is_multiple_of(90_000);
    is_odd.then(|| {
        let turn = format_deg(turn);
        let message = format!("turned by {turn}, but pins are placed at quarter turns only");
        finding(FindingKind::UnsupportedTurn, id, reference, message)
    })
}

/// Finds units of parts that are not there, there twice, or unknown.
fn check_units(schematic: &Schematic, libraries: &Libraries, findings: &mut Vec<Finding>) {
    for (id, unit) in &schematic.units {
        let Some(symbol) = schematic.symbols.get(&unit.symbol) else {
            let message = format!("unit {}: its symbol is not on the schematic", unit.unit);
            findings.push(finding(FindingKind::MissingSymbol, *id, "", message));
            continue;
        };
        findings.extend(odd_turn(*id, &symbol.reference, unit.turn));
    }
    let further = units_by_symbol(schematic);
    let mut known: HashMap<&str, Option<SymbolInfo>> = HashMap::new();
    for (id, symbol) in &schematic.symbols {
        let further = further.get(id).map_or(&[][..], Vec::as_slice);
        let Some(lib) = symbol.lib.as_deref() else {
            continue;
        };
        let info = known.entry(lib).or_insert_with(|| libraries.symbol(lib));
        let Some(info) = info else {
            continue;
        };
        let has = |pin: &&str| info.pins().any(|known| known.number == **pin);
        if let Some(pin) = symbol.swaps.rows().concat().iter().find(|pin| !has(pin)) {
            let kind = FindingKind::UnknownPin;
            let message = format!("{lib:?} has no pin {pin} to change places with another");
            findings.push(finding(kind, *id, &symbol.reference, message));
        }
        let own = (*id, symbol.unit.as_deref());
        let further = further.iter().map(|(id, unit)| (*id, Some(&*unit.unit)));
        let mut placed: HashMap<&str, Id> = HashMap::new();
        for (id, unit) in [own].into_iter().chain(further) {
            let mut report = |kind, ids, message: String| {
                let message = format!("{}: {message}", symbol.reference);
                findings.push(Finding { kind, ids, message });
            };
            let name = info.unit_name(unit);
            match (name, unit) {
                (Some(name), _) => {
                    if let Some(first) = placed.insert(name, id) {
                        let message = format!("unit {name} is placed twice");
                        report(FindingKind::UnitPlacedTwice, vec![first, id], message);
                    }
                }
                (None, Some(unit)) => {
                    let message = format!("{lib:?} has no unit {unit}");
                    report(FindingKind::UnknownUnit, vec![id], message);
                }
                (None, None) => {}
            }
        }
        let names = info.units.iter().map(|unit| unit.name.as_str());
        let missing: Vec<&str> = names.filter(|name| !placed.contains_key(name)).collect();
        let message = match &missing[..] {
            [] => continue,
            [unit] => format!("unit {unit} is on no sheet"),
            units => format!("units {} are on no sheet", units.join(", ")),
        };
        let kind = FindingKind::UnitNotPlaced;
        findings.push(finding(kind, *id, &symbol.reference, message));
    }
}

/// Finds what cannot be built of a symbol in the variants of the design.
fn check_variants(
    schematic: &Schematic,
    id: Id,
    symbol: &PlacedSymbol,
    libraries: &Libraries,
    findings: &mut Vec<Finding>,
) {
    let mut report = |kind, message: String| {
        findings.push(finding(kind, id, &symbol.reference, message));
    };
    let variants = &symbol.build.variants;
    if variants.is_empty() {
        return;
    }
    let own = symbol.lib.as_deref();
    let own = own.and_then(|lib| Some((lib, libraries.symbol(lib)?)));
    let pins = |symbol: &SymbolInfo| {
        let pins = symbol.pins_by_unit().map(|(unit, pin)| {
            let unit = unit.map(str::to_string);
            (unit, pin.number.clone(), pin.at.x, pin.at.y)
        });
        pins.collect::<BTreeSet<_>>()
    };
    for (name, variation) in variants {
        if !(schematic.variants.iter()).any(|variant| variant.name == *name) {
            let message = format!("there is no variant {name}");
            report(FindingKind::UnknownVariant, message);
            continue;
        }
        let Some(lib) = &variation.lib else {
            continue;
        };
        let Some(other) = libraries.symbol(lib) else {
            let message =
                format!("no symbol {lib:?} in the libraries, which the variant {name} uses");
            report(FindingKind::MissingLibrarySymbol, message);
            continue;
        };
        if let Some((own, info)) = &own
            && pins(info) != pins(&other)
        {
            let message = format!(
                "the pins of {lib:?} in the variant {name} are not where those of {own:?} are"
            );
            report(FindingKind::VariantPins, message);
        }
        let footprint = own.as_ref().and_then(|(_, info)| info.footprint.as_ref());
        if let Some(footprint) = symbol.footprint.as_ref().or(footprint)
            && let Some(other) = other.footprint.filter(|other| other != footprint)
        {
            let message = format!(
                "{lib:?} in the variant {name} has the footprint {other:?}, not {footprint:?}"
            );
            report(FindingKind::VariantFootprint, message);
        }
    }
}

/// Finds blocks that show nothing.
fn check_blocks(whole: &Whole, findings: &mut Vec<Finding>) {
    let sheets = whole.schematic.sheets.iter().skip(1);
    let files: HashSet<&str> = sheets.map(|sheet| sheet.file.as_str()).collect();
    for (id, block) in &whole.schematic.blocks {
        let name = format!("block {}", block.name);
        let name = name.trim_end();
        let variants = &whole.schematic.variants;
        for unknown in block.build.variants.keys() {
            if !variants.iter().any(|variant| variant.name == *unknown) {
                let message = format!("there is no variant {unknown}");
                findings.push(finding(FindingKind::UnknownVariant, *id, name, message));
            }
        }
        if !files.contains(block.file.as_str()) {
            let message = format!("there is no sheet {:?}", block.file);
            findings.push(finding(FindingKind::MissingSheet, *id, name, message));
        } else if whole.endless.contains(id) {
            let message = "its sheet is in itself";
            findings.push(finding(FindingKind::EndlessSheet, *id, name, message));
        }
    }
    if whole.is_cut {
        findings.push(Finding {
            kind: FindingKind::EndlessSheet,
            ids: Vec::new(),
            message: "blocks use sheets too often; some are left out".to_string(),
        });
    }
}

/// Leaves out what is said again about the same thing on a sheet that is used
/// several times.
pub(crate) fn keep_one_each(whole: &Whole, findings: &mut Vec<Finding>) {
    let mut told = HashSet::new();
    findings.retain(|finding| {
        let ids: Vec<Id> = finding.ids.iter().map(|id| whole.origin(*id)).collect();
        told.insert((finding.kind.name(), ids, finding.message.clone()))
    });
}

/// Finds the mistakes in what the board of a design says. Whether it can be
/// made is not looked at.
///
/// # Examples
///
/// ```
/// use nova_core::{FindingKind, Id, Project, Track, check_board};
///
/// let mut project = Project::default();
/// project.board.tracks.insert(Id::new_v4(), Track::default());
/// let findings = check_board(&project);
/// assert_eq!(findings[0].kind, FindingKind::ZeroLength);
/// ```
pub fn check_board(project: &Project) -> Vec<Finding> {
    let mut findings = Vec::new();
    let board = &project.board;
    let whole = whole(&project.schematic);
    let references = board.parts.iter();
    check_references(
        references.map(|(id, part)| (*id, part.reference.as_str())),
        "parts",
        &mut findings,
    );

    let footprints = footprint_names(&project.libraries);
    for (id, part) in &board.parts {
        let symbols = &whole.schematic.symbols;
        if part.symbol.is_some_and(|id| !symbols.contains_key(&id)) {
            let message = "its symbol is not on the schematic";
            let kind = FindingKind::MissingSymbol;
            findings.push(finding(kind, *id, &part.reference, message));
        }
        if let Some(name) = &part.footprint
            && !footprints.contains(name.as_str())
        {
            let message = format!("no footprint {name:?} in the libraries");
            let kind = FindingKind::MissingFootprint;
            findings.push(finding(kind, *id, &part.reference, message));
        }
    }
    for (id, track) in &board.tracks {
        if track.from == track.to {
            let message = "a track has no length";
            findings.push(finding(FindingKind::ZeroLength, *id, "", message));
        }
        if track.width <= 0 {
            let message = "a track has a width that is not more than zero";
            findings.push(finding(FindingKind::NonPositiveWidth, *id, "", message));
        }
    }

    let mut last = None;
    for (id, what, layer) in board.on_layers() {
        // The first one that is missing says enough.
        if !board.has_layer(layer) && last != Some(id) {
            last = Some(id);
            let message = format!("the board has no layer {layer}, which a {what} is on");
            findings.push(finding(FindingKind::MissingLayer, id, "", message));
        }
    }
    findings
}

/// A finding about one object. The message starts with the object's reference,
/// if it has one.
pub(crate) fn finding(
    kind: FindingKind,
    id: Id,
    reference: &str,
    message: impl Into<String>,
) -> Finding {
    let message = message.into();
    Finding {
        kind,
        ids: vec![id],
        message: match reference {
            "" => message,
            _ => format!("{reference}: {message}"),
        },
    }
}

/// Reports each reference that several of the objects have, in the order
/// people count: `R2` before `R10`.
fn check_references<'a>(
    objects: impl Iterator<Item = (Id, &'a str)>,
    what: &str,
    findings: &mut Vec<Finding>,
) {
    // A sorted map, so that the order does not change from one run to another.
    let mut users = BTreeMap::<&str, Vec<Id>>::new();
    for (id, reference) in objects {
        if !reference.is_empty() && !reference.ends_with('?') {
            users.entry(reference).or_default().push(id);
        }
    }
    let mut shared: Vec<_> = users.into_iter().filter(|(_, ids)| ids.len() > 1).collect();
    shared.sort_by(|(a, _), (b, _)| natural_cmp(a, b));
    findings.extend(shared.into_iter().map(|(reference, ids)| Finding {
        kind: FindingKind::DuplicateReference,
        message: format!("reference {reference} is used by {} {what}", ids.len()),
        ids,
    }));
}

/// The names of all symbols as `:lib` gives them: the library or module, then
/// the path of the symbol inside it.
fn library_symbols(libraries: &Libraries) -> HashSet<String> {
    let files = (libraries.symbols.iter()).map(|library| (&library.name, library));
    let modules = (libraries.modules.modules.iter()).map(|module| (&module.name, &module.symbols));
    let mut names = HashSet::new();
    for (name, library) in files.chain(modules) {
        library.for_each_footprint(&mut |path, _| {
            names.insert(format!("{name}/{}", path.join("/")));
        });
    }
    names
}
