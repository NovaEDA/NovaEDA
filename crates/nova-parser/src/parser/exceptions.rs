//! What a design says about its checks: how bad it is to be against a rule, and
//! what is fine as it is.
//!
//! ```text
//! (level "loose-end" off)
//! (exception "9999…" :rule "clearance" :about "6666…" "7777…" :says "…" :note "Net tie")
//! ```

use std::collections::BTreeSet;

use nova_core::{Exception, Level, Levels};

use crate::parser::sexpr::{Form, Node, ParseError};

/// The words for how bad it is, and for a rule that is not looked at.
const LEVELS: [(Option<Level>, &str); 3] = [
    (Some(Level::Error), "error"),
    (Some(Level::Warning), "warning"),
    (None, "off"),
];

/// Reads how bad it is to be against one rule.
pub(super) fn read_level(form: &mut Form, levels: &mut Levels) -> Result<(), ParseError> {
    let rule_node = form.value("the name of a rule")?;
    let rule = rule_node.as_string()?;
    let node = form.value("error, warning or off")?;
    let word = node.as_atom()?;
    let known = LEVELS.iter().find(|(_, name)| *name == word);
    let Some((level, _)) = known else {
        return Err(node.error("a rule is one of error, warning, off"));
    };
    match levels.insert(rule, *level) {
        Some(_) => Err(rule_node.error("this rule is there twice")),
        None => Ok(()),
    }
}

pub(super) fn level_nodes(levels: &Levels) -> impl Iterator<Item = Node<'_>> {
    levels.iter().map(|(rule, level)| {
        let word = LEVELS.iter().find(|(known, _)| known == level);
        let word = word.map_or("off", |(_, word)| word);
        Node::list("level", [Node::string(rule), Node::atom(word)])
    })
}

/// Reads an exception after its ID.
pub(super) fn read_exception(form: &mut Form) -> Result<Exception, ParseError> {
    let about = form.values(":about").map_or(&[][..], |(_, nodes)| nodes);
    Ok(Exception {
        rule: form.required_string(":rule")?,
        about: (about.iter().map(Node::as_id)).collect::<Result<BTreeSet<_>, _>>()?,
        says: form.required_string(":says")?,
        note: form.optional_string(":note")?.unwrap_or_default(),
    })
}

/// Writes what [`read_exception`] reads.
pub(super) fn exception_parts(exception: &Exception) -> Vec<Node<'_>> {
    let mut parts = vec![Node::atom(":rule"), Node::string(&exception.rule)];
    if !exception.about.is_empty() {
        let ids = exception.about.iter();
        parts.push(Node::atom(":about"));
        parts.extend(ids.map(|id| Node::string(id.to_string())));
    }
    parts.extend([Node::atom(":says"), Node::string(&exception.says)]);
    if !exception.note.is_empty() {
        parts.extend([Node::atom(":note"), Node::string(&exception.note)]);
    }
    parts
}
