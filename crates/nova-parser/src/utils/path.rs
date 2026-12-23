//! Checks and conversions for names, paths and links.
//!
//! None of these functions touches the file system: they only look at the
//! text of a path. Symbolic links are therefore not followed, and the paths
//! do not have to exist.

use std::path::{Component, Path};

/// Whether `name` can be used as the name of a single file.
///
/// Use it before building a file name from something the user typed, such as
/// a project name. It rejects names that are empty or only spaces, `.` and
/// `..`, and names that contain `/`, `\` or a NUL character. Other Unicode
/// text, including Korean, is accepted.
///
/// It does not check names that only some systems forbid, such as `CON` or
/// `:` on Windows.
///
/// # Examples
///
/// ```
/// use nova_parser::utils::path::is_valid_file_name;
///
/// assert!(is_valid_file_name("blink"));
/// assert!(!is_valid_file_name("../blink"));
/// ```
pub fn is_valid_file_name(name: &str) -> bool {
    !name.trim().is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

/// Whether `path` names something inside the folder it is relative to.
///
/// The path must be relative and must never use `..`, even if it would come
/// back inside (`a/../b` is rejected). A leading `./` is allowed. An empty
/// path or `.` names nothing and is rejected.
///
/// Use it for paths read from a file, so that a project cannot make the
/// program read or write somewhere else.
///
/// # Examples
///
/// ```
/// use std::path::Path;
/// use nova_parser::utils::path::is_inside_folder;
///
/// assert!(is_inside_folder(Path::new("./demo.nva_sch")));
/// assert!(!is_inside_folder(Path::new("../other/demo.nva_sch")));
/// ```
pub fn is_inside_folder(path: &Path) -> bool {
    path.components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        && path.components().any(|c| matches!(c, Component::Normal(_)))
}

/// Whether `link` is a web address: it starts with `http://` or `https://`.
///
/// A `link` entry of a symbol is either a web address, stored as it is, or a
/// file path, stored relative. Other schemes such as `file:` are not web
/// addresses. The scheme may be written in any case.
///
/// # Examples
///
/// ```
/// use nova_parser::utils::path::is_url;
///
/// assert!(is_url("https://example.com/r0603.pdf"));
/// assert!(!is_url("docs/r0603.pdf"));
/// ```
pub fn is_url(link: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        link.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

/// Whether a file path stored in a Nova file is absolute, which is not
/// allowed.
///
/// A link is absolute if it starts with `/` or `\`, or with a drive letter
/// such as `C:`. The check gives the same answer on every system, unlike
/// [`Path::is_absolute`], which does not know drive letters on macOS. A file
/// written on Windows is therefore judged the same everywhere.
///
/// `C:file.pdf` also counts, as it depends on the drive and not on the folder
/// of the Nova file. Web addresses are not absolute paths; check them with
/// [`is_url`].
///
/// # Examples
///
/// ```
/// use nova_parser::utils::path::is_absolute_link;
///
/// assert!(is_absolute_link("/Users/me/r.pdf"));
/// assert!(is_absolute_link(r"C:\docs\r.pdf"));
/// assert!(!is_absolute_link("../docs/r.pdf"));
/// ```
pub fn is_absolute_link(link: &str) -> bool {
    let has_drive = matches!(link.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    has_drive || link.starts_with(['/', '\\'])
}

/// Checks a file path written in a Nova file: it must be relative and use
/// `/`. The error says what is wrong.
pub(crate) fn check_stored_path(path: &str) -> Result<(), &'static str> {
    if path.is_empty() {
        return Err("the path is empty");
    }
    if is_absolute_link(path) {
        return Err("absolute paths are not allowed; write the path relative to this file");
    }
    if path.contains('\\') {
        return Err("use `/` in paths");
    }
    // `file:…` and other schemes are not paths.
    if path
        .split('/')
        .next()
        .is_some_and(|first| first.contains(':'))
    {
        return Err("only relative paths and http or https addresses are allowed");
    }
    Ok(())
}

/// Rewrites `target` as a path relative to the folder `base`.
///
/// Nova files store file paths only in relative form, with `/` between the
/// parts on every system. Use this when the user picks a file.
///
/// `target` and `base` must both be absolute, or both be relative to the same
/// folder. `.` and `..` are resolved first. The result is `"."` if both name
/// the same folder.
///
/// Returns `None` if there is no relative path:
///
/// - one is absolute and the other is not,
/// - they are on different Windows drives,
/// - `base` starts above the common folder with `..`, so the folder names
///   needed to come back are unknown, or
/// - a part is not valid Unicode.
///
/// The comparison is case-sensitive.
///
/// # Examples
///
/// ```
/// use std::path::Path;
/// use nova_parser::utils::path::relative_path;
///
/// let link = relative_path(Path::new("/p/docs/r.pdf"), Path::new("/p/lib"));
/// assert_eq!(link.as_deref(), Some("../docs/r.pdf"));
/// ```
pub fn relative_path(target: &Path, base: &Path) -> Option<String> {
    if target.has_root() != base.has_root() {
        return None;
    }
    let target = normalize(target);
    let base = normalize(base);
    let common = target.iter().zip(&base).take_while(|(a, b)| a == b).count();

    let mut parts = Vec::new();
    for component in &base[common..] {
        match component {
            Component::Normal(_) => parts.push(".."),
            // A different drive or root, or a `..` that cannot be undone.
            _ => return None,
        }
    }
    for component in &target[common..] {
        match component {
            Component::Prefix(_) | Component::RootDir => return None,
            other => parts.push(other.as_os_str().to_str()?),
        }
    }

    if parts.is_empty() {
        Some(".".to_string())
    } else {
        Some(parts.join("/"))
    }
}

/// Resolves `.` and `..` by looking at the text only.
fn normalize(path: &Path) -> Vec<Component<'_>> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match parts.last() {
                Some(Component::Normal(_)) => {
                    parts.pop();
                }
                // The parent of the root is the root.
                Some(Component::RootDir) => {}
                _ => parts.push(component),
            },
            other => parts.push(other),
        }
    }
    parts
}
