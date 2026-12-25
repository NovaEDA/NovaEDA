mod common;

use common::{Repository, TempDir};

#[test]
fn init_makes_a_folder_ready_for_git() {
    let dir = TempDir::new();
    let run = dir.nova(&["git", "init"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(dir.path(".git").is_dir());
    assert_eq!(dir.read(".gitignore"), "*.nva_lck\n*.autosave\n*.tmp\n");
    let attributes = dir.read(".gitattributes");
    for kind in ["prj", "sch", "pcb", "sym", "fp", "mod"] {
        let line = format!("*.nva_{kind} text eol=lf\n");
        assert!(attributes.contains(&line), "{kind}");
    }
}

#[test]
fn init_keeps_what_is_there_and_can_be_run_again() {
    let dir = TempDir::new();
    // The last line has no newline.
    dir.write(".gitignore", "/output\n*.tmp");
    assert_eq!(dir.nova(&["git", "init"]).code, 0);
    assert_eq!(
        dir.read(".gitignore"),
        "/output\n*.tmp\n*.nva_lck\n*.autosave\n"
    );

    let attributes = dir.read(".gitattributes");
    let again = dir.nova(&["git", "init"]);
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert_eq!(again.stdout, "git is already set up\n");
    assert_eq!(
        dir.read(".gitignore"),
        "/output\n*.tmp\n*.nva_lck\n*.autosave\n"
    );
    assert_eq!(dir.read(".gitattributes"), attributes);
}

#[test]
fn init_inside_a_repository_does_not_make_another() {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["git", "init"]).code, 0);
    std::fs::create_dir(dir.path("inner")).unwrap();

    // `-C` runs the command in another folder.
    let run = dir.nova(&["-C", "inner", "git", "init"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!dir.path("inner/.git").exists());
    assert!(dir.path("inner/.gitignore").is_file());
}

#[test]
fn a_missing_folder_is_an_error() {
    let dir = TempDir::new();
    let run = dir.nova(&["-C", "nothing", "git", "init"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.starts_with("error: "), "{}", run.stderr);
}

#[test]
fn setup_registers_the_merge_and_the_check_before_a_commit() {
    let repository = Repository::with_resistor();
    let run = repository.nova(&["git", "setup"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let driver = repository.try_git(&["config", "--local", "merge.nova.driver"]);
    assert!(
        driver.stdout.contains("git merge -- %O %A %B %P"),
        "{}",
        driver.stdout
    );
    let attributes = repository.dir.read("blink/.gitattributes");
    assert!(attributes.contains("*.nva_sch merge=nova"), "{attributes}");
    assert!(attributes.contains("*.nva_pcb merge=nova"), "{attributes}");
    assert!(repository.dir.path(".git/hooks/pre-commit").is_file());

    let again = repository.nova(&["git", "setup"]);
    assert_eq!(again.code, 0, "{}", again.stderr);
    assert_eq!(repository.dir.read("blink/.gitattributes"), attributes);

    // Taking it away leaves nothing behind but the attributes, which are
    // shared with others.
    let removed = repository.nova(&["git", "setup", "--remove"]);
    assert_eq!(removed.code, 0, "{}", removed.stderr);
    let driver = repository.try_git(&["config", "--local", "merge.nova.driver"]);
    assert_eq!((driver.code, driver.stdout.as_str()), (1, ""));
    assert!(!repository.dir.path(".git/hooks/pre-commit").exists());
    assert_eq!(repository.nova(&["git", "setup", "--remove"]).code, 0);
}

#[test]
fn setup_keeps_a_hook_that_is_not_its_own() {
    let repository = Repository::with_resistor();
    let hook = "#!/bin/sh\necho mine\n";
    repository.dir.write(".git/hooks/pre-commit", hook);
    let run = repository.nova(&["git", "setup"]);
    assert_eq!(run.code, 1);
    assert!(
        run.stdout.contains("nova git hook pre-commit"),
        "{}",
        run.stdout
    );
    assert_eq!(repository.nova(&["git", "setup", "--remove"]).code, 0);
    assert_eq!(repository.dir.read(".git/hooks/pre-commit"), hook);
}

#[test]
fn hooks_shared_with_other_repositories_are_left_alone() {
    let repository = Repository::with_resistor();
    let shared = repository.dir.path("shared-hooks");
    std::fs::create_dir(&shared).unwrap();
    repository.git(&["config", "core.hooksPath", shared.to_str().unwrap()]);
    let run = repository.nova(&["git", "setup"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stdout.contains("core.hooksPath"), "{}", run.stdout);
    assert_eq!(std::fs::read_dir(&shared).unwrap().count(), 0);
}

#[test]
fn a_commit_of_a_broken_file_is_stopped() {
    let repository = Repository::with_resistor();
    assert_eq!(repository.nova(&["git", "setup"]).code, 0);
    repository.commit("setup");

    let good = repository.schematic();
    repository
        .dir
        .write("blink/blink.nva_sch", "(schematic\n  (format 1)\n");
    repository.git(&["add", "."]);
    // What is committed counts, not what is in the folder.
    repository.dir.write("blink/blink.nva_sch", &good);
    let commit = repository.try_git(&["commit", "-qm", "broken"]);
    assert_eq!(commit.code, 1);
    let output = format!("{}{}", commit.stdout, commit.stderr);
    assert!(output.contains("blink/blink.nva_sch:"), "{output}");

    repository.git(&["add", "."]);
    repository.dir.write("notes.txt", "x");
    repository.commit("fine");
}

#[test]
fn a_file_with_a_name_git_would_quote_is_checked() {
    let repository = Repository::with_resistor();
    let name = match cfg!(windows) {
        // Quotes cannot be in a name there.
        true => "\u{fc} b.nva_sch",
        false => "a \"b\"\t.nva_sch",
    };
    repository.dir.write(name, "(oops");
    repository.git(&["add", "."]);
    let run = repository.nova(&["git", "hook", "pre-commit"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stdout.contains(".nva_sch:1:"), "{}", run.stdout);
}
