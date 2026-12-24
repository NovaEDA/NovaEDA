//! Reading what the copper of a board has to keep to.
//!
//! Since KiCad 6 it is in the `.kicad_pro` file of the project, and before
//! that it was in the board.

use nova_core::{NetClass, Rules};
use serde_json::Value;

use super::names::board_net_name;
use super::{children, find, word};
use crate::import::build::{clean, length};
use crate::parser::sexpr::{Node, ParseError};

/// Reads the text of a `.kicad_pro` file. Returns `None` if it is none.
pub(super) fn read(text: &str) -> Option<Rules> {
    let project: Value = serde_json::from_str(text).ok()?;
    let mut rules = Rules::default();
    let listed = &project["board"]["design_settings"]["rules"];
    let limits = &mut rules.limits;
    for (name, limit) in [
        ("min_clearance", &mut limits.clearance),
        ("min_track_width", &mut limits.width),
        ("min_via_diameter", &mut limits.via),
        ("min_through_hole_diameter", &mut limits.drill),
        ("min_via_annular_width", &mut limits.ring),
        ("min_hole_to_hole", &mut limits.hole_gap),
        ("min_hole_clearance", &mut limits.hole_clearance),
        ("min_copper_edge_clearance", &mut limits.edge_clearance),
    ] {
        *limit = size(&listed[name]).unwrap_or(*limit);
    }

    let settings = &project["net_settings"];
    let mut listed: Vec<&Value> = settings["classes"].as_array()?.iter().collect();
    listed.sort_by_key(|class| class["priority"].as_i64().unwrap_or(i64::MAX));
    let name = |class: &Value| clean(class["name"].as_str().unwrap_or_default());
    // The other classes have what they do not say from the default one.
    let (usual, others): (Vec<&Value>, Vec<&Value>) =
        listed.iter().partition(|class| name(class) == DEFAULT);
    for class in usual.into_iter().chain(others) {
        let mut sizes = rules.defaults;
        for (name, slot) in [
            ("clearance", &mut sizes.clearance),
            ("track_width", &mut sizes.width),
            ("via_diameter", &mut sizes.via),
            ("via_drill", &mut sizes.drill),
        ] {
            let found = size(&class[name]);
            // Only the clearance can be nothing.
            let found = found.filter(|size| *size > 0 || name == "clearance");
            *slot = found.unwrap_or(*slot);
        }
        if name(class) == DEFAULT {
            rules.defaults = sizes;
            continue;
        }
        let nets = class["nets"].as_array().into_iter().flatten();
        rules.classes.push(NetClass {
            name: name(class),
            nets: nets.filter_map(Value::as_str).map(board_net_name).collect(),
            sizes,
        });
    }

    let mut add = |class: &Value, net: &str| {
        let class = clean(class.as_str().unwrap_or_default());
        let found = rules.classes.iter_mut().find(|known| known.name == class);
        if let Some(found) = found {
            found.nets.push(board_net_name(net));
        }
    };
    for pattern in settings["netclass_patterns"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some(net) = pattern["pattern"].as_str() {
            add(&pattern["netclass"], net);
        }
    }
    let assigned = settings["netclass_assignments"].as_object();
    for (net, classes) in assigned.into_iter().flatten() {
        match classes.as_array() {
            Some(classes) => classes.iter().for_each(|class| add(class, net)),
            None => add(classes, net),
        }
    }
    Some(rules)
}

/// The class that has all nets of no other.
const DEFAULT: &str = "Default";

/// A length in nanometers, given as a number of millimeters.
fn size(value: &Value) -> Option<i64> {
    let size = value.as_f64()?;
    (0.0..1e6).contains(&size).then(|| length(size))
}

/// Reads the classes of a board, such as `(net_class Power "" (clearance 0.2)
/// (trace_width 0.5) (via_dia 0.8) (via_drill 0.4) (add_net "VCC"))`.
pub(super) fn add_classes<'n>(
    classes: impl Iterator<Item = &'n [Node<'n>]>,
    rules: &mut Rules,
) -> Result<(), ParseError> {
    for items in classes {
        let name = clean(items.first().and_then(word).unwrap_or_default());
        let mut sizes = rules.defaults;
        for (label, slot) in [
            ("clearance", &mut sizes.clearance),
            ("trace_width", &mut sizes.width),
            ("via_dia", &mut sizes.via),
            ("via_drill", &mut sizes.drill),
        ] {
            if let Some([size, ..]) = find(items, label) {
                let size = length(super::number(size)?);
                *slot = size.max(if label == "clearance" { 0 } else { 1 });
            }
        }
        if name == DEFAULT {
            rules.defaults = sizes;
            continue;
        }
        let nets = children(items, "add_net").filter_map(|(_, rest)| word(rest.first()?));
        rules.classes.push(NetClass {
            name,
            nets: nets.map(board_net_name).collect(),
            sizes,
        });
    }
    Ok(())
}
