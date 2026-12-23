mod common;

use common::TempDir;

const MODULES: &str = include_str!("../../../example/files/chips.nva_mod");
const RESISTOR: &str = "R_0603/Resistor/0603";

/// A line of a schematic for a symbol at `25.4mm y`.
fn symbol(number: u8, lib: &str, reference: &str, y: &str, turn: &str) -> String {
    format!(
        "  (symbol \"00000000-0000-4000-8000-{number:012}\" :lib \"{lib}\" :ref \"{reference}\" \
         :value \"\" :at 25.4mm {y} :turn {turn})\n"
    )
}

fn wire(number: u8, from: &str, to: &str) -> String {
    format!("  (wire \"11111111-0000-4000-8000-{number:012}\" :from {from} :to {to})\n")
}

/// A folder holding the project `blink` with these symbols and wires, and the
/// module library of the examples.
fn project(lines: &[String]) -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    let text = format!("(schematic\n  (format 1)\n{})\n", lines.concat());
    dir.write("blink/blink.nva_sch", &text);
    dir.write("blink/lib/chips.nva_mod", MODULES);
    dir
}

/// Three resistors, the first two joined by a wire, and a wire on its own.
/// The pins are `3.81mm` above and below the middle of a resistor.
fn resistors() -> TempDir {
    project(&[
        symbol(1, RESISTOR, "R10", "55.88mm", "0deg"),
        symbol(2, RESISTOR, "R2", "40.64mm", "0deg"),
        symbol(3, RESISTOR, "R1", "25.4mm", "0deg"),
        wire(1, "25.4mm 29.21mm", "25.4mm 36.83mm"),
        wire(2, "0mm 0mm", "5mm 0mm"),
    ])
}

#[test]
fn lists_one_net_to_a_line() {
    let run = resistors().nova(&["sch", "nets", "blink"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "-       R1.1       not connected\n\
         N_R1_2  R1.2 R2.1\n\
         -       R2.2       not connected\n\
         -       R10.1      not connected\n\
         -       R10.2      not connected\n\
         -       -          1 wire without pins\n\
         1 net, 4 unconnected pins\n"
    );
}

#[test]
fn says_which_symbols_leave_the_list_incomplete() {
    let dir = project(&[
        symbol(1, "nothing/R", "R1", "25.4mm", "0deg"),
        symbol(2, RESISTOR, "R2", "40.64mm", "45deg"),
    ]);
    let run = dir.nova(&["sch", "nets", "blink"]);
    assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
    assert_eq!(
        run.stdout,
        "-  R2.1  not connected\n\
         -  R2.2  not connected\n\
         R1: no symbol \"nothing/R\" in the libraries\n\
         R2: turned by 45deg, but pins are placed at quarter turns only\n\
         0 nets, 2 unconnected pins\n"
    );
}

#[test]
fn tells_the_nets_as_json() {
    let run = resistors().nova(&["sch", "nets", "blink", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    let joined = &json["nets"][1];
    assert_eq!(
        joined["pins"],
        serde_json::json!([
            {"reference": "R1", "number": "2", "symbol": "00000000-0000-4000-8000-000000000003"},
            {"reference": "R2", "number": "1", "symbol": "00000000-0000-4000-8000-000000000002"},
        ])
    );
    assert_eq!(joined["name"], "N_R1_2");
    assert_eq!(
        joined["wires"],
        serde_json::json!(["11111111-0000-4000-8000-000000000001"])
    );
    assert_eq!(json["findings"], serde_json::json!([]));
}
