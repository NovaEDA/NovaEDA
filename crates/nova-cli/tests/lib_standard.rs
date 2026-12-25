//! The standard library, which every project can take parts from.

mod common;

use common::{TempDir, write_schematic};

const MODULES: &str = include_str!("../../../example/files/chips.nva_mod");
const SYMBOLS: &str = include_str!("../../../example/files/symbol-lib.nva_sym");

/// A project `blink` and a standard library with files in deep folders.
fn project() -> TempDir {
    let dir = TempDir::new();
    dir.write("std/Resistor/SMD/Chip/chips.nva_mod", MODULES);
    dir.write("std/Basic/Parts/symbols.nva_sym", SYMBOLS);
    assert_eq!(dir.nova(&["new", "blink"]).code, 0);
    dir
}

#[test]
fn parts_of_the_standard_library_are_found() {
    let dir = project();
    let run = dir.nova(&["-C", "blink", "lib", "search", "led"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    // Those of the project first.
    let project = run.stdout.find("std/Diode/LED").unwrap();
    let standard = run.stdout.find("basic/Diode/LED").unwrap();
    assert!(project < standard, "{}", run.stdout);
    assert!(run.stdout.contains("1 of them in the standard library"));

    let run = dir.nova(&["-C", "blink", "lib", "show", "R_0603/Resistor/0603"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("chips.nva_mod"), "{}", run.stdout);
    let run = dir.nova(&["-C", "blink", "lib", "show", "R_0603"]);
    assert_eq!(run.code, 0, "{}", run.stderr);

    // Where a folder is named, only that is looked at.
    let run = dir.nova(&["lib", "show", "R_0603", "blink"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    let run = dir.nova(&["lib", "search", "R_0603", "blink"]);
    assert_eq!(run.stdout.trim(), "0 results");
}

#[test]
fn parts_are_copied_into_a_project() {
    let dir = project();
    let names = ["R_0603", "basic/Diode/LED"];
    let run = dir.nova(&["-C", "blink", "lib", "add", names[0], names[1]]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("R_0603.nva_mod"), "{}", run.stdout);
    assert!(run.stdout.ends_with("added 2 files\n"), "{}", run.stdout);
    assert!(dir.read("blink/lib/basic.nva_sym").contains("\"LED\""));
    assert!(!dir.read("blink/lib/basic.nva_sym").contains("\"0402\""));
    let run = dir.nova(&["lib", "show", "R_0603/Resistor/0603", "blink"]);
    assert_eq!(run.code, 0, "{}", run.stderr);

    let run = dir.nova(&["-C", "blink", "lib", "add", names[0]]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "nothing to add\n");
    let run = dir.nova(&["-C", "blink", "lib", "add", "Nothing"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("Nothing"), "{}", run.stderr);
}

#[test]
fn what_a_design_names_is_added() {
    let dir = project();
    write_schematic(&dir, "blink/blink.nva_sch");
    let text = dir.read("blink/blink.nva_sch");
    let text = text.replace("std/Passive/R", "R_0603/Resistor/0603");
    dir.write("blink/blink.nva_sch", &text);
    let run = dir.nova(&["-C", "blink", "lib", "add"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.ends_with("added 1 file\n"), "{}", run.stdout);
    let run = dir.nova(&["-C", "blink", "lib", "add"]);
    assert_eq!(run.stdout, "nothing to add\n");

    // What is nowhere is named.
    let text = text.replace("R_0603/Resistor/0603", "Nowhere/X");
    dir.write("blink/blink.nva_sch", &text);
    let run = dir.nova(&["-C", "blink", "lib", "add"]);
    assert_eq!(run.code, 1, "{}", run.stdout);
    assert!(
        run.stdout.contains("not found: Nowhere/X"),
        "{}",
        run.stdout
    );
}

#[test]
fn without_a_standard_library_nothing_can_be_added() {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink"]).code, 0);
    let run = dir.nova(&["-C", "blink", "lib", "add", "R_0603"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("NOVA_LIBRARY"), "{}", run.stderr);
}
