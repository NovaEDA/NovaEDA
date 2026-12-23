mod common;

use common::TempDir;

const BOARD: &str = concat!(
    "(board\n",
    "  (format 1)\n",
    r#"  (part "44444444-4444-4444-8444-444444444444" :ref "R10" :at 15mm 10mm :turn 90deg :side bottom)"#,
    "\n",
    r#"  (part "55555555-5555-4555-8555-555555555555" :footprint "R_0603" :ref "R2" :at 10mm 10mm :turn 0deg :side top)"#,
    "\n",
    r#"  (track "66666666-6666-4666-8666-666666666666" :from 10.825mm 10mm :to 14.175mm 10mm :width 0.25mm :side top))"#,
    "\n",
);

/// A folder holding the project `blink`, with two parts and a track.
fn project() -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    dir.write("blink/blink.nva_pcb", BOARD);
    dir
}

#[test]
fn lists_the_parts_and_then_the_tracks() {
    let run = project().nova(&["pcb", "list", "blink"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "R2   R_0603  top     10mm 10mm  0deg\n\
         R10  -       bottom  15mm 10mm  90deg\n\
         track  10.825mm 10mm -> 14.175mm 10mm  0.25mm  top\n\
         2 parts, 1 track\n"
    );
}

#[test]
fn tells_the_board_as_json() {
    let run = project().nova(&["-C", "blink", "pcb", "list", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    let part = &json["parts"][1];
    assert_eq!(part["id"], "44444444-4444-4444-8444-444444444444");
    assert_eq!(part["reference"], "R10");
    assert_eq!(part["footprint"], serde_json::Value::Null);
    assert_eq!(part["side"], "bottom");
    assert_eq!(part["at"], serde_json::json!(["15mm", "10mm"]));
    assert_eq!(part["turn"], "90deg");
    let track = &json["tracks"][0];
    assert_eq!(track["from"], serde_json::json!(["10.825mm", "10mm"]));
    assert_eq!(track["width"], "0.25mm");
    assert_eq!(track["side"], "top");
}
