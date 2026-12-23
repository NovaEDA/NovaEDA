//! `nova git setup`: telling git to merge designs and to check files before a
//! commit.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::{add_lines, git, git_text, is_repository};
use crate::Outcome;

/// Has git merge these files with [`super::merge`]. In a copy of the
/// repository that is not set up, git merges them as text.
const ATTRIBUTES: &[&str] = &["*.nva_sch merge=nova", "*.nva_pcb merge=nova"];

/// How a hook that was written here begins.
const HOOK_START: &str = "#!/bin/sh\n# Written by `nova git setup`.\n";

/// What its last line ends with.
const HOOK_END: &str = " git hook pre-commit\n";

/// `nova git setup`
pub(crate) fn install() -> Result<Outcome, String> {
    let folder = repository()?;
    let nova = std::env::current_exe().map_err(|error| error.to_string())?;
    let nova = quoted(&nova.to_string_lossy());
    let driver = format!("{nova} git merge -- %O %A %B %P");
    let config = |name: &str, value: &str| git_text(folder, &["config", "--local", name, value]);
    config("merge.nova.name", "merge Nova designs by object")?;
    config("merge.nova.driver", &driver)?;
    add_lines(&folder.join(".gitattributes"), ATTRIBUTES)?;

    let hook = write_hook(folder, &format!("{HOOK_START}exec {nova}{HOOK_END}"))?;
    let mut lines = vec!["git merges schematics and boards by object".to_string()];
    let problem = match hook {
        Hook::Written => {
            lines.push("git checks Nova files before a commit".to_string());
            None
        }
        Hook::Kept(why) => {
            lines.push(format!("{why}; to check files before a commit, add to it:"));
            lines.push("  nova git hook pre-commit".to_string());
            Some(why)
        }
    };
    Ok(Outcome {
        lines,
        summary: String::new(),
        json: json!({ "merge": true, "hook": problem.is_none(), "problem": problem }),
        found: problem.is_some(),
    })
}

/// `nova git setup --remove`
pub(crate) fn remove() -> Result<Outcome, String> {
    let folder = repository()?;
    // It fails if there is nothing to remove, which is fine.
    git(
        folder,
        &["config", "--local", "--remove-section", "merge.nova"],
    )?;
    let hook = hook_file(folder)?;
    if std::fs::read_to_string(&hook).is_ok_and(|text| is_own_hook(&text)) {
        std::fs::remove_file(&hook).map_err(|error| format!("{}: {error}", hook.display()))?;
    }
    Ok(Outcome {
        lines: Vec::new(),
        summary: "git merges Nova files as text again and does not check them".to_string(),
        json: json!({ "merge": false, "hook": false }),
        found: false,
    })
}

/// The folder nova runs in, which must be in a repository.
fn repository() -> Result<&'static Path, String> {
    let folder = Path::new(".");
    if !is_repository(folder)? {
        return Err("not in a git repository; `nova git init` makes one".to_string());
    }
    Ok(folder)
}

enum Hook {
    Written,
    /// Another hook is there and stays. This says which.
    Kept(&'static str),
}

/// Writes the hook, unless there is one that was not written here.
fn write_hook(folder: &Path, text: &str) -> Result<Hook, String> {
    // Hooks in another folder may be those of other repositories as well.
    if git(folder, &["config", "core.hooksPath"])?.status.success() {
        return Ok(Hook::Kept("core.hooksPath names another folder for hooks"));
    }
    let file = hook_file(folder)?;
    let fail = |error| format!("{}: {error}", file.display());
    // Read as bytes: a hook can be any program.
    match std::fs::read(&file) {
        Ok(found) if !is_own_hook(&String::from_utf8_lossy(&found)) => {
            return Ok(Hook::Kept("there is a pre-commit hook already"));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(fail(error)),
    }
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(fail)?;
    }
    std::fs::write(&file, text).map_err(fail)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&file, permissions).map_err(fail)?;
    }
    Ok(Hook::Written)
}

fn hook_file(folder: &Path) -> Result<PathBuf, String> {
    let git_folder = git_text(folder, &["rev-parse", "--git-common-dir"])?;
    let git_folder = git_folder.trim_end_matches(['\r', '\n']);
    Ok(folder.join(git_folder).join("hooks").join("pre-commit"))
}

/// Whether a hook was written here and not changed since, except for where
/// `nova` is.
fn is_own_hook(text: &str) -> bool {
    text.strip_prefix(HOOK_START)
        .is_some_and(|rest| rest.ends_with(HOOK_END) && rest.lines().count() == 1)
}

/// A word that a shell takes as it is.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}
