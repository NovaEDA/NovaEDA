mod common;

use common::TempDir;

/// A schematic with a wire, in the form Nova writes.
const TIDY: &str = concat!(
    "(schematic\n",
    "  (format 1)\n",
    r#"  (wire "33333333-3333-4333-8333-333333333333" :from 0mm 0mm :to 5mm 0mm))"#,
    "\n",
);

/// The same schematic, spread over several lines.
const UNTIDY: &str = concat!(
    "(schematic (format 1)\n",
    r#"(wire "33333333-3333-4333-8333-333333333333""#,
    "\n    :from 0mm 0mm\n    :to 5mm 0mm))",
);

/// A folder holding the new project `blink`.
fn project() -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    dir
}

#[test]
fn rewrites_files_in_their_standard_form() {
    let dir = project();
    let manifest = dir.read("blink/blink.nva_prj");
    dir.write("blink/blink.nva_sch", UNTIDY);

    let run = dir.nova(&["fmt", "blink"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stdout.ends_with("\n1 file formatted\n"),
        "{}",
        run.stdout
    );
    assert_eq!(dir.read("blink/blink.nva_sch"), TIDY);
    // The project file may hold comments and is left as written.
    assert_eq!(dir.read("blink/blink.nva_prj"), manifest);

    let again = dir.nova(&["fmt", "blink"]);
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert_eq!(again.stdout, "nothing to format\n");
}

#[test]
fn can_only_say_what_it_would_rewrite() {
    let dir = project();
    dir.write("blink/blink.nva_sch", UNTIDY);
    let run = dir.nova(&["fmt", "blink", "--check"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stdout.contains("blink.nva_sch"), "{}", run.stdout);
    assert!(
        run.stdout.ends_with("\n1 file not formatted\n"),
        "{}",
        run.stdout
    );
    assert_eq!(dir.read("blink/blink.nva_sch"), UNTIDY);
}

#[test]
fn rewrites_one_file() {
    let dir = project();
    dir.write("one.nva_sch", UNTIDY);
    let run = dir.nova(&["fmt", "one.nva_sch", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(json["files"], serde_json::json!(["one.nva_sch"]));
    assert_eq!(dir.read("one.nva_sch"), TIDY);
}

#[test]
fn writes_nothing_if_a_file_cannot_be_read() {
    let dir = project();
    dir.write("blink/blink.nva_sch", UNTIDY);
    dir.write("blink/blink.nva_pcb", "(board");
    let run = dir.nova(&["fmt", "blink"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stdout.contains("blink.nva_pcb"), "{}", run.stdout);
    assert_eq!(dir.read("blink/blink.nva_sch"), UNTIDY);
}

#[test]
fn the_example_files_can_be_rewritten_and_stay_the_same_design() {
    let dir = TempDir::new();
    let examples = [
        (
            "chips.nva_mod",
            include_str!("../../../example/files/chips.nva_mod"),
        ),
        (
            "footprint.nva_fp",
            include_str!("../../../example/files/footprint.nva_fp"),
        ),
        (
            "symbols.nva_sym",
            include_str!("../../../example/files/symbol-lib.nva_sym"),
        ),
        (
            "demo.nva_pcb",
            include_str!("../../../example/files/demo-pcb.nva_pcb"),
        ),
    ];
    for (name, text) in examples {
        dir.write(name, text);
    }
    let run = dir.nova(&["fmt"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert_eq!(dir.nova(&["fmt", "--check"]).code, 0);
    assert_eq!(dir.nova(&["check"]).code, 0);
}
