mod common;

use common::TempDir;
use nova_parser::parser::project::open_project;

/// A resistor between a label and ground, as KiCad writes it.
const SHEET: &str = r##"(kicad_sch (version 20231120)
  (uuid "00000000-0000-0000-0000-000000000001")
  (lib_symbols
    (symbol "Device:R"
      (property "Reference" "R") (property "Value" "R")
      (symbol "R_1_1"
        (pin passive line (at 0 3.81 270) (length 1.27) (name "~") (number "1"))
        (pin passive line (at 0 -3.81 90) (length 1.27) (name "~") (number "2")))))
  (symbol (lib_id "Device:R") (at 50.8 50.8 0) (uuid "00000000-0000-0000-0000-0000000000aa")
    (property "Reference" "R1") (property "Value" "10k"))
  (wire (pts (xy 50.8 46.99) (xy 60.96 46.99)))
  (label "IN" (at 60.96 46.99 0))
  (text "a remark" (at 10 10 0))
  (image (at 20 20) (data "")))
"##;

#[test]
fn makes_a_project_of_a_kicad_design() {
    let dir = TempDir::new();
    dir.write("old/blink.kicad_sch", SHEET);
    let run = dir.nova(&["import", "old/blink.kicad_sch"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "left out 1 picture: a Nova design has only lines and texts\n\
         created blink: 1 sheet, 1 symbol, 1 wire, 0 parts, 0 tracks\n"
    );
    let project = open_project(dir.path("blink")).unwrap().project;
    assert_eq!(project.name, "blink");
    assert_eq!(project.schematic.symbols.len(), 1);
    assert_eq!(project.schematic.sketches.len(), 1);
    assert!(dir.path("blink/.git").is_dir());
    // As in every new project there are parts to go on with.
    let run = dir.nova(&["lib", "show", "std/Passive/R", "blink"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let run = dir.nova(&["check", "blink"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert_eq!(dir.read("old/blink.kicad_sch"), SHEET);
}

#[test]
fn the_project_can_have_another_name() {
    let dir = TempDir::new();
    dir.write("blink/blink.kicad_pro", "{}");
    dir.write("blink/blink.kicad_sch", SHEET);
    // A folder with one design stands for it.
    let run = dir.nova(&["import", "blink"]);
    assert_eq!(run.code, 2);
    assert_eq!(
        run.stderr,
        "error: blink already exists; choose another name with --name\n"
    );
    let run = dir.nova(&["import", "blink", "--name", "new", "--no-git", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(json["name"], "new");
    assert_eq!(json["git"], false);
    assert_eq!(json["symbols"], 1);
    assert_eq!(json["notes"].as_array().unwrap().len(), 1);
    assert!(!dir.path("new/.git").exists());
    assert_eq!(open_project(dir.path("new")).unwrap().project.name, "new");

    let run = dir.nova(&["import", "blink", "--name", "../new"]);
    assert_eq!(run.code, 2);
    let why = "cannot be used as a project name";
    assert!(run.stderr.contains(why), "{}", run.stderr);
}

#[test]
fn a_file_that_cannot_be_read_leaves_nothing() {
    let dir = TempDir::new();
    dir.write("bad.kicad_sch", "(kicad_sch\n  (wire))\n");
    let run = dir.nova(&["import", "bad.kicad_sch"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("line 2"), "{}", run.stderr);
    assert_eq!(dir.entries(), ["bad.kicad_sch"]);
}
