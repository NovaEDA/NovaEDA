//! Collecting the devices of a circuit.

use std::collections::{BTreeMap, HashMap};

use nova_core::{Analysis, Groups, Id, Net, Simulation, Source};

use super::Trouble;
use crate::drive::Drive;
use crate::models::{Model, Models};
use crate::probe::Probe;
use crate::spice::Names;
use crate::value::{Unit, read_value};

/// Something whose current can be looked at: the reference of a part or the
/// name of a source, and the number of a pin if one is asked for.
pub(super) type Current = (String, Option<String>);

/// An end of a device: a net, and the number of the pin that is on it.
pub(super) type End = (usize, Option<String>);

pub(super) struct Builder<'a> {
    pub(super) nets: &'a [Net],
    pub(super) ground: usize,
    pub(super) simulation: &'a Simulation,
    pub(super) models: &'a Models,
    /// The net of each pin.
    pins: HashMap<(Id, &'a str), usize>,
    pub(super) by_name: HashMap<&'a str, usize>,
    /// Which nets have a device on them, and which of them devices connect.
    pub(super) is_used: Vec<bool>,
    pub(super) groups: Groups,
    pub(super) names: Names,
    pub(super) lines: Vec<String>,
    pub(super) used: Vec<&'a Model>,
    /// Whether a source gives a small signal.
    pub(super) has_signal: bool,
    pub(super) probes: Vec<(&'a str, Probe)>,
    /// The currents that are looked at, with what measures them.
    pub(super) currents: BTreeMap<Current, Option<String>>,
    /// The nets that a measuring device is in front of, by their names.
    pub(super) inner: HashMap<String, usize>,
    /// The sources, with what ngspice calls them.
    pub(super) sources: HashMap<String, (String, Unit)>,
    pub(super) symbols: HashMap<String, Id>,
    pub(super) troubles: Vec<Trouble>,
}

impl<'a> Builder<'a> {
    pub(super) fn new(
        nets: &'a [Net],
        ground: usize,
        simulation: &'a Simulation,
        models: &'a Models,
    ) -> Self {
        let pins = nets.iter().enumerate().flat_map(|(at, net)| {
            let pins = net.pins.iter();
            pins.map(move |pin| ((pin.symbol, pin.number.as_str()), at))
        });
        let names = nets.iter().enumerate();
        let by_name: HashMap<&str, usize> =
            names.map(|(at, net)| (net.name.as_str(), at)).collect();
        let mut troubles = Vec::new();
        let mut probes = Vec::new();
        let mut currents = BTreeMap::new();
        for text in &simulation.probes {
            match Probe::read(text, |name| by_name.contains_key(name)) {
                Ok(probe) => {
                    if let Probe::Current { of, pin } = &probe {
                        currents.insert((of.clone(), pin.clone()), None);
                    }
                    probes.push((text.as_str(), probe));
                }
                Err(message) => troubles.push(Trouble::new(message, [])),
            }
        }
        Builder {
            nets,
            ground,
            simulation,
            models,
            pins: pins.collect(),
            by_name,
            is_used: vec![false; nets.len()],
            groups: Groups::new(nets.len()),
            names: Names::default(),
            lines: Vec::new(),
            used: Vec::new(),
            has_signal: false,
            probes,
            currents,
            inner: HashMap::new(),
            sources: HashMap::new(),
            symbols: HashMap::new(),
            troubles,
        }
    }

    /// What ngspice calls a net.
    pub(super) fn node(&self, net: usize) -> String {
        match net == self.ground {
            true => "0".to_string(),
            false => format!("n{}", net + 1),
        }
    }

    /// The ends of a device at pins, by their numbers.
    pub(super) fn ends(&self, id: Id, numbers: &[String]) -> Result<Vec<End>, String> {
        let ends = numbers.iter().map(|number| {
            let net = self.pins.get(&(id, number.as_str())).copied();
            net.map(|net| (net, Some(number.clone())))
                .ok_or_else(|| format!("it has no pin {number}"))
        });
        ends.collect()
    }

    /// Connects a device, which the design calls `of`, to nets. Returns what
    /// to call them. Where a current is looked at, something that measures it
    /// comes in between. It counts what goes into the device, or for one that
    /// gives something, what comes out of it.
    pub(super) fn connect(&mut self, of: &str, ends: &[End], gives: bool) -> Vec<String> {
        let mut nodes = Vec::with_capacity(ends.len());
        for (at, (net, number)) in ends.iter().enumerate() {
            self.is_used[*net] = true;
            self.groups.join(ends[0].0, *net);
            let node = self.node(*net);
            let whole = (at == 0).then(|| (of.to_string(), None));
            let single = number.clone().map(|number| (of.to_string(), Some(number)));
            let asked = [whole, single].into_iter().flatten();
            let asked: Vec<Current> = asked
                .filter(|current| self.currents.get(current) == Some(&None))
                .collect();
            if asked.is_empty() {
                nodes.push(node);
                continue;
            }
            let meter = self.names.take('V', of);
            let inner = format!("m{}", self.inner.len() + 1);
            let (from, to) = match gives {
                true => (&inner, &node),
                false => (&node, &inner),
            };
            self.lines.push(format!("{meter} {from} {to} 0"));
            for current in asked {
                self.currents.insert(current, Some(meter.clone()));
            }
            self.inner.insert(inner.clone(), *net);
            nodes.push(inner);
        }
        nodes
    }

    /// Adds a source that is only there in the simulation.
    pub(super) fn source(&mut self, source: &Source) -> Result<(), String> {
        let net = |name: &str| {
            let net = self.by_name.get(name).copied();
            net.ok_or_else(|| format!("there is no net {name:?}"))
        };
        if source.plus.is_empty() {
            return Err("say which net it goes to".to_string());
        }
        let plus = net(&source.plus)?;
        let minus = match source.minus.as_str() {
            "" => self.ground,
            name => net(name)?,
        };
        if plus == minus {
            return Err("both of its ends are on one net".to_string());
        }
        let (kind, unit) = match source.is_current {
            true => ('I', Unit::Ampere),
            false => ('V', Unit::Volt),
        };
        let drive = self.drive(&source.drive, unit)?;
        let name = self.names.take(kind, &source.name);
        let nodes = self.connect(&source.name, &[(plus, None), (minus, None)], true);
        // In SPICE the current of a source goes in at its first end.
        let (first, second) = match source.is_current {
            true => (&nodes[1], &nodes[0]),
            false => (&nodes[0], &nodes[1]),
        };
        self.lines.push(format!("{name} {first} {second} {drive}"));
        self.sources.insert(source.name.clone(), (name, unit));
        Ok(())
    }

    /// What a source gives, for ngspice.
    pub(super) fn drive(&mut self, text: &str, unit: Unit) -> Result<String, String> {
        let drive = Drive::read(text, unit)?;
        self.has_signal |= drive.signal.is_some();
        let stop = match &self.simulation.analysis {
            Analysis::Time { stop, .. } => read_value(stop, Unit::Second),
            _ => None,
        };
        // An end that makes no sense is told with the analysis.
        Ok(drive.spice(stop.filter(|stop| *stop > 0.0)))
    }
}
