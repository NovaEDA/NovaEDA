//! What is printed on the board, and the solder mask.

use std::collections::BTreeMap;

use nova_core::{InkShape, Layer, Side};

use super::edges::edge;
use super::{Check, Fault, Rule, SLACK};
use crate::copper::{Copper, figure_blobs};
use crate::shape::common;
use crate::{BoardItem, Film, Layers, Owner};

/// Pads of different nets with no solder mask between them, so that solder can
/// flow from one to the other.
pub(super) fn mask(check: &Check) -> Vec<Fault> {
    let metal = check.metal;
    let reach = check.limits.mask.max(0).saturating_mul(2);
    let mut faults = Vec::new();
    let is_land = |copper: &Copper| matches!(copper.owner, Owner::Land(..));
    for side in [Side::Top, Side::Bottom] {
        let layer = Layer::from(side);
        let layers = Layers::only(check.board, layer);
        let lands = metal.copper.iter().enumerate();
        for (number, one) in lands.filter(|(_, copper)| is_land(copper)) {
            if one.layers.common(layers).is_empty() {
                continue;
            }
            for other in metal.copper_near(&one.blob.area(), reach) {
                let two = &metal.copper[other];
                if other <= number
                    || !is_land(two)
                    || two.layers.common(layers).is_empty()
                    || check.belong_together(one, two)
                {
                    continue;
                }
                let gap = one.blob.gap(&two.blob);
                // Those that touch are worse than that.
                if gap.width > 0.0 && gap.width <= reach as f64 {
                    let (first, second) = (check.name(one.owner), check.name(two.owner));
                    let message = format!("No mask between: {first} and {second}");
                    let fault = Fault::new(Rule::MaskBridge, message).of([one.owner, two.owner]);
                    faults.push(fault.at(gap.at).on(Some(layer)));
                }
            }
        }
    }
    faults
}

/// What is printed on pads, where solder is to go, or over the edge.
pub(super) fn print(check: &Check) -> Vec<Fault> {
    let edge = edge(check);
    let mut faults = Vec::new();
    for side in [Side::Top, Side::Bottom] {
        let layer = Layer::from(side);
        let number = check.metal.layer_number(layer);
        // The pads that each thing is printed on, and whether it goes over the
        // edge.
        let mut on_pads: BTreeMap<BoardItem, Vec<&Copper>> = BTreeMap::new();
        let mut over_edge = BTreeMap::new();
        for mark in check.scene.on(Film::Ink(side)) {
            for blob in figure_blobs(&mark.mark.figure) {
                for number_of in check.metal.copper_near(&blob.area(), 0) {
                    let copper = &check.metal.copper[number_of];
                    let is_pad = matches!(copper.owner, Owner::Land(..));
                    if is_pad
                        && copper.layers.has(number)
                        && common(&copper.blob, &blob, SLACK).is_some()
                    {
                        let pads = on_pads.entry(mark.item).or_default();
                        if !pads.iter().any(|known| known.owner == copper.owner) {
                            pads.push(copper);
                        }
                    }
                }
                if let Some((_, _, at)) = edge.nearest(&blob, 0) {
                    over_edge.entry(mark.item).or_insert(at);
                }
            }
        }
        for (item, mut pads) in on_pads {
            pads.sort_by_key(|pad| pad.owner);
            let what = check.printed(item);
            let names: Vec<String> = pads.iter().map(|pad| check.name(pad.owner)).collect();
            let names = match &names[..] {
                [one] => one.clone(),
                [one, two] => format!("{one} and {two}"),
                [one, more @ ..] => format!("{one} and {} more", more.len()),
                [] => continue,
            };
            let mut fault = Fault::new(Rule::Print, format!("On pads: {what}, on {names}"));
            fault.items.push(item);
            let fault = fault.of(pads.iter().map(|pad| pad.owner));
            faults.push(fault.at(pads[0].blob.middle()).on(Some(layer)));
        }
        for (item, at) in over_edge {
            let message = format!("Over the edge: {}", check.printed(item));
            let mut fault = Fault::new(Rule::Print, message).at(at);
            fault.items.push(item);
            faults.push(fault.on(Some(layer)));
        }
    }
    faults
}

impl Check<'_> {
    /// What something that is printed is called.
    fn printed(&self, item: BoardItem) -> String {
        let board = self.board;
        let reference = |id| board.parts.get(id).map(|part| &part.reference);
        match &item {
            BoardItem::Caption(id) => {
                let name = reference(id).map_or("", String::as_str);
                format!("the reference of {name}")
            }
            BoardItem::Object(id) => match (reference(id), board.drawings.get(id)) {
                (Some(name), _) => format!("the print of {name}"),
                (None, Some(drawing)) => match &drawing.ink.shape {
                    InkShape::Text(text) => format!("the text {:?}", text.text),
                    _ => "a drawing".to_string(),
                },
                (None, None) if board.dimensions.contains_key(id) => "a dimension".to_string(),
                (None, None) => String::new(),
            },
            BoardItem::Outline => String::new(),
        }
    }
}
