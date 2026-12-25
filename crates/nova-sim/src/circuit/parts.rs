//! What the parts of a schematic are in a circuit.

use nova_core::reference::natural_cmp;
use nova_core::{Id, Libraries, Pin, PlacedSymbol, Plain, Role, Shape, Spice};

use super::build::Builder;
use crate::models::{Kind, Model};
use crate::spice::number;
use crate::value::{Unit, read_part_value, read_value};

/// What is taken for no resistance.
const SHORT: f64 = 1e-3;

/// The letters that the references of parts begin with that only connect or
/// hold something. They need no model.
const PASSED_OVER: [&str; 10] = ["J", "P", "X", "CN", "CON", "TP", "H", "MH", "FID", "JP"];

/// The names that a pin can have, in large letters.
type Called = &'static [&'static str];

const PLUS: Called = &["+", "P", "POS"];
const MINUS: Called = &["-", "N", "NEG"];
const ANODE: Called = &["A", "ANODE", "+"];
const CATHODE: Called = &["K", "C", "CATHODE", "-"];
const COLLECTOR: Called = &["C", "COLLECTOR"];
const BASE: Called = &["B", "BASE"];
const EMITTER: Called = &["E", "EMITTER"];
const DRAIN: Called = &["D", "DRAIN"];
const GATE: Called = &["G", "GATE"];
const SOURCE: Called = &["S", "SOURCE"];
const BULK: Called = &["B", "BULK", "SUB"];

/// What a part turned out to be.
enum Found<'a> {
    Plain(Plain),
    Model(&'a Model),
    /// It is not in the circuit.
    Nothing,
}

impl<'a> Builder<'a> {
    /// Adds a part of the schematic, unless it is passed over.
    pub(super) fn part(
        &mut self,
        id: Id,
        symbol: &PlacedSymbol,
        libraries: &Libraries,
    ) -> Result<(), String> {
        let info = (symbol.lib.as_deref()).and_then(|lib| libraries.symbol(lib));
        let library = info.as_ref().map(|info| info.spice.clone());
        let spice = symbol.spice.or(&library.unwrap_or_default());
        if spice.role == Role::Nothing {
            return Ok(());
        }
        let Some(info) = info else {
            return Err("no library has its symbol, so its pins are not known".to_string());
        };
        let pins: Vec<&Pin> = (info.shapes.iter())
            .filter_map(|shape| match shape {
                Shape::Pin(pin) => Some(pin),
                _ => None,
            })
            .collect();
        self.symbols.entry(symbol.reference.clone()).or_insert(id);
        match self.find(symbol, &spice, &pins)? {
            Found::Plain(plain) => self.plain(id, symbol, plain, &spice, &pins),
            Found::Model(model) => self.modelled(id, symbol, model, &spice, &pins),
            Found::Nothing => Ok(()),
        }
    }

