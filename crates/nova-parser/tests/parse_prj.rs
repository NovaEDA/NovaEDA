use std::fs;
use std::path::{Path, PathBuf};

use nova_parser::parser::prj_parser::{ProjectError, parse_prj};
use uuid::Uuid;

const EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../example/files/demo.nva_prj"
);

const VALID: &str = r#"
format_version = "1.0.0"

[project]
id = "550e8400-e29b-41d4-a716-446655440000"
name = "demo"
version = "0.1.0"
license = "MIT"

[settings]
coordinate_resolution = "1nm"
language = "en-US"

[documents]
main-schematic = "./demo-sch.nva_sch"
board = "./demo-pcb.nva_pcb"

[libraries]
"#;

/// Writes `text` to a fresh project file and parses it.
fn parse(text: &str) -> Result<String, ProjectError> {
    let dir = std::env::temp_dir().join(format!("nova-{}", Uuid::new_v4()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("demo.nva_prj");
    fs::write(&path, text).unwrap();
    let result = parse_prj(&path).map(|p| p.manifest().project.name.clone());
    fs::remove_dir_all(&dir).unwrap();
    result
}

fn with(from: &str, to: &str) -> String {
    assert!(VALID.contains(from), "{from}");
    VALID.replace(from, to)
}

#[test]
fn parses_the_example_project() {
    let project = parse_prj(EXAMPLE).unwrap();
    assert_eq!(project.manifest().project.name, "demo");
    assert_eq!(project.manifest_path(), Path::new(EXAMPLE));
    assert_eq!(project.root(), PathBuf::from(EXAMPLE).parent().unwrap());
    assert!(!project.is_dirty());
}

#[test]
fn missing_file_is_an_io_error() {
    assert!(matches!(
        parse_prj("no/such.nva_prj"),
        Err(ProjectError::Io(_))
    ));
}

#[test]
fn broken_toml_is_a_parse_error() {
    assert!(matches!(parse("name = "), Err(ProjectError::Parse(_))));
    assert!(matches!(
        parse(&with("license = \"MIT\"", "")),
        Err(ProjectError::Parse(_))
    ));
}

#[test]
fn newer_format_is_unsupported_even_if_its_layout_changed() {
    for text in [
        with("\"1.0.0\"", "\"2.0.0\""),
        "format_version = \"2.0.0\"".to_string(),
    ] {
        match parse(&text) {
            Err(ProjectError::UnsupportedVersion(v)) => assert_eq!(v.major, 2),
            other => panic!("{other:?}"),
        }
    }
    assert!(parse(&with("\"1.0.0\"", "\"1.4.0\"")).is_ok());
}

#[test]
fn rejects_document_paths_outside_the_project() {
    for bad in [
        "../x.nva_sch",
        "a/../../x.nva_sch",
        "/tmp/x.nva_sch",
        "",
        ".",
    ] {
        let main = with("./demo-sch.nva_sch", bad);
        let board = with("./demo-pcb.nva_pcb", bad);
        let extra = with(
            "[documents]",
            &format!("[documents]\nschematics = [\"{bad}\"]"),
        );
        for text in [main, board, extra] {
            assert!(
                matches!(parse(&text), Err(ProjectError::InvalidManifest(_))),
                "{bad:?}"
            );
        }
    }
}

#[test]
fn rejects_names_that_cannot_be_file_names() {
    for bad in ["", "  ", ".", "..", "a/b", "a\\\\b"] {
        let text = with("name = \"demo\"", &format!("name = \"{bad}\""));
        assert!(
            matches!(parse(&text), Err(ProjectError::InvalidManifest(_))),
            "{bad:?}"
        );
    }
    assert_eq!(
        parse(&with("name = \"demo\"", "name = \"mi diseño\"")).unwrap(),
        "mi diseño"
    );
}
