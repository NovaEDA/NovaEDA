//! Exchanging pins of a part, or parts that are alike, as the board needs it.

use std::collections::{BTreeMap, HashMap};

use thiserror::Error;

use crate::reference::unit_reference;
use crate::{
    Bundle, Command, Id, Object, Part, Pin, PlacedSymbol, Point, Project, Shape, SymbolInfo, Whole,
    whole,
};

/// Two pins or gates that change places, on the sheets and on the board.
#[derive(Debug, Clone, PartialEq)]
pub struct Swap {
    /// What the step is listed as.
    pub name: String,
    /// What it does. Run them as one step with
    /// [`History::execute_group`](crate::History::execute_group).
    pub commands: Vec<Command>,
    /// The lands that change their nets with each other, each by its part on
    /// the board and its number.
    pub lands: Vec<[(Id, String); 2]>,
}

/// Why two pins cannot change places.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SwapError {
    /// Both are the same one.
    #[error("these are the same pin")]
    Same,
    /// The part stands for nothing on a sheet.
    #[error("{0} stands for no symbol on a sheet")]
    NoSymbol(String),
    /// The symbol of a part has no pin with this number.
    #[error("the symbol of {0} has no pin {1}")]
    NoPin(String, String),
    /// They are not of the same kind, such as an input and an output.
    #[error("the pins {0} and {1} are not of the same kind")]
    Kinds(String, String),
    /// They are of parts that are not the same.
    #[error("{0} and {1} are not alike")]
    Unlike(String, String),
    /// One of them is the unit that also shows the pins that belong to the whole
    /// part, which would go along.
    #[error("only one of {0} and {1} shows the pins that belong to the whole part")]
    Common(String, String),
    /// A unit is not on a sheet.
    #[error("{0} is on no sheet")]
    NotPlaced(String),
    /// The sheets are used several times, and not both in the same way.
    #[error("{0} and {1} are on sheets that are used several times")]
    Shared(String, String),
}

/// One of the pins that are to change places.
struct End<'a> {
    /// The ID of the symbol on the schematic itself, and in the whole design.
    id: Id,
    whole_id: Id,
    symbol: &'a PlacedSymbol,
    /// The symbol of the library, and the same with the pins as they are.
    library: SymbolInfo,
    info: SymbolInfo,
    /// The unit that has the pin, of a part in several pieces.
    unit: Option<String>,
    pin: Pin,
    /// What the part is called there.
    reference: String,
}

/// Lets two pins of parts on the board change places, each given by its part
/// and its number. What the schematic connects changes with them.
///
/// Pins of one unit change places themselves, and so do those of units that are
/// not alike. They have to be of the same kind. Of units or parts that are
/// alike, the whole ones change places, so that every pin comes to where the
/// same one of the other was.
///
/// # Errors
///
/// Returns the reason if they cannot.
pub fn swap_pins(project: &Project, one: (Id, &str), other: (Id, &str)) -> Result<Swap, SwapError> {
    let whole = whole(&project.schematic);
    let (one, other) = (end(project, &whole, one)?, end(project, &whole, other)?);
    let is_same_part = one.whole_id == other.whole_id;
    if one.id == other.id && !is_same_part {
        return Err(SwapError::Shared(one.called(), other.called()));
    }
    if is_same_part && one.pin.number == other.pin.number {
        return Err(SwapError::Same);
    }
    let is_apart = !is_same_part || one.unit != other.unit;
    if is_apart && (is_same_part || is_same(one.symbol, other.symbol)) {
        if is_alike(one.pins(), other.pins()) {
            return swap_places(project, &whole, &one, &other);
        }
        if one.unit != other.unit && is_alike(one.own_pins(), other.own_pins()) {
            return Err(SwapError::Common(one.called(), other.called()));
        }
    }
    if !is_same_part {
        return Err(SwapError::Unlike(one.called(), other.called()));
    }
    let numbers = [&one, &other].map(|end| end.pin.number.clone());
    let [first, second] = numbers.clone();
    if one.pin.kind != other.pin.kind {
        return Err(SwapError::Kinds(first, second));
    }
    let mut symbol = one.symbol.clone();
    symbol.swaps.fit(&one.library);
    symbol.swaps.swap(&first, &second);
    let twins = copies(&whole, one.id, one.id, true);
    let mut commands = vec![Command::Replace(one.id, Object::Symbol(symbol))];
    let lands = exchange(project, &twins, &[numbers], &mut commands);
    Ok(Swap {
        name: format!("Swap pins {first} and {second} of {}", one.reference),
        commands,
        lands,
    })
}

