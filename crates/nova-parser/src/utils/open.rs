//! Showing a linked document, such as a data sheet, without running it.

use std::path::Path;
use std::process::Command;

use crate::utils::path::is_url;

/// The kinds of files that are opened, and no others: a library may come from
/// someone else.
const PICTURES: [&str; 4] = ["pdf", "png", "jpg", "jpeg"];
const TEXTS: [&str; 2] = ["txt", "md"];

/// Where a link leads: the web address, or the full path of the file, which is
/// written relative to the folder of its library.
///
/// # Errors
///
/// Returns an error if the full path cannot be made.
pub fn link_location(target: &str, folder: &Path) -> Result<String, String> {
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

/// Whether [`open_document`] would show `target`: a web address, or a picture,
/// PDF or text file that is there.
///
/// # Errors
///
/// Returns why not: a library may come from someone else, so programs and
/// other files are not opened.
pub fn check_document(target: &str) -> Result<(), String> {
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
        "not opening {target}: only {}, {} files are opened",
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

/// Shows a web address or document with the program of the system.
///
/// # Errors
///
/// Returns the error of [`check_document`], or why no program could show it.
pub fn open_document(target: &str) -> Result<(), String> {
    check_document(target)?;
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
    use super::{open_document, viewer};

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

    #[test]
    fn a_program_is_not_opened() {
        let error = open_document(env!("CARGO_MANIFEST_DIR")).unwrap_err();
        assert!(error.contains("not opening"), "{error}");
    }
}
