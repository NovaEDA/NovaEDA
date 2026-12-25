mod common;

use common::TempDir;

const FOOTPRINT: &str = include_str!("../../../example/files/footprint.nva_fp");

const SCHEMATIC: &str = concat!(
    "(schematic\n",
    "  (format 1)\n",
    r#"  (symbol "11111111-1111-4111-8111-111111111111" :ref "R1" :value "1k" :at 0mm 0mm :turn 0deg)"#,
    "\n",
    r#"  (wire "33333333-3333-4333-8333-333333333333" :from 0mm 0mm :to 5mm 0mm))"#,
    "\n",
);

/// A folder holding the project `blink`, with a symbol, a wire and a
/// footprint.
fn project() -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    dir.write("blink/blink.nva_sch", SCHEMATIC);
    dir.write("blink/lib/chip.nva_fp", FOOTPRINT);
    dir
}

#[test]
fn shows_what_a_project_holds() {
    let dir = project();
    let run = dir.nova(&["info", "blink"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let lines: Vec<_> = (run.stdout.lines())
        .filter(|line| !line.starts_with("id:"))
        .collect();
    assert_eq!(
        lines,
        [
            "name:      blink",
            "sheets:    1",
            "symbols:   1",
            "wires:     1",
            "parts:     0",
            "tracks:    0",
            "vias:      0",
            "zones:     0",
            "layers:    2",
            "outline:   no",
            "libraries: 1 symbol, 1 footprint, 0 module",
        ]
    );
}

#[test]
fn names_the_libraries_when_asked_to_say_more() {
    let dir = project();
    let run = dir.nova(&["-C", "blink", "info", "--verbose"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("\nfootprint: "), "{}", run.stdout);
}

#[test]
fn tells_the_result_as_json() {
    let dir = project();
    let run = dir.nova(&["info", "blink", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(json["name"], "blink");
    assert_eq!(json["symbols"], 1);
    assert_eq!(json["outline"], false);
    assert_eq!(json["libraries"]["footprints"].as_array().unwrap().len(), 1);
    assert_eq!(json["id"].as_str().unwrap().len(), 36);
}

#[test]
fn a_project_that_cannot_be_opened_is_an_error() {
    let dir = TempDir::new();
    let run = dir.nova(&["info"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.starts_with("error: "), "{}", run.stderr);
    assert!(run.stderr.contains(".nva_prj"), "{}", run.stderr);
}
