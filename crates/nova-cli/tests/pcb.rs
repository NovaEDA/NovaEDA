mod common;

use common::TempDir;

const BOARD: &str = concat!(
    "(board\n",
    "  (format 1)\n",
    r#"  (part "44444444-4444-4444-8444-444444444444" :ref "R10" :at 15mm 10mm :turn 90deg :side bottom)"#,
    "\n",
    r#"  (part "55555555-5555-4555-8555-555555555555" :footprint "R_0603" :ref "R2" :at 10mm 10mm :turn 0deg :side top)"#,
    "\n",
    r#"  (track "66666666-6666-4666-8666-666666666666" :from 10.825mm 10mm :to 14.175mm 10mm :width 0.25mm :side top)"#,
    "\n",
    r#"  (via "77777777-7777-4777-8777-777777777777" :at 14.175mm 10mm :size 0.6mm :drill 0.3mm :net "OUT")"#,
    "\n",
    r#"  (zone "88888888-8888-4888-8888-888888888888" :net "GND" :layers top inner1 :from 0mm 0mm :to 20mm 20mm :clearance 0.2mm :width 0.25mm))"#,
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
fn lists_the_parts_and_then_the_copper() {
    let run = project().nova(&["pcb", "list", "blink"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "R2   R_0603  top     10mm 10mm  0deg\n\
         R10  -       bottom  15mm 10mm  90deg\n\
         track  10.825mm 10mm -> 14.175mm 10mm  0.25mm       top         -\n\
         via    14.175mm 10mm                   0.6mm/0.3mm  top bottom  OUT\n\
         zone   0mm 0mm -> 20mm 20mm            0.25mm       top inner1  GND\n\
         2 parts, 1 track, 1 via, 1 zone\n"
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
    assert_eq!(track["layer"], "top");
    assert_eq!(track["net"], serde_json::Value::Null);
    let (via, zone) = (&json["vias"][0], &json["zones"][0]);
    assert_eq!(via["layers"], serde_json::json!(["top", "bottom"]));
    assert_eq!(
        (&via["drill"], &via["net"]),
        (&"0.3mm".into(), &"OUT".into())
    );
    assert_eq!(zone["layers"], serde_json::json!(["top", "inner1"]));
    assert_eq!(zone["to"], serde_json::json!(["20mm", "20mm"]));
}
