mod common;

use common::TempDir;

/// A folder holding the new project `blink`.
fn project() -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    dir
}

#[test]
fn files_in_the_current_format_are_left_as_they_are() {
    let dir = project();
    let files = ["blink.nva_prj", "blink.nva_sch", "blink.nva_pcb"];
    let read = || files.map(|file| dir.read(&format!("blink/{file}")));
    let before = read();

    let run = dir.nova(&["migrate", "blink"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert_eq!(run.stdout, "3 files checked, nothing to migrate\n");
    assert_eq!(read(), before);
}

#[test]
fn a_format_from_a_newer_version_is_reported() {
    let dir = project();
    dir.write("blink/blink.nva_sch", "(schematic\n  (format 2))\n");
    let run = dir.nova(&["migrate", "blink"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stdout.contains("blink.nva_sch"), "{}", run.stdout);
    assert!(run.stdout.ends_with("\n1 problem\n"), "{}", run.stdout);
}
