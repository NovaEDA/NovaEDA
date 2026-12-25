mod common;

use common::TempDir;

#[test]
fn starts_a_library_of_each_kind() {
    let dir = TempDir::new();
    for (kind, file) in [
        ("symbol", "LED.nva_sym"),
        ("footprint", "LED.nva_fp"),
        ("module", "LED.nva_mod"),
    ] {
        let run = dir.nova(&["lib", "new", kind, "LED"]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert_eq!(run.stdout, format!("created {file}\n"));
    }
    // The three go together and have nothing wrong with them.
    let run = dir.nova(&["lib", "check"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    let run = dir.nova(&["fmt", "--check"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    let run = dir.nova(&["lib", "show", "LED/LED", "LED.nva_mod"]);
    assert!(run.stdout.contains("footprint: LED"), "{}", run.stdout);
}

#[test]
fn a_footprint_that_comes_along_is_written_as_it_is() {
    let dir = TempDir::new();
    let run = dir.nova(&["lib", "new", "footprint", "SOIC-8"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let text = dir.read("SOIC-8.nva_fp");
    assert_eq!(text.matches("(land ").count(), 8, "{text}");
    assert_eq!(dir.nova(&["fmt", "--check"]).code, 0);
}

#[test]
fn never_takes_the_place_of_a_file() {
    let dir = TempDir::new();
    dir.write("LED.nva_fp", "mine\n");
    let run = dir.nova(&["lib", "new", "footprint", "LED"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("LED.nva_fp"), "{}", run.stderr);
    assert_eq!(dir.read("LED.nva_fp"), "mine\n");
}

#[test]
fn refuses_a_name_that_is_not_a_file_name() {
    let dir = TempDir::new();
    for name in ["../LED", "a/b", "a\\b", " "] {
        let run = dir.nova(&["lib", "new", "symbol", name]);
        assert_eq!(run.code, 2, "{name}: {}", run.stdout);
        assert!(run.stderr.contains("cannot be used"), "{}", run.stderr);
    }
    assert!(dir.entries().is_empty(), "{:?}", dir.entries());
}
