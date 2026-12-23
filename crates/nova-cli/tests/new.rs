mod common;

use common::TempDir;
use nova_parser::parser::project::open_project;

#[test]
fn creates_a_project_that_can_be_opened() {
    let dir = TempDir::new();
    let run = dir.nova(&["new", "blink"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "created blink\n");

    for file in ["blink.nva_prj", "blink.nva_sch", "blink.nva_pcb"] {
        assert!(dir.path("blink").join(file).is_file(), "{file}");
    }
    assert!(dir.path("blink/lib").is_dir());
    assert!(dir.path("blink/.git").is_dir());
    assert!(dir.path("blink/.gitignore").is_file());
    assert!(dir.path("blink/.gitattributes").is_file());
    let opened = open_project(dir.path("blink")).unwrap();
    assert_eq!(opened.project.name, "blink");
}

#[test]
fn can_leave_git_out() {
    let dir = TempDir::new();
    let run = dir.nova(&["new", "blink", "--no-git", "--quiet"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "");
    assert!(dir.path("blink/blink.nva_prj").is_file());
    assert!(!dir.path("blink/.git").exists());
    assert!(!dir.path("blink/.gitignore").exists());
}

#[test]
fn does_not_touch_what_is_there() {
    let dir = TempDir::new();
    dir.write("blink/notes.txt", "mine");
    let run = dir.nova(&["new", "blink"]);
    assert_eq!(run.code, 2);
    assert_eq!(run.stderr, "error: blink already exists\n");
    assert!(!dir.path("blink/blink.nva_prj").exists());
    assert_eq!(dir.read("blink/notes.txt"), "mine");
}

#[test]
fn refuses_names_that_are_not_file_names() {
    let dir = TempDir::new();
    for name in ["", ".", "..", "a/b", "../blink"] {
        let run = dir.nova(&["new", name]);
        assert_eq!(run.code, 2, "{name:?}");
        let why = "cannot be used as a project name";
        assert!(run.stderr.contains(why), "{name:?} {}", run.stderr);
    }
    assert!(dir.entries().is_empty());
}

#[test]
fn takes_any_letters_and_spaces() {
    let dir = TempDir::new();
    let name = "my \u{D68C}\u{B85C}";
    let run = dir.nova(&["new", name, "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(json["name"], name);
    assert_eq!(json["git"], true);
    assert_eq!(open_project(dir.path(name)).unwrap().project.name, name);
}

#[test]
fn a_new_project_has_the_default_symbols() {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    assert!(
        dir.read("blink/lib/std.nva_sym")
            .starts_with("(symbols \"std\"")
    );
    let run = dir.nova(&["lib", "show", "std/Passive/R", "blink"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let run = dir.nova(&["check", "blink"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
}
