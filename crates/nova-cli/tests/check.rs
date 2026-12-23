mod common;

use common::TempDir;

/// A folder holding the new project `blink`.
fn project() -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    dir
}

/// A schematic whose two symbols are both `R1`.
const TWO_R1: &str = concat!(
    "(schematic\n",
    "  (format 1)\n",
    r#"  (symbol "11111111-1111-4111-8111-111111111111" :ref "R1" :value "1k" :at 0mm 0mm :turn 0deg)"#,
    "\n",
    r#"  (symbol "22222222-2222-4222-8222-222222222222" :ref "R1" :value "1k" :at 5mm 0mm :turn 0deg))"#,
    "\n",
);

#[test]
fn a_new_project_has_no_problems() {
    let dir = project();
    let run = dir.nova(&["check", "blink"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert_eq!(run.stdout, "no problems in 4 files\n");

    // The folder to look at is the current one unless another is named.
    let run = dir.nova(&["-C", "blink", "check", "--quiet"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "");
}

#[test]
fn reports_mistakes_in_the_design() {
    let dir = project();
    dir.write("blink/blink.nva_sch", TWO_R1);
    let run = dir.nova(&["check", "blink"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "design: reference R1 is used by 2 symbols\n1 problem\n"
    );

    let run = dir.nova(&["check", "blink", "--syntax"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
}

#[test]
fn reports_where_a_file_is_wrong() {
    let dir = project();
    dir.write(
        "blink/blink.nva_sch",
        "(schematic\n  (format 1)\n  (lamp))\n",
    );
    let run = dir.nova(&["check", "blink"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    let first = run.stdout.lines().next().unwrap();
    assert!(first.contains("blink.nva_sch:3:"), "{first}");
    // The same mistake is not reported a second time by opening the project.
    assert!(run.stdout.ends_with("\n1 problem\n"), "{}", run.stdout);
}

#[test]
fn reports_what_keeps_a_project_from_opening() {
    let dir = project();
    std::fs::remove_file(dir.path("blink/blink.nva_pcb")).unwrap();
    let run = dir.nova(&["check", "blink"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stdout.contains("blink.nva_pcb"), "{}", run.stdout);
}

#[test]
fn checks_one_file() {
    let dir = project();
    dir.write("blink/blink.nva_sch", TWO_R1);
    // A schematic alone is only checked for how it is written.
    let run = dir.nova(&["check", "blink/blink.nva_sch"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert_eq!(run.stdout, "no problems in 1 file\n");

    // The project file stands for the project.
    let run = dir.nova(&["check", "blink/blink.nva_prj"]);
    assert_eq!(run.code, 1, "{}", run.stdout);
}

#[test]
fn having_nothing_to_check_is_an_error() {
    let dir = TempDir::new();
    let run = dir.nova(&["check"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert_eq!(run.stderr, "error: no Nova files in .\n");

    let run = dir.nova(&["check", "nothing"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.starts_with("error: nothing: "), "{}", run.stderr);
}

#[test]
fn tells_the_result_as_json() {
    let dir = project();
    dir.write("blink/blink.nva_sch", TWO_R1);
    let run = dir.nova(&["check", "blink", "--json"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(json["files"], 4);
    assert_eq!(json["problems"].as_array().unwrap().len(), 0);
    assert_eq!(json["findings"][0]["kind"], "duplicate-reference");
    assert_eq!(json["findings"][0]["ids"].as_array().unwrap().len(), 2);
}
