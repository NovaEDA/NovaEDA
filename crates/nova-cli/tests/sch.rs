mod common;

use common::TempDir;

const SCHEMATIC: &str = concat!(
    "(schematic\n",
    "  (format 1)\n",
    r#"  (symbol "11111111-1111-4111-8111-111111111111" :lib "R_0603/Resistor/0603" :ref "R10" :value "1k" :at 25.4mm 40.64mm :turn 90deg)"#,
    "\n",
    r#"  (symbol "22222222-2222-4222-8222-222222222222" :ref "R2" :value "330" :at 0mm 0mm :turn 0deg)"#,
    "\n",
    r#"  (wire "33333333-3333-4333-8333-333333333333" :from 0mm 0mm :to 5mm 0mm))"#,
    "\n",
);

/// A folder holding the project `blink`, with two symbols and a wire.
fn project() -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    dir.write("blink/blink.nva_sch", SCHEMATIC);
    dir
}

#[test]
fn lists_the_symbols_in_the_order_people_count() {
    let run = project().nova(&["sch", "list", "blink"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "R2   330  -                     0mm 0mm         0deg\n\
         R10  1k   R_0603/Resistor/0603  25.4mm 40.64mm  90deg\n\
         2 symbols, 1 wire\n"
    );
}

#[test]
fn tells_the_symbols_as_json() {
    let run = project().nova(&["-C", "blink", "sch", "list", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(json["wires"], 1);
    assert_eq!(json["symbols"][0]["reference"], "R2");
    assert_eq!(json["symbols"][0]["lib"], serde_json::Value::Null);
    let second = &json["symbols"][1];
    assert_eq!(second["id"], "11111111-1111-4111-8111-111111111111");
    assert_eq!(second["value"], "1k");
    assert_eq!(second["lib"], "R_0603/Resistor/0603");
    assert_eq!(second["at"], serde_json::json!(["25.4mm", "40.64mm"]));
    assert_eq!(second["turn"], "90deg");
}

#[test]
fn a_folder_without_a_project_is_an_error() {
    let run = TempDir::new().nova(&["sch", "list"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains(".nva_prj"), "{}", run.stderr);
}

#[test]
fn units_are_listed_with_their_part() {
    let dir = project();
    let unit = concat!(
        r#"  (unit "44444444-4444-4444-8444-444444444444" :symbol "11111111-1111-4111-8111-111111111111" :unit "B" :at 1mm 2mm :turn 0deg)"#,
        "\n  (wire "
    );
    let text = SCHEMATIC.replace(":ref \"R10\"", ":unit \"A\" :ref \"R10\"");
    dir.write("blink/blink.nva_sch", &text.replace("  (wire ", unit));
    let run = dir.nova(&["sch", "list", "blink"]);
    assert_eq!(
        run.stdout,
        "R2    330  -                     0mm 0mm         0deg\n\
         R10A  1k   R_0603/Resistor/0603  25.4mm 40.64mm  90deg\n\
         R10B  1k   R_0603/Resistor/0603  1mm 2mm         0deg\n\
         2 symbols, 1 wire\n"
    );
    let run = dir.nova(&["-C", "blink", "sch", "list", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(json["symbols"][1]["unit"], "A");
    let unit = &json["units"][0];
    assert_eq!(
        (&unit["unit"], &unit["symbol"]),
        (&"B".into(), &json["symbols"][1]["id"])
    );
}
