mod common;

use common::{Repository, TempDir};

/// Two branches that each did something, checked out on `main`.
fn branches(ours: impl Fn(&Repository), theirs: impl Fn(&Repository)) -> Repository {
    let repository = Repository::with_resistor();
    assert_eq!(repository.nova(&["git", "setup"]).code, 0);
    repository.commit("setup");
    repository.git(&["checkout", "-qb", "theirs"]);
    theirs(&repository);
    repository.commit("theirs");
    repository.git(&["checkout", "-q", "main"]);
    ours(&repository);
    repository.commit("ours");
    repository
}

#[test]
fn git_merges_changes_of_one_symbol_by_property() {
    // Both changed the same line, which git alone cannot merge.
    let repository = branches(
        |ours| ours.replace("330", "470"),
        |theirs| theirs.replace("25.4mm 25.4mm", "50.8mm 25.4mm"),
    );
    let merge = repository.try_git(&["merge", "--no-edit", "theirs"]);
    assert_eq!(merge.code, 0, "{}{}", merge.stdout, merge.stderr);
    let text = repository.schematic();
    assert!(text.contains(":value \"470\" :at 50.8mm 25.4mm"), "{text}");
}

#[test]
fn a_conflict_stops_the_merge_and_leaves_a_file_that_can_be_opened() {
    let repository = branches(
        |ours| ours.replace("330", "470"),
        |theirs| theirs.replace("330", "560"),
    );
    let merge = repository.try_git(&["merge", "--no-edit", "theirs"]);
    assert_eq!(merge.code, 1);
    let output = format!("{}{}", merge.stdout, merge.stderr);
    assert!(
        output.contains("symbol R1: value is 470 in ours and 560 in theirs, was 330"),
        "{output}"
    );
    assert!(output.contains("blink/blink.nva_sch"), "{output}");
    assert!(repository.schematic().contains("470"));
    assert_eq!(repository.nova(&["check", "--syntax"]).code, 0);
    let status = repository.try_git(&["status", "--porcelain"]).stdout;
    assert!(status.contains("UU blink/blink.nva_sch"), "{status}");
}

#[test]
fn a_file_that_cannot_be_read_is_merged_as_text() {
    let dir = TempDir::new();
    let (head, tail) = ("(schematic\n  (format 1)\n", ")\n");
    dir.write("base", &format!("{head}  (oops)\n{tail}"));
    dir.write("ours", &format!("{head}  (oops 1)\n{tail}"));
    dir.write("theirs", &format!("{head}  (oops 2)\n{tail}"));
    let run = dir.nova(&["git", "merge", "base", "ours", "theirs", "a.nva_sch"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    let text = dir.read("ours");
    // Nothing of either side is lost.
    for part in ["<<<<<<<", "(oops 1)", "(oops 2)", ">>>>>>>"] {
        assert!(text.contains(part), "{text}");
    }
}

#[test]
fn files_added_on_both_sides_have_an_empty_base() {
    let dir = TempDir::new();
    common::write_schematic(&dir, "ours");
    let theirs = dir.read("ours").replace("11111111", "22222222");
    dir.write("theirs", &theirs.replace("\"R1\"", "\"R2\""));
    dir.write("base", "");
    let run = dir.nova(&["git", "merge", "base", "ours", "theirs", "a.nva_sch"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    let text = dir.read("ours");
    assert!(text.contains("\"R1\"") && text.contains("\"R2\""), "{text}");
}

#[test]
fn boards_are_merged_and_other_files_are_not() {
    let dir = TempDir::new();
    let board = "(board\n  (format 1)\n  (outline :from 0mm 0mm :to 10mm 10mm))\n";
    dir.write("base.nva_pcb", board);
    dir.write("ours.nva_pcb", board);
    dir.write("theirs.nva_pcb", &board.replace(":to 10mm", ":to 20mm"));
    let files = ["base.nva_pcb", "ours.nva_pcb", "theirs.nva_pcb"];
    let run = dir.nova(&["git", "merge", files[0], files[1], files[2]]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(dir.read("ours.nva_pcb").contains(":to 20mm"));

    dir.write("a.txt", "x");
    let run = dir.nova(&["git", "merge", "a.txt", "a.txt", "a.txt"]);
    assert_eq!(run.code, 2);
    assert_eq!(dir.read("a.txt"), "x");
}
