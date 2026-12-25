//! `nova diff`: what changed in a design.

use std::path::Path;

use nova_core::{Board, Change, ChangeKind, Schematic, diff_boards, diff_schematics};
use nova_parser::parser::check_parse::FileKind;
use nova_parser::parser::pcb_parser::parse_pcb_str;
use nova_parser::parser::prj_parser::parse_prj_str;
use nova_parser::parser::project::{join_sheets, listed_variants, project_file, sheet_files};
use nova_parser::parser::sch_parser::parse_sch_str;
use serde_json::{Value, json};

use crate::git::{git, git_text, is_repository};
use crate::{Outcome, count};

/// The documents of a design at one time.
#[derive(Default)]
struct Design {
    schematic: Schematic,
    board: Board,
}

/// Compares two files, two revisions, or a revision with the files as they
/// are.
pub(crate) fn run(old: Option<&str>, new: Option<&str>, path: &Path) -> Result<Outcome, String> {
    let (old, new) = match (old.map(Path::new), new.map(Path::new)) {
        (Some(old), Some(new)) if old.is_file() && new.is_file() => read_files(old, new)?,
        _ => read_revisions(old, new, path)?,
    };
    let documents = [
        ("schematic", diff_schematics(&old.schematic, &new.schematic)),
        ("board", diff_boards(&old.board, &new.board)),
    ];

    let mut lines = Vec::new();
    let mut json = Vec::new();
    for (document, changes) in &documents {
        if !changes.is_empty() {
            lines.push(format!("{document}:"));
        }
        lines.extend(changes.iter().map(|change| format!("  {change}")));
        json.extend(changes.iter().map(|change| change_json(document, change)));
    }
    Ok(Outcome {
        summary: match json.len() {
            0 => "no changes".to_string(),
            found => count(found, "change"),
        },
        lines,
        json: json!({ "changes": json }),
        found: false,
    })
}

fn change_json(document: &str, change: &Change) -> Value {
    let kind = match change.kind {
        ChangeKind::Added => "added",
        ChangeKind::Removed => "removed",
        ChangeKind::Changed => "changed",
    };
    let properties: Vec<Value> = (change.properties.iter())
        .map(|property| json!({ "name": property.name, "old": property.old, "new": property.new }))
        .collect();
    json!({
        "document": document,
        "kind": kind,
        "id": change.id.map(|id| id.to_string()),
        "name": change.name,
        "properties": properties,
    })
}

fn read_files(old: &Path, new: &Path) -> Result<(Design, Design), String> {
    let kinds = (FileKind::from_path(old), FileKind::from_path(new));
    let kind = match kinds {
        (Some(old), Some(new)) if old == new => old,
        _ => {
            let (old, new) = (old.display(), new.display());
            return Err(format!("{old} and {new} are not of one kind"));
        }
    };
    let read = |path: &Path| {
        let name = path.display();
        let text = std::fs::read_to_string(path).map_err(|error| format!("{name}: {error}"))?;
        let mut design = Design::default();
        match kind {
            FileKind::Schematic => design.schematic = schematic(&name.to_string(), &text)?,
            FileKind::Board => design.board = board(&name.to_string(), &text)?,
            _ => return Err(format!("{name}: only schematics and boards are compared")),
        }
        Ok(design)
    };
    Ok((read(old)?, read(new)?))
}

/// Reads the project at two revisions. Without `new` it is the files as they
/// are, and without `old` the last commit.
fn read_revisions(
    old: Option<&str>,
    new: Option<&str>,
    path: &Path,
) -> Result<(Design, Design), String> {
    let manifest = project_file(path).map_err(|error| error.to_string())?;
    let folder = match manifest.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let name = manifest.file_name().unwrap_or_default().to_string_lossy();
    if !is_repository(folder)? {
        return Err(format!("{}: not in a git repository", path.display()));
    }
    let at_revision = |name_of: &str| {
        let commit = commit(folder, name_of)?;
        design(&name, |file| file_at(folder, &commit, file))
    };
    let old = match old {
        Some(old) => at_revision(old)?,
        None => at_revision("HEAD")?,
    };
    let new = match new {
        Some(new) => at_revision(new)?,
        None => design(&name, |file| {
            let file = folder.join(file);
            let text = std::fs::read_to_string(&file);
            text.map(Some)
                .map_err(|error| format!("{}: {error}", file.display()))
        })?,
    };
    Ok((old, new))
}

/// The full name of the commit that a revision is.
fn commit(folder: &Path, revision: &str) -> Result<String, String> {
    // Git would take it as an option. No branch or tag begins like this.
    if !revision.starts_with('-') {
        let name = format!("{revision}^{{commit}}");
        let found = git(folder, &["rev-parse", "--verify", "--quiet", &name])?;
        if found.status.success() {
            return Ok(String::from_utf8_lossy(&found.stdout).trim().to_string());
        }
    }
    Err(match revision {
        "HEAD" => "there is no commit to compare with yet".to_string(),
        _ => format!("there is no revision \"{revision}\""),
    })
}

/// A file as it was in a commit, or `None` if it was not there. Its path is
/// relative to the folder.
fn file_at(folder: &Path, commit: &str, file: &str) -> Result<Option<String>, String> {
    if git_text(folder, &["ls-tree", "-z", commit, "--", file])?.is_empty() {
        return Ok(None);
    }
    git_text(folder, &["show", &format!("{commit}:./{file}")]).map(Some)
}

/// Reads the documents that the project file `manifest` names. What is not
/// there is empty.
fn design(
    manifest: &str,
    read: impl Fn(&str) -> Result<Option<String>, String>,
) -> Result<Design, String> {
    let Some(text) = read(manifest)? else {
        return Ok(Design::default());
    };
    let project = parse_prj_str(&text).map_err(|error| format!("{manifest}: {error}"))?;
    let documents = &project.documents;
    let read = |path: &Path| {
        // Git wants `/` on every system. The path is taken apart by the rules
        // of this one: elsewhere than on Windows a `\` is a letter of a name,
        // and must not become a separator that was never checked.
        let path = path.strip_prefix(".").unwrap_or(path);
        let names: Vec<_> = (path.components())
            .map(|name| name.as_os_str().to_string_lossy())
            .collect();
        let path = names.join("/");
        read(&path).map(|text| text.map(|text| (path, text)))
    };
    let mut design = Design::default();
    let mut pages = Vec::new();
    for file in sheet_files(documents) {
        if let Some((path, text)) = read(Path::new(&file))? {
            pages.push((file, schematic(&path, &text)?));
        }
    }
    if !pages.is_empty() {
        let (mut schematic, wrong) = join_sheets(pages);
        schematic.variants = listed_variants(&project);
        if let Some((file, why)) = wrong.first() {
            return Err(format!("{file}: {why}"));
        }
        design.schematic = schematic;
    }
    if let Some((path, text)) = read(&documents.board)? {
        design.board = board(&path, &text)?;
    }
    Ok(design)
}

fn schematic(name: &str, text: &str) -> Result<Schematic, String> {
    parse_sch_str(text).map_err(|error| format!("{name}: {error}"))
}

fn board(name: &str, text: &str) -> Result<Board, String> {
    parse_pcb_str(text).map_err(|error| format!("{name}: {error}"))
}
