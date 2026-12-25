//! What a symbol is in a simulation, as schematics and symbol libraries say
//! it.
//!
//! ```text
//! (spice :as none)
//! (spice :as resistor :value "10k")
//! (spice :model "1N4148" :pins "2" "1")
//! ```
//!
//! `:as` is one of `resistor`, `capacitor`, `inductor`, `voltage`, `current`
//! and `none`. `:pins` are the numbers of the pins in the order of the model.
//! Each can be left out, but not all of them.

use nova_core::{Plain, Role, Spice};

use crate::parser::sexpr::{Form, Node, ParseError};

/// The word for what is not in a simulation.
const NOTHING: &str = "none";

/// Reads a `spice` list.
pub(super) fn read_spice(node: &Node, mut item: Form) -> Result<Spice, ParseError> {
    let kind = match item.optional::<1>(":as")? {
        Some([word]) => Some(role(word)?),
        None => None,
    };
    let model = match item.optional::<1>(":model")? {
        Some([name]) => Some(not_empty(name, "the name of a model")?),
        None => None,
    };
    let role = match (kind, model) {
        (Some(_), Some(_)) => return Err(node.error("`:as` and `:model` do not go together")),
        (Some(role), None) => role,
        (None, Some(name)) => Role::Model(name),
        (None, None) => Role::Automatic,
    };
    let value = item.optional_string(":value")?;
    let mut pins = Vec::new();
    if let Some((label, values)) = item.values(":pins") {
        for value in values {
            pins.push(not_empty(value, "the number of a pin")?);
        }
        if pins.is_empty() {
            return Err(label.error("`:pins` needs the numbers of pins"));
        }
    }
    item.end()?;
    let spice = Spice { role, value, pins };
    if spice.is_empty() {
        return Err(node.error("`spice` says nothing"));
    }
    Ok(spice)
}

/// Writes what [`read_spice`] reads, if there is something to say.
pub(super) fn spice_node(spice: &Spice) -> Option<Node<'_>> {
    if spice.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    match &spice.role {
        Role::Automatic => {}
        Role::Nothing => parts.extend([Node::atom(":as"), Node::atom(NOTHING)]),
        Role::Plain(plain) => parts.extend([Node::atom(":as"), Node::atom(plain.name())]),
        Role::Model(name) => parts.extend([Node::atom(":model"), Node::string(name)]),
    }
    if let Some(value) = &spice.value {
        parts.extend([Node::atom(":value"), Node::string(value)]);
    }
    if !spice.pins.is_empty() {
        parts.push(Node::atom(":pins"));
        parts.extend(spice.pins.iter().map(Node::string));
    }
    Some(Node::list("spice", parts))
}

fn role(word: &Node) -> Result<Role, ParseError> {
    let text = word.as_atom()?;
    if text == NOTHING {
        return Ok(Role::Nothing);
    }
    let plain = Plain::ALL.into_iter().find(|plain| plain.name() == text);
    plain.map(Role::Plain).ok_or_else(|| {
        let names = Plain::ALL.map(Plain::name).join(", ");
        word.error(format!("`:as` is one of {names}, {NOTHING}"))
    })
}

fn not_empty(node: &Node, what: &str) -> Result<String, ParseError> {
    match node.as_string()? {
        text if text.is_empty() => Err(node.error(format!("{what} must not be empty"))),
        text => Ok(text),
    }
}
