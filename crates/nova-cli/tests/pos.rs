mod common;

use common::TempDir;

const SCHEMATIC: &str = concat!(
    "(schematic\n",
    "  (format 1)\n",
    r#"  (symbol "11111111-1111-4111-8111-111111111111" :ref "R2" :value "330" :at 0mm 0mm :turn 0deg))"#,
    "\n",
);

const BOARD: &str = concat!(
    "(board\n",
    "  (format 1)\n",
    r#"  (part "44444444-4444-4444-8444-444444444444" :ref "R10" :at 15.5mm -2mm :turn 0deg :side bottom)"#,
    "\n",
    r#"  (part "55555555-5555-4555-8555-555555555555" :symbol "11111111-1111-4111-8111-111111111111" :footprint "R_0603" :ref "R2" :at 10mm 10mm :turn 22.5deg :side top))"#,
    "\n",
);

/// A folder holding the project `blink`, with two parts on the board.
fn project() -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    dir.write("blink/blink.nva_sch", SCHEMATIC);
    dir.write("blink/blink.nva_pcb", BOARD);
    dir
}

const POSITIONS: &str = "Reference,Value,Footprint,X (mm),Y (mm),Rotation (deg),Side\n\
    R2,330,R_0603,10,-10,22.5,top\n\
    R10,,,15.5,2,0,bottom\n";

#[test]
fn prints_where_each_part_is() {
    let run = project().nova(&["export", "pos", "blink"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, POSITIONS);
}

#[test]
fn writes_the_file_that_is_named() {
    let dir = project();
    let run = dir.nova(&["export", "pos", "blink", "--output", "pos.csv"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "wrote pos.csv: 2 parts\n");
    assert_eq!(dir.read("pos.csv"), POSITIONS);
}

#[test]
fn tells_the_positions_as_json() {
    let run = project().nova(&["export", "pos", "blink", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    let part = &json["parts"][0];
    assert_eq!(part["reference"], "R2");
    assert_eq!(part["value"], "330");
    assert_eq!(part["x_mm"], "10");
    assert_eq!(part["rotation_deg"], "22.5");
    assert_eq!(part["side"], "top");
}
