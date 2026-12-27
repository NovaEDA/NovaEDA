mod common;

use common::TempDir;

const MODULES: &str = include_str!("../../../example/files/chips.nva_mod");

/// A line of a schematic for a symbol with the given reference and value.
fn symbol(number: u8, lib: &str, reference: &str, value: &str) -> String {
    format!(
        "  (symbol \"00000000-0000-4000-8000-{number:012}\"{lib} :ref \"{reference}\" \
         :value \"{value}\" :at 0mm 0mm :turn 0deg)\n"
    )
}

/// A folder holding the project `blink` with these symbols and the module
/// library of the examples.
fn project(symbols: &[String]) -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    let text = format!("(schematic\n  (format 1)\n{})\n", symbols.concat());
    dir.write("blink/blink.nva_sch", &text);
    dir.write("blink/lib/chips.nva_mod", MODULES);
    dir
}

fn resistors_and_a_capacitor() -> TempDir {
    let resistor = " :lib \"R_0603/Resistor/0603\"";
    project(&[
        symbol(1, resistor, "R10", "330"),
        symbol(2, resistor, "R2", "330"),
        symbol(3, "", "C1", "10u, X7R"),
        symbol(4, resistor, "R1", "330"),
    ])
}

const BOM: &str = "References,Quantity,Value,Footprint,Symbol,Manufacturer,Part number\n\
    C1,1,\"10u, X7R\",,,,\n\
    R1 R2 R10,3,330,R_0603,R_0603/Resistor/0603,Example Maker,EX-R0603-330\n";

#[test]
fn prints_one_line_for_each_part_to_buy() {
    let run = resistors_and_a_capacitor().nova(&["export", "bom", "blink"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, BOM);
}

#[test]
fn writes_the_file_that_is_named() {
    let dir = resistors_and_a_capacitor();
    dir.write("bom.csv", "old\n");
    let run = dir.nova(&["export", "bom", "blink", "-o", "bom.csv"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "wrote bom.csv: 4 parts in 2 lines\n");
    assert_eq!(dir.read("bom.csv"), BOM);
}

#[test]
fn never_writes_over_a_nova_file() {
    let dir = resistors_and_a_capacitor();
    let before = dir.read("blink/blink.nva_sch");
    for output in ["blink/blink.nva_sch", "blink/blink.NVA_SCH"] {
        let run = dir.nova(&["export", "bom", "blink", "-o", output]);
        assert_eq!(run.code, 2, "{}", run.stdout);
        assert!(run.stderr.contains("Nova file"), "{}", run.stderr);
        assert_eq!(dir.read("blink/blink.nva_sch"), before);
    }
}

#[test]
fn a_spreadsheet_does_not_run_a_value() {
    let dir = project(&[
        symbol(1, "", "A1", "=1+1"),
        symbol(2, "", "A2", "+5V"),
        symbol(3, "", "A3", "-2+cmd|x"),
        symbol(4, "", "A4", "@SUM(1)"),
    ]);
    let run = dir.nova(&["export", "bom", "blink"]);
    let values: Vec<_> = (run.stdout.lines().skip(1))
        .map(|line| line.split(',').nth(2).unwrap())
        .collect();
    assert_eq!(values, ["'=1+1", "+5V", "'-2+cmd|x", "'@SUM(1)"]);
}

#[test]
fn tells_the_bill_as_json() {
    let run = resistors_and_a_capacitor().nova(&["export", "bom", "blink", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    let line = &json["lines"][1];
    assert_eq!(line["references"], serde_json::json!(["R1", "R2", "R10"]));
    assert_eq!(line["quantity"], 3);
    assert_eq!(line["footprint"], "R_0603");
    assert_eq!(line["part_number"], "EX-R0603-330");
    assert_eq!(json["file"], serde_json::Value::Null);
}

#[test]
fn no_piece_of_a_value_starts_a_formula() {
    // Some spreadsheets split cells at `;` or a tab rather than at commas.
    let dir = project(&[
        symbol(1, "", "A1", "a;=1+1"),
        symbol(2, "", "A2", "a\\t=1+1"),
        symbol(3, "", "A3", "1k; \\\"@SUM(1)"),
        symbol(4, "", "A4", "10u;-5V"),
    ]);
    let run = dir.nova(&["export", "bom", "blink", "-o", "bom.csv"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let text = dir.read("bom.csv");
    let values: Vec<_> = (text.lines().skip(1))
        .map(|line| line.split(',').nth(2).unwrap())
        .collect();
    assert_eq!(
        values,
        [
            "\"a;'=1+1\"",
            "\"a\t'=1+1\"",
            "\"1k;' \"\"@SUM(1)\"",
            "\"10u;-5V\"",
        ]
    );
}

#[test]
fn has_the_columns_and_lines_that_are_asked_for() {
    let resistor = " :lib \"R_0603/Resistor/0603\"";
    let own = symbol(2, resistor, "R2", "330");
    let own = own.replace(")\n", " (field \"Stock\" \"7\"))\n");
    let dir = project(&[
        symbol(1, resistor, "R1", "330"),
        own,
        symbol(3, "", "R3", "1k"),
    ]);
    let bom = |more: &[&str]| {
        let run = dir.nova(&[&["export", "bom", "blink"], more].concat());
        assert_eq!(run.code, 0, "{}", run.stderr);
        (run.stdout, run.stderr)
    };
    let (table, warnings) = bom(&["--columns", "quantity,Part number=MPN,STOCK"]);
    assert_eq!(table, "Quantity,MPN,Stock\n2,EX-R0603-330,7\n1,,\n");
    assert_eq!(warnings, "");
    let (table, _) = bom(&["--columns", "References,Stock", "--group-by", "Stock"]);
    assert_eq!(table, "References,Stock\nR1 R3,\nR2,7\n");
    let (table, _) = bom(&["--columns", "References", "--group-by", ""]);
    assert_eq!(table, "References\nR1\nR2\nR3\n");
    let (table, warnings) = bom(&["--columns", "References,Stok"]);
    assert_eq!(table, "References,Stok\nR1 R2,\nR3,\n");
    assert!(warnings.contains("no part has \"Stok\""), "{warnings}");
    assert!(warnings.contains("Stock"), "{warnings}");

    let (text, _) = bom(&["--json"]);
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["lines"][0]["properties"]["Stock"], "7");
}

#[test]
fn has_the_columns_that_the_project_file_says() {
    let dir = resistors_and_a_capacitor();
    let layout = "\n[bom]\ncolumns = [\"Value\", { name = \"Quantity\", title = \"Count\" }]\n\
                  group_by = [\"Symbol\"]\n";
    let text = dir.read("blink/blink.nva_prj") + layout;
    dir.write("blink/blink.nva_prj", &text);
    let run = dir.nova(&["export", "bom", "blink"]);
    assert_eq!(run.stdout, "Value,Count\n\"10u, X7R\",1\n330,3\n");
}
