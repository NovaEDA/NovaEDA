mod common;

use common::{Repository, TempDir};

#[test]
fn shows_what_changed_since_the_last_commit() {
    let repository = Repository::with_resistor();
    let same = repository.nova(&["diff"]);
    assert_eq!((same.code, same.stdout.as_str()), (0, "no changes\n"));

    repository.replace("330", "470");
    let run = repository.nova(&["diff"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "schematic:\n  ~ symbol R1: value 330 -> 470\n1 change\n"
    );
    let json = repository.nova(&["--json", "diff"]).stdout;
    for part in [
        "\"document\": \"schematic\"",
        "\"kind\": \"changed\"",
        "\"id\": \"11111111-1111-4111-8111-111111111111\"",
        "\"old\": \"330\"",
        "\"new\": \"470\"",
    ] {
        assert!(json.contains(part), "{part}: {json}");
    }
}

#[test]
fn shows_what_changed_in_the_lists_of_the_project_file() {
    let repository = Repository::with_resistor();
    let file = repository.dir.path("blink/blink.nva_prj");
    let mut text = std::fs::read_to_string(&file).unwrap();
    text += "\n[[variants]]\nname = \"Lite\"\n";
    text += "\n[[simulations]]\nname = \"Rest\"\nanalysis = \"point\"\n";
    std::fs::write(&file, text).unwrap();
    let run = repository.nova(&["diff"]);
    assert_eq!(
        run.stdout,
        "schematic:\n  + variant Lite\n  + simulation Rest: analysis point\n2 changes\n",
        "{}",
        run.stderr
    );
}

#[test]
fn compares_with_and_between_revisions() {
    let repository = Repository::with_resistor();
    repository.replace("330", "470");
    repository.commit("second");
    repository.replace("470", "560");

    let line = |args: &[&str]| {
        let run = repository.nova(args);
        assert_eq!(run.code, 0, "{}", run.stderr);
        run.stdout.lines().nth(1).unwrap_or_default().to_string()
    };
    let from_to = |old, new| format!("  ~ symbol R1: value {old} -> {new}");
    assert_eq!(line(&["diff"]), from_to(470, 560));
    assert_eq!(line(&["diff", "HEAD~1"]), from_to(330, 560));
    assert_eq!(line(&["diff", "HEAD~1", "HEAD"]), from_to(330, 470));
}

#[test]
fn works_in_a_folder_inside_the_repository() {
    let repository = Repository::with_resistor();
    repository.replace("330", "470");
    // The project is `blink` in the repository; run from elsewhere.
    let run = repository.dir.nova(&["diff", "--path", "blink"]);
    assert!(run.stdout.contains("330 -> 470"), "{}", run.stderr);
}

#[test]
fn a_project_that_was_not_there_yet_is_all_new() {
    let dir = TempDir::new();
    dir.git(&["init", "-q"]);
    dir.write("readme", "x");
    dir.git(&["add", "."]);
    dir.git(&["commit", "-qm", "first"]);
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    common::write_schematic(&dir, "blink/blink.nva_sch");
    let run = dir.nova(&["diff", "--path", "blink"]);
    assert!(run.stdout.contains("+ symbol R1"), "{}", run.stderr);
}

#[test]
fn compares_two_files() {
    let dir = TempDir::new();
    common::write_schematic(&dir, "a.nva_sch");
    let text = dir.read("a.nva_sch").replace("330", "470");
    dir.write("b.nva_sch", &text);
    let run = dir.nova(&["diff", "a.nva_sch", "b.nva_sch"]);
    assert!(run.stdout.contains("value 330 -> 470"), "{}", run.stderr);

    dir.write("c.nva_pcb", "(board\n  (format 1))\n");
    let run = dir.nova(&["diff", "a.nva_sch", "c.nva_pcb"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("not of one kind"), "{}", run.stderr);
}

#[test]
fn says_what_is_wrong_with_a_revision() {
    let repository = Repository::with_resistor();
    let run = repository.nova(&["diff", "nothing"]);
    assert_eq!(run.code, 2);
    assert!(
        run.stderr.contains("no revision \"nothing\""),
        "{}",
        run.stderr
    );
    // Not taken as an option of git.
    let run = repository.nova(&["diff", "--", "--output=stolen"]);
    assert_eq!(run.code, 2);
    assert!(!repository.dir.path("blink/stolen").exists());

    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    let run = dir.nova(&["diff", "--path", "blink"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("git"), "{}", run.stderr);
}

/// On these systems `\\` is a letter of a file name and not a separator.
#[cfg(unix)]
#[test]
fn a_document_name_cannot_lead_out_of_the_project() {
    let repository = Repository::with_resistor();
    common::write_schematic(&repository.dir, "outside.nva_sch");
    let manifest = repository.dir.read("blink/blink.nva_prj");
    let tricky = manifest.replace("blink.nva_sch", "..\\\\outside.nva_sch");
    assert_ne!(manifest, tricky);
    repository.dir.write("blink/blink.nva_prj", &tricky);
    let run = repository.nova(&["diff"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("No such file"), "{}", run.stderr);
}
