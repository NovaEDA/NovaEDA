mod common;

use common::TempDir;

const MODULES: &str = include_str!("../../../example/files/chips.nva_mod");
const SYMBOLS: &str = include_str!("../../../example/files/symbol-lib.nva_sym");
const FOOTPRINT: &str = include_str!("../../../example/files/footprint.nva_fp");

/// A folder with one library of each kind.
fn libraries() -> TempDir {
    let dir = TempDir::new();
    dir.write("parts/chips.nva_mod", MODULES);
    dir.write("parts/footprint.nva_fp", FOOTPRINT);
    dir.write("parts/symbol-lib.nva_sym", SYMBOLS);
    dir
}

/// The first word of each line.
fn first_words(text: &str) -> Vec<&str> {
    (text.lines())
        .filter_map(|line| line.split_whitespace().next())
        .collect()
}

#[test]
fn lists_the_parts_and_the_footprints() {
    let run = libraries().nova(&["lib", "list", "parts"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(
        first_words(&run.stdout),
        [
            "R_0603/Resistor/0603",
            "basic/Resistor/0603",
            "basic/Resistor/0402",
            "basic/Capacitor/0603",
            "basic/Capacitor/0402",
            "basic/Diode/LED",
            "footprint",
            "footprint",
            "6",
        ]
    );
    assert!(lines[0].ends_with("R_0603  1608 metric"), "{}", lines[0]);
    assert!(lines[6].contains("R_0603"), "{}", lines[6]);
    assert_eq!(lines[8], "6 parts, 2 footprints");
}

#[test]
fn searches_names_groups_tags_and_descriptions() {
    let dir = libraries();
    let found = |query: &str| {
        let run = dir.nova(&["lib", "search", query, "parts"]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        (run.stdout.lines())
            .last()
            .map(str::to_string)
            .unwrap_or_default()
    };
    // A group, which is part of the name.
    assert_eq!(found("capacitor"), "2 results");
    // A tag that the symbols take over from their groups, in any case.
    assert_eq!(found("PASSIVE"), "5 results");
    // A description of a part, and of the footprints.
    assert_eq!(found("emitting"), "1 result");
    assert_eq!(found("1608 metric"), "5 results");
    assert_eq!(found("nothing like it"), "0 results");
}

#[test]
fn shows_all_about_one_part() {
    let run = libraries().nova(&["lib", "show", "basic/Resistor/0603", "parts"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    for line in [
        "name:      basic/Resistor/0603",
        "prefix:    R",
        "about:     1608 metric",
        "footprint: R_0603",
        "tags:      resistor, passive",
        "order:     Example Maker EX-R0603-330",
        "field:     tolerance = 1%",
        "datasheet: https://example.com/datasheets/r0603.pdf",
        "note:      ../docs/resistor-notes.pdf (One folder up)",
        "pin:       1 passive",
    ] {
        assert!(
            run.stdout.lines().any(|found| found == line),
            "{line}\n{}",
            run.stdout
        );
    }
}

#[test]
fn shows_the_lands_of_a_footprint() {
    let run = libraries().nova(&["lib", "show", "R_0603", "parts/footprint.nva_fp"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let lands = run.stdout.lines().filter(|line| line.starts_with("land:"));
    assert_eq!(lands.count(), 2, "{}", run.stdout);
}

#[test]
fn tells_a_part_as_json() {
    let run = libraries().nova(&["lib", "show", "basic/Diode/LED", "parts", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    let part = &json["parts"][0];
    assert_eq!(part["name"], "basic/Diode/LED");
    assert_eq!(part["prefix"], "D");
    assert_eq!(part["pins"][0]["number"], "2");
    assert_eq!(part["pins"][0]["name"], "A");
    assert_eq!(part["pins"][0]["kind"], "passive");
    assert!(
        part["file"]
            .as_str()
            .unwrap()
            .ends_with("symbol-lib.nva_sym")
    );
    assert_eq!(json["footprints"].as_array().unwrap().len(), 0);
}

#[test]
fn a_name_that_no_library_has_is_an_error() {
    let run = libraries().nova(&["lib", "show", "basic/Resistor", "parts"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("basic/Resistor"), "{}", run.stderr);
}

#[test]
fn looks_in_the_library_folders_of_a_project() {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    // Leave the default symbols of a new project out of the count.
    std::fs::remove_file(dir.path("blink/lib/std.nva_sym")).unwrap();
    dir.write("blink/lib/chips.nva_mod", MODULES);
    dir.write("blink/elsewhere.nva_sym", SYMBOLS);
    let run = dir.nova(&["-C", "blink", "lib", "list"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stdout.ends_with("1 part, 1 footprint\n"),
        "{}",
        run.stdout
    );
}
