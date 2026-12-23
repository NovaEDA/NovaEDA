//! `nova lib datasheet`: opening the data sheet of a part.

use std::path::Path;

use nova_core::LinkKind;
use nova_parser::utils::open::{check_document, link_location, open_document};
use serde_json::json;

use super::Catalog;
use crate::Outcome;

/// Opens the first data sheet of the part `name` that can be opened, or with
/// `print` set says where all of them are.
pub(crate) fn run(name: &str, path: &Path, print: bool) -> Result<Outcome, String> {
    let catalog = Catalog::load(path)?;
    let part = (catalog.parts.iter())
        .find(|part| part.name == name)
        .ok_or_else(|| format!("no part named {name:?}"))?;
    let folder = part.file.parent().unwrap_or(Path::new(""));
    let mut targets = Vec::new();
    for link in &part.info.links {
        if link.kind == LinkKind::Datasheet {
            targets.push(link_location(&link.target, folder)?);
        }
    }
    if targets.is_empty() {
        return Err(format!("{name} has no data sheet"));
    }

    let mut opened = None;
    if !print {
        let mut refused = Vec::new();
        let target = (targets.iter())
            .find(|target| {
                check_document(target)
                    .map_err(|why| refused.push(why))
                    .is_ok()
            })
            .ok_or_else(|| {
                format!(
                    "{}\n(--print shows where the data sheet is)",
                    refused.join("\n")
                )
            })?;
        open_document(target)?;
        opened = Some(target.clone());
    }

    Ok(Outcome {
        lines: if print { targets.clone() } else { Vec::new() },
        summary: (opened.iter())
            .map(|target| format!("opened {target}"))
            .collect(),
        json: json!({ "name": name, "datasheets": targets, "opened": opened }),
        found: false,
    })
}
