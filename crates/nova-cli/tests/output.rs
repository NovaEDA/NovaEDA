mod common;

use common::TempDir;

#[test]
fn control_characters_from_files_are_shown_as_escapes() {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    // A reference that would clear the terminal, and then pass for a line of
    // the result.
    let symbol = |id: &str| {
        format!(
            "  (symbol \"{id}\" :ref \"R\u{1b}[2J\\nno problems\" :value \"1k\" \
             :at 0mm 0mm :turn 0deg)\n"
        )
    };
    let schematic = format!(
        "(schematic\n  (format 1)\n{}{})\n",
        symbol("11111111-1111-4111-8111-111111111111"),
        symbol("22222222-2222-4222-8222-222222222222"),
    );
    dir.write("blink/blink.nva_sch", &schematic);

    let run = dir.nova(&["check", "blink"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "design: reference R\\u{1b}[2J\\nno problems is used by 2 symbols\n1 problem\n"
    );
}

#[test]
fn control_characters_in_a_warning_are_shown_as_escapes() {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    let schematic = "(schematic\n  (format 1)\n  \
        (symbol \"11111111-1111-4111-8111-111111111111\" :ref \"R1\" :value \"1k\" \
        :at 0mm 0mm :turn 0deg (field \"a\u{1b}[2Jb\" \"x\")))\n";
    dir.write("blink/blink.nva_sch", schematic);
    let run = dir.nova(&["export", "bom", "blink", "--columns", "Stock"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!run.stderr.contains('\u{1b}'), "{:?}", run.stderr);
    assert!(run.stderr.contains("a\\u{1b}[2Jb"), "{}", run.stderr);
}

#[test]
fn control_characters_in_an_error_are_shown_as_escapes() {
    let dir = TempDir::new();
    let run = dir.nova(&["check", "a\u{1b}[2J"]);
    assert_eq!(run.code, 2);
    assert!(!run.stderr.contains('\u{1b}'), "{:?}", run.stderr);
    assert!(
        run.stderr.starts_with("error: a\\u{1b}[2J: "),
        "{}",
        run.stderr
    );
}