impl End<'_> {
    fn called(&self) -> String {
        unit_reference(&self.reference, self.unit.as_deref())
    }

    /// All pins that its unit shows, where the library has them.
    fn pins(&self) -> impl Iterator<Item = &Pin> {
        self.library.pins_of(self.unit.as_deref())
    }

    /// Those of them that no other unit could show.
    fn own_pins(&self) -> impl Iterator<Item = &Pin> {
        let units = self.library.units.iter();
        let own = units.filter(|unit| Some(&unit.name) == self.unit.as_ref());
        own.flat_map(|unit| unit.shapes.iter().filter_map(Shape::pin))
    }
}

/// Finds a pin of a part on the board.
fn end<'a>(
    project: &'a Project,
    whole: &Whole,
    (part, number): (Id, &str),
) -> Result<End<'a>, SwapError> {
    let part = project.board.parts.get(&part);
    let part = part.ok_or_else(|| SwapError::NoSymbol(String::new()))?;
    let reference = &part.reference;
    let found = part.symbol.and_then(|whole_id| {
        let id = whole.origin(whole_id);
        Some((whole_id, id, project.schematic.symbols.get(&id)?))
    });
    let (whole_id, id, symbol) = found.ok_or_else(|| SwapError::NoSymbol(reference.clone()))?;
    let no_pin = || SwapError::NoPin(reference.clone(), number.to_string());
    let library = symbol.lib.as_deref();
    let library = library.and_then(|lib| project.libraries.symbol(lib));
    let library = library.ok_or_else(no_pin)?;
    let info = library.swapped(&symbol.swaps).into_owned();
    let mut pins = info.pins_by_unit();
    let found = pins.find(|(_, pin)| pin.number == number);
    let (unit, pin) = found.ok_or_else(no_pin)?;
    let (unit, pin) = (unit.map(str::to_string), pin.clone());
    drop(pins);
    Ok(End {
        id,
        whole_id,
        symbol,
        library,
        info,
        unit,
        pin,
        reference: reference.clone(),
    })
}

/// Whether one part can be there for another.
fn is_same(one: &PlacedSymbol, other: &PlacedSymbol) -> bool {
    one.lib == other.lib
        && one.value == other.value
        && one.footprint == other.footprint
        && one.fields == other.fields
        && one.build == other.build
        && one.spice == other.spice
}

/// Whether these units have the same pins at the same places, but for their
/// numbers.
fn is_alike<'a>(one: impl Iterator<Item = &'a Pin>, other: impl Iterator<Item = &'a Pin>) -> bool {
    fn sorted<'a>(pins: impl Iterator<Item = &'a Pin>) -> Vec<Pin> {
        let pins = pins.map(|pin| Pin {
            number: String::new(),
            ..pin.clone()
        });
        let mut pins: Vec<Pin> = pins.collect();
        pins.sort_by_key(|pin| (pin.at.x, pin.at.y));
        pins
    }
    sorted(one) == sorted(other)
}

/// Lets the units with these pins change places.
fn swap_places(
    project: &Project,
    whole: &Whole,
    one: &End,
    other: &End,
) -> Result<Swap, SwapError> {
    let schematic = &project.schematic;
    let (first, second) = (placed(project, one)?, placed(project, other)?);
    let sheets = [first.1.sheet(), second.1.sheet()];
    let own = [Some(one.symbol.sheet), Some(other.symbol.sheet)];
    let is_used_once = whole.schematic.sheets.len() == schematic.sheets.len();
    let twins = copies(whole, one.id, other.id, is_used_once);
    let is_apart = !is_used_once && (sheets[0] != sheets[1] || sheets != own);
    if is_apart || !twins.contains(&[one.whole_id, other.whole_id]) {
        return Err(SwapError::Shared(one.called(), other.called()));
    }
    let mut commands = Vec::new();
    for (id, object, there) in [
        (first.0, &first.1, &second.1),
        (second.0, &second.1, &first.1),
    ] {
        commands.push(Command::Replace(id, moved_to(object, there)));
    }
    // What is in a group is in it by where it is.
    for (id, group) in &schematic.groups {
        let has = [first.0, second.0].map(|id| group.members.contains(&id));
        if has[0] != has[1] {
            let mut members = group.members.clone();
            let (from, to) = match has[0] {
                true => (first.0, second.0),
                false => (second.0, first.0),
            };
            members.remove(&from);
            members.insert(to);
            let group = Bundle {
                members,
                ..group.clone()
            };
            commands.push(Command::Replace(*id, Object::Group(group)));
        }
    }
    // The pins that come to where one of the other was.
    let places: HashMap<Point, String> = (other.info.pins_of(other.unit.as_deref()))
        .map(|pin| (pin.at, pin.number.clone()))
        .collect();
    let pins = one.info.pins_of(one.unit.as_deref());
    let pairs: Vec<[String; 2]> = pins
        .filter_map(|pin| Some([pin.number.clone(), places.get(&pin.at)?.clone()]))
        .collect();
    let lands = exchange(project, &twins, &pairs, &mut commands);
    Ok(Swap {
        name: format!("Swap {} and {}", one.called(), other.called()),
        commands,
        lands,
    })
}

