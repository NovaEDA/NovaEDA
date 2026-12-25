//! The rules of a board that are only for some of its copper and holes.

use std::collections::BTreeSet;

use nova_core::{CustomRule, Kind, Quantity, Span, Which};

use super::pcb_parser::{from_zero, layer, layer_parts};
use super::sexpr::{Form, Node, ParseError};

/// The labels of the kinds, nets, pairs, classes, parts and areas that a rule is for,
/// and of those that a distance is measured to.
const LABELS: [[&str; 6]; 2] = [
    [":kinds", ":nets", ":pairs", ":classes", ":parts", ":areas"],
    [
        ":to-kinds",
        ":to-nets",
        ":to-pairs",
        ":to-classes",
        ":to-parts",
        ":to-areas",
    ],
];

/// Reads what follows `(rule`.
pub(super) fn read(form: &mut Form) -> Result<CustomRule, ParseError> {
    let name = form.value("a name")?.as_string()?;
    let [one, other] = LABELS.map(|labels| which(form, labels));
    let layers = match form.values(":layers") {
        Some((_, nodes)) => nodes.iter().map(layer).collect::<Result<_, _>>()?,
        None => BTreeSet::new(),
    };
    let mut rule = CustomRule {
        name,
        one: one?,
        other: other?,
        layers,
        ..CustomRule::default()
    };
    for quantity in Quantity::ALL {
        let label = label(quantity);
        if let Some((node, values)) = form.values(&label) {
            rule.set(quantity, span(node, &label, values, quantity)?);
        }
    }
    Ok(rule)
}

/// How a quantity is written in a file.
fn label(quantity: Quantity) -> String {
    format!(":{}", quantity.name())
}

fn which(form: &mut Form, labels: [&str; 6]) -> Result<Which, ParseError> {
    let [kinds, others @ ..] = labels;
    let kinds = form.values(kinds).map_or(&[][..], |(_, nodes)| nodes);
    let kinds = kinds.iter().map(|node| {
        let word = node.as_atom()?;
        let known = Kind::ALL.into_iter().find(|kind| kind.name() == word);
        known.ok_or_else(|| {
            let words = Kind::ALL.map(Kind::name).join(", ");
            node.error(format!("a kind is one of {words}"))
        })
    });
    let kinds = kinds.collect::<Result<_, _>>()?;
    let mut names = |label| -> Result<Vec<String>, ParseError> {
        let nodes = form.values(label).map_or(&[][..], |(_, nodes)| nodes);
        nodes.iter().map(Node::as_string).collect()
    };
    let [nets, pairs, classes, parts, areas] = others.map(&mut names);
    Ok(Which {
        kinds,
        nets: nets?,
        pairs: pairs?,
        classes: classes?,
        parts: parts?,
        areas: areas?,
    })
}

/// What comes before the least, the usual and the most.
const WORDS: [&str; 3] = ["min", "usual", "max"];

/// Reads such as `min 0.1mm usual 0.2mm max 0.5mm`.
fn span(node: &Node, label: &str, values: &[Node], quantity: Quantity) -> Result<Span, ParseError> {
    let mut span = Span::default();
    for pair in values.chunks(2) {
        let word = pair[0].as_atom()?;
        let slot = match word {
            "min" => &mut span.least,
            "usual" => &mut span.usual,
            "max" => &mut span.most,
            _ => {
                let message = format!("`{label}` is followed by some of min, usual, max");
                return Err(pair[0].error(message));
            }
        };
        let known = WORDS.into_iter().zip(quantity.has());
        let known: Vec<&str> = known.filter(|(_, is)| *is).map(|(word, _)| word).collect();
        if !known.contains(&word) {
            let known = known.join("`, `");
            return Err(pair[0].error(format!("only `{known}` goes with `{label}`")));
        }
        let Some(length) = pair.get(1) else {
            return Err(pair[0].error(format!("`{word}` needs a length after it")));
        };
        let length = match word {
            "min" => from_zero(length)?,
            _ => length.as_positive_length()?,
        };
        if slot.replace(length).is_some() {
            return Err(pair[0].error(format!("`{word}` is given twice")));
        }
    }
    if span.is_empty() {
        return Err(node.error(format!("`{label}` needs a length")));
    }
    if !span.is_in_order() {
        return Err(node.error("the lengths are not in order"));
    }
    Ok(span)
}

/// The rule as it is written.
pub(super) fn node(rule: &CustomRule) -> Node<'_> {
    let mut parts = vec![Node::string(&rule.name)];
    for (labels, which) in LABELS.into_iter().zip([&rule.one, &rule.other]) {
        let [kinds, others @ ..] = labels;
        if !which.kinds.is_empty() {
            parts.push(Node::atom(kinds));
            parts.extend(which.kinds.iter().map(|kind| Node::atom(kind.name())));
        }
        let names = [
            &which.nets,
            &which.pairs,
            &which.classes,
            &which.parts,
            &which.areas,
        ];
        for (label, names) in others.into_iter().zip(names) {
            if !names.is_empty() {
                parts.push(Node::atom(label));
                parts.extend(names.iter().map(Node::string));
            }
        }
    }
    if !rule.layers.is_empty() {
        parts.extend(layer_parts(&rule.layers));
    }
    for (quantity, span) in &rule.values {
        parts.push(Node::atom(label(*quantity)));
        for (word, length) in span.named() {
            parts.extend([Node::atom(word), Node::length(length)]);
        }
    }
    Node::list("rule", parts)
}