    /// Finds out what a part is.
    fn find(
        &self,
        symbol: &PlacedSymbol,
        spice: &Spice,
        pins: &[&Pin],
    ) -> Result<Found<'a>, String> {
        let models = self.models;
        match &spice.role {
            Role::Nothing => return Ok(Found::Nothing),
            Role::Plain(plain) => return Ok(Found::Plain(*plain)),
            Role::Model(name) => return models.find(name).map(Found::Model),
            Role::Automatic => {}
        }
        let end = symbol
            .reference
            .find(|letter: char| !letter.is_alphabetic());
        let letters = &symbol.reference[..end.unwrap_or(symbol.reference.len())];
        Ok(match letters {
            "R" => Found::Plain(Plain::Resistor),
            "C" => Found::Plain(Plain::Capacitor),
            "L" => Found::Plain(Plain::Inductor),
            "V" => Found::Plain(Plain::Voltage),
            "I" => Found::Plain(Plain::Current),
            _ if pins.is_empty() => Found::Nothing,
            _ if models.has(&symbol.value) => Found::Model(models.find(&symbol.value)?),
            _ if PASSED_OVER.contains(&letters) => Found::Nothing,
            _ => {
                return Err(format!(
                    "there is no model for {:?}: say which one it has, or leave it out of the \
                     simulation",
                    symbol.value
                ));
            }
        })
    }

    /// Adds a part with two pins and a value.
    fn plain(
        &mut self,
        id: Id,
        symbol: &PlacedSymbol,
        plain: Plain,
        spice: &Spice,
        pins: &[&Pin],
    ) -> Result<(), String> {
        let numbers = match (&spice.pins[..], pins) {
            ([_, _], _) => spice.pins.clone(),
            ([], [one, other]) => by_names(pins, &[PLUS, MINUS]).unwrap_or_else(|| {
                let mut numbers = vec![one.number.clone(), other.number.clone()];
                numbers.sort_by(|a, b| natural_cmp(a, b));
                numbers
            }),
            _ => {
                return Err(format!(
                    "say which two of its pins the {} has",
                    plain.name()
                ));
            }
        };
        let ends = self.ends(id, &numbers)?;

        let value = spice.value.as_deref().unwrap_or(&symbol.value);
        let size = |unit: Unit| match read_part_value(value, unit) {
            _ if value.trim().is_empty() => Err("it has no value".to_string()),
            Some(size) if size > 0.0 || (size == 0.0 && unit == Unit::Ohm) => Ok(size),
            Some(_) => Err("its value has to be more than 0".to_string()),
            None => Err(format!("{value:?} is not the value of a {}", plain.name())),
        };
        let (kind, text) = match plain {
            Plain::Resistor => ('R', number(size(Unit::Ohm)?.max(SHORT))),
            Plain::Capacitor => ('C', number(size(Unit::Farad)?)),
            Plain::Inductor => ('L', number(size(Unit::Henry)?)),
            Plain::Voltage => ('V', self.drive(value, Unit::Volt)?),
            Plain::Current => ('I', self.drive(value, Unit::Ampere)?),
        };
        let name = self.names.take(kind, &symbol.reference);
        let nodes = self.connect(&symbol.reference, &ends, false).join(" ");
        self.lines.push(format!("{name} {nodes} {text}"));
        let unit = match plain {
            Plain::Voltage => Unit::Volt,
            Plain::Current => Unit::Ampere,
            _ => return Ok(()),
        };
        self.sources.insert(symbol.reference.clone(), (name, unit));
        Ok(())
    }

    /// Adds a part that a model describes.
    fn modelled(
        &mut self,
        id: Id,
        symbol: &PlacedSymbol,
        model: &'a Model,
        spice: &Spice,
        pins: &[&Pin],
    ) -> Result<(), String> {
        let (kind, called): (char, Vec<Called>) = match model.kind {
            Kind::Diode => ('D', vec![ANODE, CATHODE]),
            Kind::Bipolar => ('Q', vec![COLLECTOR, BASE, EMITTER]),
            Kind::Mosfet | Kind::PowerMosfet => ('M', vec![DRAIN, GATE, SOURCE]),
            Kind::Junction => ('J', vec![DRAIN, GATE, SOURCE]),
            Kind::Circuit => ('X', Vec::new()),
            Kind::Inner => return Err(format!("{:?} is no part by itself", model.name)),
        };
        let names: Vec<&str> = match model.kind {
            Kind::Circuit => model.nodes.iter().map(String::as_str).collect(),
            _ => called.iter().map(|names| names[0]).collect(),
        };
        let found = match (&spice.pins[..], model.kind) {
            ([], Kind::Circuit) => {
                let nodes: Vec<[&str; 1]> = names.iter().map(|name| [*name]).collect();
                let nodes: Vec<&[&str]> = nodes.iter().map(|node| &node[..]).collect();
                by_names(pins, &nodes)
            }
            ([], _) => by_names(pins, &called),
            (given, _) => Some(given.to_vec()),
        };
        let mut numbers = found.ok_or_else(|| {
            let (names, name) = (names.join(" "), &model.name);
            format!("say which of its pins go to `{names}` of the model {name:?}")
        })?;
        let has_bulk = model.kind == Kind::Mosfet;
        if has_bulk && numbers.len() == 3 {
            // It goes to the source where it has no pin of its own.
            let own = by_names(pins, &[BULK]).filter(|_| spice.pins.is_empty());
            let bulk = own.map_or_else(|| numbers[2].clone(), |own| own[0].clone());
            numbers.push(bulk);
        }
        let count = names.len() + usize::from(has_bulk);
        if numbers.len() != count {
            return Err(format!(
                "{} pins are given for the {} of the model {:?}, `{}`",
                numbers.len(),
                names.len(),
                model.name,
                names.join(" ")
            ));
        }
        let ends = self.ends(id, &numbers)?;
        let parameters = parameters(spice.value.as_deref().unwrap_or_default())?;
        let name = self.names.take(kind, &symbol.reference);
        let nodes = self.connect(&symbol.reference, &ends, false).join(" ");
        self.lines
            .push(format!("{name} {nodes} {}{parameters}", model.name));
        self.used.push(model);
        Ok(())
    }
}

/// The numbers of the pins that are called like this, if there is one for each.
fn by_names(pins: &[&Pin], called: &[&[&str]]) -> Option<Vec<String>> {
    let numbers = called.iter().map(|names| {
        let mut found = pins.iter().filter(|pin| {
            let name = pin.name.as_deref().unwrap_or_default();
            names.iter().any(|known| name.eq_ignore_ascii_case(known))
        });
        found.next().map(|pin| pin.number.clone())
    });
    numbers.collect()
}

/// Reads parameters such as `W=2u L=180n`, and writes them for ngspice.
fn parameters(text: &str) -> Result<String, String> {
    let mut written = String::new();
    for one in text.split_whitespace() {
        let wrong = || format!("{one:?} is not like `W=2u`");
        let (name, value) = one.split_once('=').ok_or_else(wrong)?;
        let is_name = name.starts_with(|letter: char| letter.is_ascii_alphabetic())
            && (name.bytes()).all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
        let value = read_value(value, Unit::None).filter(|_| is_name);
        written.push_str(&format!(" {name}={}", number(value.ok_or_else(wrong)?)));
    }
    Ok(written)
}
