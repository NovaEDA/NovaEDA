//! `nova lib datasheet`: opening the data sheet of a part.

use std::path::Path;
use std::process::Command;

use nova_core::LinkKind;
use nova_parser::utils::path::is_url;
use serde_json::json;

use super::Catalog;
use crate::Outcome;

/// The kinds of files that are opened. A library may come from someone else,
/// and the system would run a file of another kind as a program.
const DOCUMENTS: [&str; 6] = ["pdf", "txt", "md", "png", "jpg", "jpeg"];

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
            targets.push(location(&link.target, folder)?);
        }
    }
    if targets.is_empty() {
        return Err(format!("{name} has no data sheet"));
    }

    let mut opened = None;
    if !print {
        let mut refused = Vec::new();
        let target = (targets.iter())
            .find(|target| can_open(target).map_err(|why| refused.push(why)).is_ok())
            .ok_or_else(|| refused.join("\n"))?;
        open_with_system(target)?;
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

/// Where a link leads: the web address, or the full path of the file, which is
/// written relative to the folder of its library.
fn location(target: &str, folder: &Path) -> Result<String, String> {
    if is_url(target) {
        return Ok(target.to_string());
    }
    std::path::absolute(folder.join(target))
        .map(|path| path.display().to_string())
        .map_err(|error| format!("{target}: {error}"))
}

fn can_open(target: &str) -> Result<(), String> {
    if is_url(target) {
        return Ok(());
    }
    let path = Path::new(target);
    let real = path
        .canonicalize()
        .map_err(|error| format!("{target}: {error}"))?;
    let is_document = |path: &Path| {
        path.extension().is_some_and(|extension| {
            DOCUMENTS
                .iter()
                .any(|kind| extension.eq_ignore_ascii_case(kind))
        })
    };
    // Both names, as a link may lead from a document to a program.
    if real.is_file() && is_document(path) && is_document(&real) {
        return Ok(());
    }
    Err(format!(
        "not opening {target}: only {} files are opened (--print shows where it is)",
        DOCUMENTS.join(", ")
    ))
}

fn open_with_system(target: &str) -> Result<(), String> {
    let program = match std::env::consts::OS {
        "macos" => "open",
        "windows" => "explorer",
        _ => "xdg-open",
    };
    let status = Command::new(program)
        .arg(target)
        .status()
        .map_err(|error| format!("{program}: {error}"))?;
    // `explorer` does not tell of success through its exit code.
    if !status.success() && program != "explorer" {
        return Err(format!("{program} could not open {target}"));
    }
    Ok(())
}