/// What shows the unit of a pin on a sheet: the symbol or a further unit.
fn placed(project: &Project, end: &End) -> Result<(Id, Object), SwapError> {
    let unit = end.unit.as_deref();
    let here = end.symbol.unit.as_deref();
    if end.library.has_unit(here) && end.library.unit_name(here) == unit {
        return Ok((end.id, Object::Symbol(end.symbol.clone())));
    }
    let mut units = project.schematic.units.iter();
    let found = units.find(|(_, known)| known.symbol == end.id && Some(&*known.unit) == unit);
    found
        .map(|(id, unit)| (*id, Object::Unit(unit.clone())))
        .ok_or_else(|| SwapError::NotPlaced(end.called()))
}

/// A symbol or a unit where another one is.
fn moved_to(object: &Object, there: &Object) -> Object {
    let place = match there {
        Object::Symbol(symbol) => (symbol.sheet, symbol.at, symbol.turn, symbol.flip),
        Object::Unit(unit) => (unit.sheet, unit.at, unit.turn, unit.flip),
        _ => return object.clone(),
    };
    let mut object = object.clone();
    match &mut object {
        Object::Symbol(symbol) => {
            (symbol.sheet, symbol.at, symbol.turn, symbol.flip) = place;
        }
        Object::Unit(unit) => (unit.sheet, unit.at, unit.turn, unit.flip) = place,
        _ => {}
    }
    object
}

/// The two symbols each time that their sheet is used, by their IDs in the
/// whole design. If no sheet is used twice, there is one such pair.
fn copies(whole: &Whole, one: Id, other: Id, is_anywhere: bool) -> Vec<[Id; 2]> {
    let of = |wanted: Id| {
        let symbols = whole.schematic.symbols.iter();
        symbols.filter(move |(id, _)| whole.origin(**id) == wanted)
    };
    if one == other {
        return of(one).map(|(id, _)| [*id, *id]).collect();
    }
    let pairs = of(one).flat_map(|(first, symbol)| {
        let same = of(other).filter(|(_, known)| is_anywhere || known.sheet == symbol.sheet);
        same.map(|(second, _)| [*first, *second])
            .collect::<Vec<_>>()
    });
    pairs.collect()
}

/// Exchanges the nets of the lands with these numbers, of the parts of each
/// pair of symbols.
fn exchange(
    project: &Project,
    twins: &[[Id; 2]],
    numbers: &[[String; 2]],
    commands: &mut Vec<Command>,
) -> Vec<[(Id, String); 2]> {
    let mut parts_of: HashMap<Id, Vec<Id>> = HashMap::new();
    for (id, part) in &project.board.parts {
        if let Some(symbol) = part.symbol {
            parts_of.entry(symbol).or_default().push(*id);
        }
    }
    let none = Vec::new();
    let mut changed: BTreeMap<Id, Part> = BTreeMap::new();
    let mut lands = Vec::new();
    for symbols in twins {
        let [first, second] = symbols.map(|symbol| parts_of.get(&symbol).unwrap_or(&none));
        for (first, second) in first.iter().zip(second) {
            for [one, other] in numbers {
                let ends = [(*first, one), (*second, other)];
                let nets = ends.map(|(part, number)| {
                    let part =
                        (changed.entry(part)).or_insert_with(|| project.board.parts[&part].clone());
                    part.nets.remove(number)
                });
                let [mine, theirs] = nets;
                for ((part, number), net) in ends.into_iter().zip([theirs, mine]) {
                    if let (Some(part), Some(net)) = (changed.get_mut(&part), net) {
                        part.nets.insert(number.clone(), net);
                    }
                }
                lands.push(ends.map(|(part, number)| (part, number.clone())));
            }
        }
    }
    let parts = changed.into_iter();
    commands.extend(parts.map(|(id, part)| Command::Replace(id, Object::Part(part))));
    lands
}
