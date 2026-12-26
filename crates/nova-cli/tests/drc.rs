mod common;

use common::TempDir;

/// A project whose board has these lines and an outline of 20 by 20 mm.
fn project(lines: &[&str]) -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    let outline = "(outline :from 0mm 0mm :to 20mm 20mm)";
    let text = format!(
        "(board\n  (format 1)\n  {outline}\n  {}\n)\n",
        lines.join("\n  ")
    );
    dir.write("blink/blink.nva_pcb", &text);
    dir
}

const TRACK: &str = r#"(track "66666666-6666-4666-8666-666666666666" :from 5mm 5mm :to 15mm 5mm :width 0.25mm :side top :net "A")"#;
const NEAR: &str = r#"(track "77777777-7777-4777-8777-777777777777" :from 5mm 5.35mm :to 15mm 5.35mm :width 0.25mm :side top :net "B")"#;

#[test]
fn says_when_a_board_is_sound() {
    let run = project(&[]).nova(&["drc", "blink"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert_eq!(run.stdout, "no problems\n");
}

#[test]
fn lists_what_is_against_the_rules() {
    let dir = project(&[TRACK, NEAR]);
    let run = dir.nova(&["drc", "blink"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "error    5mm 5.175mm  top  Too near: track (A) and track (B), 0.1mm of 0.2mm\n\
         warning  10mm 5mm     top  Connected to nothing: track (A)\n\
         warning  10mm 5.35mm  top  Connected to nothing: track (B)\n\
         1 error, 2 warnings\n"
    );
    let run = dir.nova(&["drc", "blink", "--errors", "--quiet"]);
    assert_eq!(run.code, 1);
    assert_eq!(run.stdout.lines().count(), 1);
}

#[test]
fn warnings_alone_can_be_let_through() {
    let dir = project(&[TRACK]);
    assert_eq!(dir.nova(&["drc", "blink"]).code, 1);
    let run = dir.nova(&["drc", "blink", "--errors"]);
    assert_eq!((run.code, &run.stdout[..]), (0, "no problems\n"));
}

#[test]
fn tells_the_faults_as_json() {
    let run = project(&[TRACK, NEAR]).nova(&["-C", "blink", "drc", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    let fault = &json["faults"][0];
    assert_eq!(fault["rule"], "clearance");
    assert_eq!(fault["level"], "error");
    assert_eq!(fault["at"], serde_json::json!(["5mm", "5.175mm"]));
    assert_eq!(fault["layer"], "top");
    let ids = [
        "66666666-6666-4666-8666-666666666666",
        "77777777-7777-4777-8777-777777777777",
    ];
    assert_eq!(fault["ids"], serde_json::json!(ids));
    assert_eq!(json["faults"][1]["level"], "warning");
}

#[test]
fn a_board_says_what_is_fine_and_how_bad_the_rest_is() {
    let near = r#"(exception "00000001-0000-4000-8000-000000000000" :rule "clearance" :about "66666666-6666-4666-8666-666666666666" "77777777-7777-4777-8777-777777777777" :says "Too near: track (A) and track (B), 0.1mm of 0.2mm" :note "Tested")"#;
    let dir = project(&["(level \"loose-end\" off)", TRACK, NEAR, near]);
    let run = dir.nova(&["drc", "blink"]);
    assert_eq!((run.code, &*run.stdout), (0, "no problems, 1 accepted\n"));
    let run = dir.nova(&["drc", "blink", "--verbose"]);
    assert_eq!(
        run.stdout,
        "accepted  5mm 5.175mm  top  \
         Too near: track (A) and track (B), 0.1mm of 0.2mm (Tested)\n\
         no problems, 1 accepted\n"
    );

    let dir = project(&["(level \"loose-end\" error)", TRACK]);
    let run = dir.nova(&["drc", "blink", "--errors"]);
    assert_eq!(run.code, 1);
    assert!(run.stdout.ends_with("1 error\n"), "{}", run.stdout);
}

#[test]
fn what_is_fine_can_be_made() {
    let near = r#"(exception "00000001-0000-4000-8000-000000000000" :rule "clearance" :about "66666666-6666-4666-8666-666666666666" "77777777-7777-4777-8777-777777777777" :says "Too near: track (A) and track (B), 0.1mm of 0.2mm")"#;
    let made =
        |lines: &[&str]| project(lines).nova(&["export", "gerber", "blink", "--output", "fab"]);
    let run = made(&[TRACK, NEAR]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(
        run.stdout.contains("1 error against the rules"),
        "{}",
        run.stdout
    );
    let run = made(&[TRACK, NEAR, near]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
}
