//! These tests never let a data sheet be opened: they either only print where
//! it is, or name one that `nova` refuses to open.

mod common;

use common::TempDir;

/// A folder with a symbol library of one part, `mine/R`, with these links.
fn library(links: &[&str]) -> TempDir {
    let dir = TempDir::new();
    let links: String = (links.iter())
        .map(|target| format!(" (link :datasheet \"{target}\")"))
        .collect();
    let text = format!("(symbols \"mine\"\n  (format 1)\n  (symbol \"R\"{links}))\n");
    dir.write("lib/mine.nva_sym", &text);
    dir
}

#[test]
fn prints_addresses_and_the_full_path_of_files() {
    let dir = library(&["https://example.com/r.pdf", "docs/r.pdf"]);
    let run = dir.nova(&["lib", "datasheet", "mine/R", "lib", "--print"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{}", run.stdout);
    assert_eq!(lines[0], "https://example.com/r.pdf");
    let file = std::path::Path::new(lines[1]);
    assert!(file.is_absolute(), "{}", lines[1]);
    assert!(file.ends_with("lib/docs/r.pdf"), "{}", lines[1]);
}

#[test]
fn opens_documents_only() {
    // A library from someone else must not be able to start a program.
    for name in ["run.command", "setup.sh", "noextension"] {
        let dir = library(&[name]);
        dir.write(&format!("lib/{name}"), "echo no\n");
        let run = dir.nova(&["lib", "datasheet", "mine/R", "lib"]);
        assert_eq!(run.code, 2, "{name}: {}", run.stdout);
        assert!(run.stderr.contains("not opening"), "{}", run.stderr);
    }
}

#[cfg(unix)]
#[test]
fn a_link_named_as_a_document_does_not_open_what_it_leads_to() {
    let dir = library(&["r.pdf"]);
    dir.write("lib/run.command", "echo no\n");
    std::os::unix::fs::symlink(dir.path("lib/run.command"), dir.path("lib/r.pdf")).unwrap();
    let run = dir.nova(&["lib", "datasheet", "mine/R", "lib"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("not opening"), "{}", run.stderr);
}

#[test]
fn a_folder_is_not_a_document() {
    let dir = library(&["app.pdf"]);
    dir.write("lib/app.pdf/inside", "");
    let run = dir.nova(&["lib", "datasheet", "mine/R", "lib"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("not opening"), "{}", run.stderr);
}

#[test]
fn a_file_that_is_not_there_is_an_error() {
    let run = library(&["gone.pdf"]).nova(&["lib", "datasheet", "mine/R", "lib"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("gone.pdf"), "{}", run.stderr);
}

#[test]
fn a_part_without_a_data_sheet_is_an_error() {
    let run = library(&[]).nova(&["lib", "datasheet", "mine/R", "lib", "--print"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("no data sheet"), "{}", run.stderr);
}
