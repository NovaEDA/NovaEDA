//! Rules that are about something that is not there.

use nova_core::{NetClass, Which, is_name_like};

use super::{Check, Fault, Rule};

/// The nets, pairs, classes, parts and areas that custom rules name, but that the
/// board does not have.
pub(super) fn unknown(check: &Check) -> Vec<Fault> {
    let board = check.board;
    let nets: Vec<&str> = check.metal.nets.iter().map(|net| &**net).collect();
    let pairs = check.metal.demands().pairs().iter();
    let pairs: Vec<&str> = pairs.map(|pair| &*pair.name).collect();
    let classes = board.rules.classes.iter();
    let classes: Vec<&str> = classes.map(|NetClass { name, .. }| &**name).collect();
    let parts = board.parts.values();
    let parts: Vec<&str> = parts.map(|part| &*part.reference).collect();
    let areas = board.keepouts.values().map(|area| &*area.name);
    let areas: Vec<&str> = areas.filter(|name| !name.is_empty()).collect();
    let mut faults = Vec::new();
    for (number, rule) in board.rules.custom.iter().enumerate() {
        for Which {
            nets: of_nets,
            pairs: of_pairs,
            classes: of_classes,
            parts: of_parts,
            areas: of_areas,
            ..
        } in [&rule.one, &rule.other]
        {
            for (what, wanted, known) in [
                ("net", of_nets, &nets),
                ("pair", of_pairs, &pairs),
                ("class", of_classes, &classes),
                ("part", of_parts, &parts),
                ("area", of_areas, &areas),
            ] {
                for name in wanted {
                    let name = name.strip_prefix('!').unwrap_or(name);
                    let is_known = known.iter().any(|known| is_name_like(name, known))
                        || (what == "part" && name.contains('.') && has_pad(check, name));
                    if name == "*" || is_known {
                        continue;
                    }
                    let rule = check.rule_name(number);
                    let message =
                        format!("The rule {rule} is about the {what} {name}, which is not there");
                    faults.push(Fault::new(Rule::UnknownName, message));
                }
            }
        }
    }
    faults
}

/// Whether there is a pad such as `U1.3`.
fn has_pad(check: &Check, name: &str) -> bool {
    let project = check.project;
    project.board.parts.values().any(|part| {
        let footprint = part.footprint.as_deref();
        let footprint = footprint.and_then(|name| project.libraries.footprint(name));
        let mut lands = footprint.into_iter().flat_map(|footprint| &footprint.lands);
        lands.any(|land| {
            let pad = format!("{}.{}", part.reference, land.number);
            is_name_like(name, &pad)
        })
    })
}
