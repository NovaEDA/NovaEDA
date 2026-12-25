//! Writing what a schematic connects, as a netlist.
//!
//! ```text
//! (netlist
//!   (format 1)
//!   (part "R1" :value "330" :symbol "basic/Resistor/0603" :footprint "R_0603")
//!   (net "OUT"
//!     (pin "R1" "2")
//!     (pin "D1" "2")))
//! ```
//!
//! The parts are in the order of a parts list. A net is listed if it connects
//! two pins or has a label.

use nova_core::reference::natural_cmp;
use nova_core::{Net, Project, nets, whole};

use crate::parser::sexpr::{self, Node};

/// The nets that a netlist lists: those that connect two pins, or have a pin
/// and a label. Their IDs are those of the [whole design](whole()).
pub fn listed_nets(project: &Project) -> Vec<Net> {
    let mut nets = nets(project);
    nets.retain(|net| net.pins.len() > 1 || (!net.pins.is_empty() && !net.labels.is_empty()));
    nets
}

/// Writes the netlist of the schematic. It is only right if
/// [`nova_core::erc`] finds no missing symbol, odd angle or reference used
/// twice.
pub fn serialize_netlist(project: &Project) -> String {
    let whole = whole(&project.schematic);
    let symbols = &whole.schematic.symbols;
    let mut parts: Vec<_> = symbols.values().collect();
    parts.sort_by(|a, b| natural_cmp(&a.reference, &b.reference));

    let mut items = vec![Node::list("format", [Node::atom("1")])];
    for symbol in parts {
        let mut values = vec![
            Node::string(symbol.reference.as_str()),
            Node::atom(":value"),
            Node::string(symbol.value.as_str()),
        ];
        let mut footprint = symbol.footprint.clone();
        if let Some(lib) = &symbol.lib {
            values.extend([Node::atom(":symbol"), Node::string(lib.as_str())]);
            footprint = footprint.or_else(|| project.libraries.symbol(lib)?.footprint);
        }
        if let Some(footprint) = footprint {
            values.extend([Node::atom(":footprint"), Node::string(footprint)]);
        }
        items.push(Node::list("part", values));
    }
    let nets = listed_nets(project);
    for net in &nets {
        let pins = net.pins.iter().map(|pin| {
            let reference = symbols[&pin.symbol].reference.as_str();
            Node::list(
                "pin",
                [Node::string(reference), Node::string(pin.number.as_str())],
            )
        });
        let name = Node::string(net.name.as_str());
        items.push(Node::list("net", [name].into_iter().chain(pins)));
    }
    sexpr::write(&Node::list("netlist", items))
}
