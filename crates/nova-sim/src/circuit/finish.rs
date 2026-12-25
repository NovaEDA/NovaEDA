//! Putting the text of a circuit together, and checking that it can be worked
//! out.

use std::collections::{BTreeSet, HashMap};

use nova_core::{Analysis, Id};

use super::build::Builder;
use super::{Along, Circuit, Trouble, Wanted};
use crate::probe::Probe;
use crate::spice::{TITLE, comment, number};
use crate::value::{Unit, read_value};

/// How many steps a simulation has at most. More would take very long, and
/// fill the disk.
const MOST_STEPS: f64 = 1e6;

/// How many frequencies there are from one to ten times as much, if nothing is
/// said about it.
const FREQUENCIES: f64 = 50.0;

/// How many steps in time there are at least, if nothing is said about it.
const TIMES: f64 = 1000.0;

impl Builder<'_> {
    /// The circuit, or everything that keeps it from being run.
    pub(super) fn finish(mut self) -> Result<Circuit, Vec<Trouble>> {
        if self.lines.is_empty() && self.troubles.is_empty() {
            let message = "there is nothing on the schematic that can be simulated";
            self.troubles.push(Trouble::new(message, []));
        }
        let analysis = self.analysis();
        // What is missing may be what is wrong with a part.
        if self.troubles.is_empty() {
            self.check_ground();
        }
        let wanted = self.wanted();
        let models = self.models.lines(&self.used);
        let mut take = |message: String| self.troubles.push(Trouble::new(message, []));
        let models = models.map_err(&mut take);
        let analysis = analysis.map_err(&mut take);
        let (true, Ok(models), Ok((card, along))) = (self.troubles.is_empty(), models, analysis)
        else {
            return Err(self.troubles);
        };

        let mut text = format!("{TITLE}\n");
        let mut nodes = HashMap::new();
        for (at, net) in self.nets.iter().enumerate() {
            if self.is_used[at] {
                let node = self.node(at);
                text.push_str(&comment(&format!("{node} = {}", net.name)));
                text.push('\n');
                nodes.insert(node, (net.name.clone(), self.on(at)));
            }
        }
        for (inner, net) in &self.inner {
            let name = self.nets[*net].name.clone();
            nodes.insert(inner.clone(), (name, self.on(*net)));
        }
        let results: BTreeSet<&str> = (wanted.iter())
            .flat_map(|wanted| [&wanted.plus, &wanted.minus])
            .filter_map(|result| result.as_deref())
            .collect();
        let results: Vec<&str> = results.into_iter().collect();
        for line in self.lines.iter().map(String::as_str).chain(models) {
            text.push_str(line);
            text.push('\n');
        }
        text.push_str(&format!(".save {}\n{card}\n.end\n", results.join(" ")));
        Ok(Circuit {
            text,
            wanted,
            along,
            nodes,
            names: self.names,
            symbols: self.symbols,
        })
    }

    /// The symbols on a net.
    fn on(&self, net: usize) -> Vec<Id> {
        let ids = self.nets[net].pins.iter().map(|pin| pin.symbol);
        ids.collect::<BTreeSet<_>>().into_iter().collect()
    }

    /// Finds nets that no device leads to the ground.
    fn check_ground(&mut self) {
        let ground = self.groups.of(self.ground);
        let mut told = BTreeSet::from([ground]);
        for net in 0..self.nets.len() {
            if self.is_used[net] && told.insert(self.groups.of(net)) {
                let name = &self.nets[net].name;
                let message = format!("nothing connects the net {name} to the ground");
                let trouble = Trouble::new(message, self.on(net));
                self.troubles.push(trouble);
            }
        }
    }

    /// Finds what is looked at. Troubles are noted.
    fn wanted(&mut self) -> Vec<Wanted> {
        let mut wanted = Vec::new();
        for (text, probe) in std::mem::take(&mut self.probes) {
            let found = match &probe {
                Probe::Voltage { plus, minus } => self.voltage(plus).and_then(|plus| {
                    let minus = minus.as_deref().map(|minus| self.voltage(minus));
                    Ok((Unit::Volt, plus, minus.transpose()?.flatten()))
                }),
                Probe::Current { of, pin } => {
                    let current = (of.clone(), pin.clone());
                    match self.currents.get(&current).cloned().flatten() {
                        Some(meter) => Ok((Unit::Ampere, Some(format!("i({meter})")), None)),
                        None => Err(match pin {
                            Some(pin) => format!("no pin {pin} of {of} is in the simulation"),
                            None => format!("{of} is not in the simulation"),
                        }),
                    }
                }
            };
            match found {
                Ok((unit, plus, minus)) => wanted.push(Wanted {
                    name: text.trim().to_string(),
                    unit,
                    plus,
                    minus,
                }),
                // With another trouble, a part may only be missing because of
                // that.
                Err(message) if self.troubles.is_empty() => {
                    let message = format!("{}: {message}", text.trim());
                    self.troubles.push(Trouble::new(message, []));
                }
                Err(_) => {}
            }
        }
        if self.simulation.probes.is_empty() {
            let mut nets: Vec<usize> = (0..self.nets.len())
                .filter(|net| self.is_used[*net] && *net != self.ground)
                .collect();
            if nets.iter().any(|net| !self.nets[*net].labels.is_empty()) {
                nets.retain(|net| !self.nets[*net].labels.is_empty());
            }
            nets.sort_by(|a, b| self.nets[*a].name.cmp(&self.nets[*b].name));
            wanted.extend(nets.into_iter().map(|net| Wanted {
                name: format!("V({})", self.nets[net].name),
                unit: Unit::Volt,
                plus: Some(format!("v({})", self.node(net))),
                minus: None,
            }));
        }
        wanted
    }

    /// Where ngspice has the voltage of a net. The ground has none.
    fn voltage(&self, name: &str) -> Result<Option<String>, String> {
        let net =
            (self.by_name.get(name).copied()).ok_or_else(|| format!("there is no net {name:?}"))?;
        if net == self.ground {
            return Ok(None);
        }
        match self.is_used[net] {
            true => Ok(Some(format!("v({})", self.node(net)))),
            false => Err(format!("nothing in the simulation is on the net {name:?}")),
        }
    }

    /// What tells ngspice what to work out, and what the results go along.
    fn analysis(&self) -> Result<(String, Along), String> {
        let read = |text: &str, unit: Unit, what: &str| {
            read_value(text, unit).ok_or_else(|| match text.trim() {
                "" => format!("{what} is missing"),
                text => format!("{what} is {text:?}, which is no number with a fitting unit"),
            })
        };
        let positive = |text: &str, unit: Unit, what: &str| match read(text, unit, what)? {
            value if value > 0.0 => Ok(value),
            _ => Err(format!("{what} has to be more than 0")),
        };
        let few = |steps: f64| match steps <= MOST_STEPS {
            true => Ok(()),
            false => Err(format!("there would be more than {MOST_STEPS} steps")),
        };
        Ok(match &self.simulation.analysis {
            Analysis::Point => (".op".to_string(), Along::Nothing),
            Analysis::Sweep {
                source,
                from,
                to,
                step,
            } => {
                let (name, unit) = (self.sources.get(source.trim()))
                    .ok_or_else(|| format!("there is no source {source:?} to step"))?;
                let first = read(from, *unit, "the first value")?;
                let last = read(to, *unit, "the last value")?;
                let step = positive(step, *unit, "the step")?;
                few((last - first).abs() / step)?;
                let step = if last < first { -step } else { step };
                let numbers = [first, last, step].map(number).join(" ");
                let along = Along::Source(source.trim().to_string(), *unit);
                (format!(".dc {name} {numbers}"), along)
            }
            Analysis::Frequency { from, to, points } => {
                let first = positive(from, Unit::Hertz, "the lowest frequency")?;
                let last = positive(to, Unit::Hertz, "the highest frequency")?;
                if last <= first {
                    return Err("the highest frequency has to be above the lowest".to_string());
                }
                let points = match points.trim() {
                    "" => FREQUENCIES,
                    points => positive(points, Unit::None, "the number of frequencies")?,
                };
                let points = points.round().max(1.0);
                few(points * (last / first).log10())?;
                if !self.has_signal && self.troubles.is_empty() {
                    return Err("no source gives a small signal: add `AC 1` to one".to_string());
                }
                let numbers = [points, first, last].map(number).join(" ");
                (format!(".ac dec {numbers}"), Along::Frequency)
            }
            Analysis::Time { stop, step } => {
                let stop = positive(stop, Unit::Second, "the end")?;
                let step = match step.trim() {
                    "" => stop / TIMES,
                    step => positive(step, Unit::Second, "the step")?.min(stop),
                };
                few(stop / step)?;
                let numbers = [step, stop, 0.0, step].map(number).join(" ");
                (format!(".tran {numbers}"), Along::Time)
            }
        })
    }
}
