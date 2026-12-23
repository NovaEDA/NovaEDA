//! `nova lib datasheet`: opening the data sheet of a part.

use std::path::Path;
use std::process::Command;

use nova_core::LinkKind;
use nova_parser::utils::path::is_url;
use serde_json::json;

use super::Catalog;
use crate::Outcome;

/// The kinds of files that are opened, and no others: a library may come from
/// someone else.
const PICTURES: [&str; 4] = ["pdf", "png", "jpg", "jpeg"];
const TEXTS: [&str; 2] = ["txt", "md"];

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

/// Whether the name ends in one of `kinds`, in any letter case.
fn has_kind(path: &Path, kinds: &[&str]) -> bool {
    path.extension()
        .is_some_and(|found| kinds.iter().any(|kind| found.eq_ignore_ascii_case(kind)))
}

fn can_open(target: &str) -> Result<(), String> {
    if is_url(target) {
        return Ok(());
    }
    let path = Path::new(target);
    let real = path
        .canonicalize()
        .map_err(|error| format!("{target}: {error}"))?;
    let is_document = |path: &Path| has_kind(path, &PICTURES) || has_kind(path, &TEXTS);
    // Both names, as a link may lead from a document to a program.
    if real.is_file() && is_document(path) && is_document(&real) {
        return Ok(());
    }
    Err(format!(
        "not opening {target}: only {}, {} files are opened (--print shows where it is)",
        PICTURES.join(", "),
        TEXTS.join(", ")
    ))
}

/// The program and arguments that show `target` without running it.
///
/// On a Mac a file can name the program that opens it, or be an alias for
/// another file, so local files are given to a viewer by name.
fn viewer(os: &str, target: &str) -> Result<Vec<String>, String> {
    let link = is_url(target);
    let odd = |found: char| found.is_control() || found.is_whitespace() || "\"\\".contains(found);
    if link && target.contains(odd) {
        return Err(format!("not opening {target:?}: not a proper web address"));
    }
    let command: &[&str] = match os {
        "macos" if link => &["open"],
        "macos" if has_kind(Path::new(target), &TEXTS) => &["open", "-t"],
        "macos" => &["open", "-a", "Preview"],
        // `explorer` reads more into what it is given than a file or address.
        "windows" => {
            return Err(format!(
                "opening is not supported on Windows yet; the data sheet is {target}"
            ));
        }
        _ => &["xdg-open"],
    };
    let words = command.iter().copied().chain([target]);
    Ok(words.map(str::to_string).collect())
}

fn open_with_system(target: &str) -> Result<(), String> {
    let command = viewer(std::env::consts::OS, target)?;
    let program = &command[0];
    let status = Command::new(program)
        .args(&command[1..])
        .status()
        .map_err(|error| format!("{program}: {error}"))?;
    if !status.success() {
        return Err(format!("{program} could not open {target}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::viewer;

    #[test]
    fn local_files_go_to_a_viewer_by_name() {
        for name in ["/p/r.pdf", "/p/r.png", "/p/r.JPG"] {
            assert_eq!(
                viewer("macos", name).unwrap(),
                ["open", "-a", "Preview", name]
            );
        }
        for name in ["/p/r.txt", "/p/r.md"] {
            assert_eq!(viewer("macos", name).unwrap(), ["open", "-t", name]);
        }
    }

    #[test]
    fn web_addresses_go_to_the_browser() {
        let address = "https://example.com/r.pdf";
        assert_eq!(viewer("macos", address).unwrap(), ["open", address]);
        assert_eq!(viewer("linux", address).unwrap(), ["xdg-open", address]);
    }

    #[test]
    fn refuses_odd_addresses_and_windows() {
        for address in [
            "https://example.com/a b",
            "https://example.com/\"",
            "https://example.com\\x",
            "https://example.com/\u{7}",
        ] {
            assert!(viewer("macos", address).is_err(), "{address:?}");
        }
        assert!(viewer("windows", "https://example.com").is_err());
    }
}
