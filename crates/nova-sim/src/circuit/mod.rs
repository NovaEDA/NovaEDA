//! Making a circuit for ngspice of a schematic.

use std::collections::{BTreeMap, HashMap};

use nova_core::reference::natural_cmp;
use nova_core::{Id, Label, LabelKind, Net, PlacedSymbol, Project, Simulation, nets_of, whole};

use crate::models::Models;
use crate::spice::Names;
use crate::value::Unit;

mod build;
mod finish;
mod parts;

use build::Builder;

/// Something that keeps a simulation from being run, or that made it fail.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Trouble {
    /// What is wrong, to show to the user.
    pub message: String,
    /// The symbols it is about, with their IDs in the
    /// [whole design](nova_core::whole()).
    pub ids: Vec<Id>,
}

impl Trouble {
    pub(crate) fn new(message: impl Into<String>, ids: impl IntoIterator<Item = Id>) -> Self {
        Trouble {
            message: message.into(),
            ids: ids.into_iter().collect(),
        }
    }
}

/// A circuit that ngspice can work on, with what is needed to understand the
/// results.
#[derive(Debug)]
pub struct Circuit {
    text: String,
    /// What is looked at.
    pub(crate) wanted: Vec<Wanted>,
    /// What the results go along.
    pub(crate) along: Along,
    /// The name and the symbols of each net, by what ngspice calls it.
    nodes: HashMap<String, (String, Vec<Id>)>,
    names: Names,
    /// The symbols by their references.
    symbols: HashMap<String, Id>,
}

/// What the results of a simulation go along.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Along {
    Nothing,
    /// The values of the source of this name.
    Source(String, Unit),
    Frequency,
    Time,
}

/// Something that is looked at: one result of ngspice less another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub(crate) name: String,
    pub(crate) unit: Unit,
    pub(crate) plus: Option<String>,
    pub(crate) minus: Option<String>,
}

impl Circuit {
    /// The circuit as text, for ngspice or to look at.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The name of a net and its symbols, by what ngspice calls it.
    pub(crate) fn net(&self, node: &str) -> Option<&(String, Vec<Id>)> {
        self.nodes.get(node)
    }

    /// What the design calls a device, and its symbol, by what ngspice calls
    /// it.
    pub(crate) fn device(&self, name: &str) -> Option<(&str, Option<Id>)> {
        let meant = self.names.meant(name)?;
        Some((meant, self.symbols.get(meant).copied()))
    }
}

/// Makes the circuit of a design for one of its simulations. For a variant of
/// the design give it [as it is built there](Project::in_variant): parts that
/// are left out are not in the circuit.
///
/// What a part is comes from its [`Spice`](nova_core::Spice), from that of its
/// library symbol, or else from its reference and value: `R1` with `10k` is a
/// resistor, `V1` with `SIN(0 1 1k)` a source as [`Drive`](crate::Drive)
/// describes it, and any other part is what the [model](Models) of its value
/// says. Connectors and the like are passed over. The current of a source of
/// the schematic flows through it from its first pin to its second one, as in
/// SPICE.
///
/// # Errors
///
/// Returns everything that keeps it from being run.
pub fn circuit(
    project: &Project,
    simulation: &Simulation,
    models: &Models,
) -> Result<Circuit, Vec<Trouble>> {
    let whole = whole(&project.schematic);
    let nets = nets_of(&whole, &project.libraries);
    let ground = ground(&nets, simulation, &whole.schematic.labels)
        .map_err(|message| vec![Trouble::new(message, [])])?;
    let mut builder = Builder::new(&nets, ground, simulation, models);

    let mut parts: Vec<(&Id, &PlacedSymbol)> = whole.schematic.symbols.iter().collect();
    parts.sort_by(|(a, one), (b, other)| {
        natural_cmp(&one.reference, &other.reference).then(a.cmp(b))
    });
    for (id, symbol) in parts {
        if symbol.build.is_left_out {
            continue;
        }
        if let Err(message) = builder.part(*id, symbol, &project.libraries) {
            let message = format!("{}: {message}", symbol.reference);
            builder.troubles.push(Trouble::new(message, [*id]));
        }
    }
    for source in &simulation.sources {
        if let Err(message) = builder.source(source) {
            let message = format!("{}: {message}", source.name);
            builder.troubles.push(Trouble::new(message, []));
        }
    }
    builder.finish()
}

/// The net that has 0 V.
fn ground(
    nets: &[Net],
    simulation: &Simulation,
    labels: &BTreeMap<Id, Label>,
) -> Result<usize, String> {
    let named = |name: &str| nets.iter().position(|net| net.name == name);
    if !simulation.ground.is_empty() {
        return named(&simulation.ground)
            .ok_or_else(|| format!("there is no net {:?} for the ground", simulation.ground));
    }
    let is_ground = |net: &Net| {
        let mut labels = net.labels.iter().filter_map(|id| labels.get(id));
        labels.any(|label| label.kind == LabelKind::Ground)
    };
    let grounds: Vec<usize> = (nets.iter().enumerate())
        .filter(|(_, net)| is_ground(net))
        .map(|(at, _)| at)
        .collect();
    let usual = || named("GND").or_else(|| named("0"));
    match grounds[..] {
        [only] => Ok(only),
        [] => usual()
            .ok_or_else(|| "nothing says which net has 0 V: put a ground label on it".to_string()),
        _ => usual().filter(|at| grounds.contains(at)).ok_or_else(|| {
            let names: Vec<&str> = grounds.iter().map(|at| nets[*at].name.as_str()).collect();
            let names = names.join(", ");
            format!("there are several grounds, {names}: say which one has 0 V")
        }),
    }
}
