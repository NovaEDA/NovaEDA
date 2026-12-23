mod common;

use common::TempDir;

#[test]
fn init_makes_a_folder_ready_for_git() {
    let dir = TempDir::new();
    let run = dir.nova(&["git", "init"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(dir.path(".git").is_dir());
    assert_eq!(dir.read(".gitignore"), "*.nva_lck\n*.tmp\n");
    let attributes = dir.read(".gitattributes");
    for kind in ["prj", "sch", "pcb", "sym", "fp", "mod"] {
        let line = format!("*.nva_{kind} text eol=lf\n");
        assert!(attributes.contains(&line), "{kind}");
    }
}

#[test]
fn init_keeps_what_is_there_and_can_be_run_again() {
    let dir = TempDir::new();
    // The last line has no newline.
    dir.write(".gitignore", "/output\n*.tmp");
    assert_eq!(dir.nova(&["git", "init"]).code, 0);
    assert_eq!(dir.read(".gitignore"), "/output\n*.tmp\n*.nva_lck\n");

    let attributes = dir.read(".gitattributes");
    let again = dir.nova(&["git", "init"]);
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert_eq!(again.stdout, "git is already set up\n");
    assert_eq!(dir.read(".gitignore"), "/output\n*.tmp\n*.nva_lck\n");
    assert_eq!(dir.read(".gitattributes"), attributes);
}

#[test]
fn init_inside_a_repository_does_not_make_another() {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["git", "init"]).code, 0);
    std::fs::create_dir(dir.path("inner")).unwrap();

    // `-C` runs the command in another folder.
    let run = dir.nova(&["-C", "inner", "git", "init"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!dir.path("inner/.git").exists());
    assert!(dir.path("inner/.gitignore").is_file());
}

#[test]
fn a_missing_folder_is_an_error() {
    let dir = TempDir::new();
    let run = dir.nova(&["-C", "nothing", "git", "init"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.starts_with("error: "), "{}", run.stderr);
}
