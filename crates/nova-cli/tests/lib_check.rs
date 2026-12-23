mod common;

use common::TempDir;

const MODULES: &str = include_str!("../../../example/files/chips.nva_mod");
const SYMBOLS: &str = include_str!("../../../example/files/symbol-lib.nva_sym");
const FOOTPRINT: &str = include_str!("../../../example/files/footprint.nva_fp");

#[test]
fn reports_a_part_whose_footprint_is_missing() {
    let dir = TempDir::new();
    dir.write("symbol-lib.nva_sym", SYMBOLS);
    dir.write("footprint.nva_fp", FOOTPRINT);
    let run = dir.nova(&["lib", "check"]);
    assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
    assert_eq!(
        run.stdout,
        "basic/Resistor/0402: no footprint \"R_0402\" in the libraries\n1 problem\n"
    );
}

#[test]
fn says_that_parts_that_go_together_are_fine() {
    let dir = TempDir::new();
    dir.write("chips.nva_mod", MODULES);
    let run = dir.nova(&["lib", "check"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert_eq!(run.stdout, "no problems in 1 library file\n");
}

#[test]
fn reports_a_name_that_two_files_use() {
    let dir = TempDir::new();
    dir.write("one.nva_fp", FOOTPRINT);
    dir.write("two.nva_fp", FOOTPRINT);
    let run = dir.nova(&["lib", "check"]);
    assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
    assert!(run.stdout.contains("is also in"), "{}", run.stdout);
    assert!(run.stdout.ends_with("1 problem\n"), "{}", run.stdout);
}

#[test]
fn tells_the_findings_as_json() {
    let dir = TempDir::new();
    dir.write("symbol-lib.nva_sym", SYMBOLS);
    dir.write("footprint.nva_fp", FOOTPRINT);
    let run = dir.nova(&["lib", "check", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(json["files"], 2);
    assert_eq!(json["findings"][0]["kind"], "missing-footprint");
    assert_eq!(json["problems"].as_array().unwrap().len(), 0);
}

#[test]
fn a_folder_without_libraries_is_an_error() {
    let run = TempDir::new().nova(&["lib", "check"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("no library files"), "{}", run.stderr);
}
