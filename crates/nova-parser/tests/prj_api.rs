use std::fs;
use std::path::PathBuf;

use nova_parser::parser::prj_parser::*;
use uuid::Uuid;

/// A folder that is removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("nova-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A valid project file with comments and a hand-written style.
const TEXT: &str = r#"# top comment
format_version = "1.0.0"

# about the project
[project]
id = "550e8400-e29b-41d4-a716-446655440000"
name = "demo" # keep me
version = "0.1.0"
license = "MIT"

[settings]
coordinate_resolution = "1nm"
language = "en-US"

[documents]
main-schematic = "./demo.nva_sch"
board = "./demo.nva_pcb"

[libraries]

[dependencies]
kicad = "1.0.0" # spelled without ^
"#;

fn saved() -> (TempDir, PathBuf, Project) {
    let dir = TempDir::new();
    let path = dir.0.join("demo.nva_prj");
    fs::write(&path, TEXT).unwrap();
    let project = parse_prj(&path).unwrap();
    (dir, path, project)
}

fn invalid(from: &str, to: &str) -> bool {
    assert!(TEXT.contains(from), "{from}");
    matches!(
        parse_prj_str(&TEXT.replace(from, to)),
        Err(ProjectError::InvalidManifest(_))
    )
}

#[test]
fn parses_a_string_and_round_trips_through_serialize() {
    let manifest = parse_prj_str(TEXT).unwrap();
    assert_eq!(manifest.project.name, "demo");
    let text = serialize_prj(&manifest).unwrap();
    assert_eq!(parse_prj_str(&text).unwrap(), manifest);
    assert_eq!(serialize_prj(&manifest).unwrap(), text);
}

#[test]
fn only_format_major_one_is_supported() {
    for bad in ["0.9.0", "2.0.0"] {
        let text = TEXT.replace(
            "format_version = \"1.0.0\"",
            &format!("format_version = \"{bad}\""),
        );
        assert!(matches!(
            parse_prj_str(&text),
            Err(ProjectError::UnsupportedVersion(_))
        ));
        assert!(matches!(
            migrate_prj(&text),
            Err(ProjectError::UnsupportedVersion(_))
        ));
    }
    assert_eq!(migrate_prj(TEXT).unwrap(), TEXT);
}

#[test]
fn validate_checks_documents_and_dependencies() {
    assert!(validate_prj(&parse_prj_str(TEXT).unwrap()).is_ok());
    assert!(invalid("./demo.nva_sch", "./demo.txt"));
    assert!(invalid("./demo.nva_pcb", "./demo.nva_sch"));
    for bad in [
        "{}",
        "{ path = \"a\", git = \"u\" }",
        "{ version = \"1\", branch = \"main\" }",
        "{ git = \"u\", tag = \"v1\", rev = \"abc\" }",
    ] {
        assert!(
            invalid("\"1.0.0\" # spelled", &format!("{bad} # spelled")),
            "{bad}"
        );
    }
}

#[test]
fn saving_without_changes_leaves_the_file_alone() {
    let (_dir, path, mut project) = saved();
    save_prj(&mut project).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), TEXT);
}

#[test]
fn saving_changes_keeps_comments_and_untouched_spelling() {
    let (_dir, path, mut project) = saved();
    project.manifest_mut().project.name = "renamed".into();
    assert!(project.is_dirty());
    save_prj(&mut project).unwrap();
    assert!(!project.is_dirty());
    let expected = TEXT.replace("name = \"demo\" # keep me", "name = \"renamed\" # keep me");
    assert_eq!(fs::read_to_string(&path).unwrap(), expected);
}

#[test]
fn saving_adds_and_removes_entries() {
    let (_dir, path, mut project) = saved();
    let manifest = project.manifest_mut();
    manifest.dependencies.clear();
    manifest.libraries.symbols.push("lib/".into());
    save_prj(&mut project).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("# top comment\n") && !text.contains("kicad"));
    assert_eq!(&parse_prj_str(&text).unwrap(), project.manifest());
}

#[test]
fn save_rejects_an_invalid_project_and_keeps_the_file() {
    let (_dir, path, mut project) = saved();
    project.manifest_mut().project.name = "a/b".into();
    assert!(matches!(
        save_prj(&mut project),
        Err(ProjectError::InvalidManifest(_))
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), TEXT);
}

#[test]
fn save_does_not_overwrite_a_broken_file() {
    let (_dir, path, mut project) = saved();
    fs::write(&path, "name = ").unwrap();
    project.manifest_mut().project.name = "other".into();
    assert!(save_prj(&mut project).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "name = ");
}

#[test]
fn creates_a_project_that_can_be_parsed() {
    let dir = TempDir::new();
    let root = dir.0.join("blink");
    let created = create_prj(&root, "blink").unwrap();
    let parsed = parse_prj(root.join("blink.nva_prj")).unwrap();
    assert_eq!(parsed.manifest(), created.manifest());
    assert_eq!(
        fs::read_to_string(root.join("blink.nva_sch")).unwrap(),
        "(schematic\n  (format 1))\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("blink.nva_pcb")).unwrap(),
        "(board\n  (format 1))\n"
    );
    assert!(root.join("lib").is_dir());
}

#[test]
fn create_refuses_bad_names_and_existing_files() {
    let dir = TempDir::new();
    let root = dir.0.join("p");
    assert!(matches!(
        create_prj(&root, "../x"),
        Err(ProjectError::InvalidManifest(_))
    ));
    assert!(!root.exists());

    for existing in ["other.nva_prj", "blink.nva_sch", "blink.nva_pcb"] {
        let dir = TempDir::new();
        fs::write(dir.0.join(existing), "mine").unwrap();
        assert!(matches!(
            create_prj(&dir.0, "blink"),
            Err(ProjectError::Io(_))
        ));
        assert_eq!(fs::read_to_string(dir.0.join(existing)).unwrap(), "mine");
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    }
}

#[test]
fn saving_keeps_dates_in_extensions() {
    let (_dir, path, _) = saved();
    let text = format!("{TEXT}\n[extensions]\nmade = 2026-01-02T03:04:05Z\nlist = [1979-05-27]\n");
    fs::write(&path, &text).unwrap();
    let mut project = parse_prj(&path).unwrap();
    project.manifest_mut().project.name = "renamed".into();
    save_prj(&mut project).unwrap();
    let expected = text.replace("name = \"demo\"", "name = \"renamed\"");
    assert_eq!(fs::read_to_string(&path).unwrap(), expected);

    let newer = toml::Value::Datetime("2027-01-01".parse().unwrap());
    project
        .manifest_mut()
        .extensions
        .insert("made".into(), newer);
    save_prj(&mut project).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("made = 2027-01-01\n"), "{text}");
}

#[test]
fn saving_writes_a_path_that_only_differs_in_spelling() {
    let (_dir, path, mut project) = saved();
    project.manifest_mut().libraries.symbols = vec!["lib/".into()];
    save_prj(&mut project).unwrap();
    // `lib` and `lib/` compare equal as paths, but the file should follow.
    project.manifest_mut().libraries.symbols = vec!["lib".into()];
    save_prj(&mut project).unwrap();
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("symbols = [\"lib\"]")
    );
}
