//! Making sense of what ngspice says when something goes wrong.

use crate::circuit::{Circuit, Trouble};

/// How many lines of ngspice are shown at most.
const MOST_LINES: usize = 10;

/// What ngspice says that tells nothing about the circuit.
const NOISE: [&str; 16] = [
    "error in netlist line no.",
    "cannot compute substitute",
    "error: fatal error in ngspice",
    "error on line",
    "note:",
    "warning: singular matrix",
    "warning: dynamic gmin",
    "warning: true gmin",
    "warning: source stepping",
    "simulation interrupted",
    "error: circuit not parsed",
    "or no active circuit",
    "no circuit loaded",
    "run simulation(s) aborted",
    "doanalyses:",
    "any of the following steps",
];

/// What went wrong, in the words of the design. `said` is what ngspice wrote
/// for its user.
pub(crate) fn troubles(circuit: &Circuit, said: &str) -> Vec<Trouble> {
    let mut found: Vec<Trouble> = Vec::new();
    let mut add = |trouble: Trouble| {
        if !found.contains(&trouble) && found.len() < MOST_LINES {
            found.push(trouble);
        }
    };
    for line in said.lines() {
        let line = line.trim();
        let small = line.to_lowercase();
        if let Some(node) = small.split("singular matrix:  check node ").nth(1) {
            add(stuck(circuit, node.trim()));
        } else if small.contains("timestep too small") {
            let message = "a step in time became too short: something changes too fast, or \
                           nothing settles at first";
            add(Trouble::new(message, []));
        } else if !line.is_empty() && !NOISE.iter().any(|noise| small.starts_with(noise)) {
            add(plain(circuit, line));
        }
    }
    found
}

/// Explains why there is no answer for a node or for the current of a device,
/// which ngspice calls `v1#branch`.
fn stuck(circuit: &Circuit, node: &str) -> Trouble {
    if let Some((name, ids)) = circuit.net(node) {
        let message = format!(
            "there is no single answer for the voltage of {name}: no direct current can flow \
             from it to the ground"
        );
        return Trouble::new(message, ids.iter().copied());
    }
    if let Some((name, id)) = (node.strip_suffix("#branch")).and_then(|name| circuit.device(name)) {
        let message = format!(
            "there is no single answer for the current of {name}: it is in a loop of sources \
             or inductors"
        );
        return Trouble::new(message, id);
    }
    Trouble::new(format!("there is no single answer for {node}"), [])
}

/// A line with the names of the design in place of those that ngspice has.
fn plain(circuit: &Circuit, line: &str) -> Trouble {
    let mut message = String::new();
    let mut ids = Vec::new();
    let mut rest = line;
    while let Some(letter) = rest.chars().next() {
        let is_part = |letter: char| letter.is_alphanumeric() || letter == '_';
        if !is_part(letter) {
            message.push(letter);
            rest = &rest[letter.len_utf8()..];
            continue;
        }
        let end = rest.find(|letter| !is_part(letter)).unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        rest = after;
        if let Some((name, id)) = circuit.device(word) {
            message.push_str(name);
            ids.extend(id);
        } else if let Some((name, _)) = circuit.net(word) {
            message.push_str(name);
        } else {
            message.push_str(word);
        }
    }
    ids.dedup();
    Trouble::new(message, ids)
}
