mod common;

use common::TempDir;
use nova_core::{Entry, Footprint, Module, ModuleLibrary, SymbolInfo, SymbolLibrary};
use nova_parser::parser::mod_parser::serialize_mod;

/// A symbol library with one part, `R`, on the footprint `footprint`.
fn symbols(footprint: &str) -> String {
    format!(
        "(symbols \"basic\"\n  (format 1)\n  (symbol \"R\" :footprint \"{footprint}\"\n    \
         (link :datasheet \"docs/r.pdf\")\n    (link :note \"https://example.com/n\")))\n"
    )
}

fn footprint(name: &str) -> String {
    format!("(footprint \"{name}\"\n  (format 1)\n  (solid \"r.step\"))\n")
}

/// Symbols in `sym/` and a footprint in `fp/`.
fn parts() -> TempDir {
    let dir = TempDir::new();
    dir.write("sym/r.nva_sym", &symbols("R_0603"));
    dir.write("fp/r.nva_fp", &footprint("R_0603"));
    std::fs::create_dir(dir.path("out")).unwrap();
    dir
}

const PACK: [&str; 6] = [
    "lib",
    "pack",
    "sym/r.nva_sym",
    "fp/r.nva_fp",
    "-o",
    "out/all.nva_mod",
];

#[test]
fn packs_a_module_whose_paths_still_lead_to_the_same_files() {
    let dir = parts();
    let run = dir.nova(&PACK);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "packed R_0603 into out/all.nva_mod\n");

    let module = dir.read("out/all.nva_mod");
    assert!(module.contains("../sym/docs/r.pdf"), "{module}");
    assert!(module.contains("https://example.com/n"), "{module}");
    assert!(module.contains("../fp/r.step"), "{module}");
}

#[test]
fn adds_to_a_module_file_that_is_there() {
    let dir = parts();
    assert_eq!(dir.nova(&PACK).code, 0);
    dir.write("sym/r.nva_sym", &symbols("R_0402"));
    dir.write("fp/r.nva_fp", &footprint("R_0402"));
    let run = dir.nova(&PACK);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let run = dir.nova(&["lib", "list", "out/all.nva_mod"]);
    assert!(
        run.stdout.ends_with("2 parts, 2 footprints\n"),
        "{}",
        run.stdout
    );

    // The same name again changes nothing.
    let before = dir.read("out/all.nva_mod");
    let run = dir.nova(&PACK);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("already has"), "{}", run.stderr);
    assert_eq!(dir.read("out/all.nva_mod"), before);
}

#[test]
fn symbols_must_name_the_footprint_they_are_packed_with() {
    let dir = parts();
    dir.write("fp/r.nva_fp", &footprint("R_1206"));
    let run = dir.nova(&PACK);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(
        run.stderr.contains("does not name the footprint"),
        "{}",
        run.stderr
    );
    assert!(!dir.path("out/all.nva_mod").exists());
}

#[test]
fn a_module_is_only_written_to_a_module_file() {
    let dir = parts();
    let run = dir.nova(&[
        "lib",
        "pack",
        "sym/r.nva_sym",
        "fp/r.nva_fp",
        "-o",
        "sym/r.nva_sym",
    ]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("must be a .nva_mod"), "{}", run.stderr);
    assert_eq!(dir.read("sym/r.nva_sym"), symbols("R_0603"));
}

#[test]
fn unpacks_every_module_under_its_own_name() {
    let dir = parts();
    assert_eq!(dir.nova(&PACK).code, 0);
    let run = dir.nova(&["lib", "unpack", "out/all.nva_mod", "-o", "un/packed"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stdout.ends_with("unpacked 1 module into un/packed\n"),
        "{}",
        run.stdout
    );

    // Named after the module, so that `R_0603/R` still means this part.
    let symbols = dir.read("un/packed/R_0603.nva_sym");
    assert!(symbols.starts_with("(symbols \"R_0603\""), "{symbols}");
    assert!(symbols.contains("../../sym/docs/r.pdf"), "{symbols}");
    let footprint = dir.read("un/packed/R_0603.nva_fp");
    assert!(footprint.contains("../../fp/r.step"), "{footprint}");
    let run = dir.nova(&["lib", "check", "un/packed"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
}

#[test]
fn unpacking_writes_nothing_if_one_file_is_there() {
    let dir = parts();
    assert_eq!(dir.nova(&PACK).code, 0);
    dir.write("un/R_0603.nva_fp", "mine\n");
    let run = dir.nova(&["lib", "unpack", "out/all.nva_mod", "-o", "un"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("already exists"), "{}", run.stderr);
    assert_eq!(dir.read("un/R_0603.nva_fp"), "mine\n");
    assert!(!dir.path("un/R_0603.nva_sym").exists());
}

/// A module file, as someone else could make it, with these module names.
fn modules(names: &[&str]) -> String {
    let modules = names.iter().map(|&name| {
        let symbol = SymbolInfo {
            name: "R".into(),
            footprint: Some(name.into()),
            ..SymbolInfo::default()
        };
        Module {
            name: name.into(),
            symbols: SymbolLibrary {
                name: "basic".into(),
                entries: vec![Entry::Symbol(symbol)],
            },
            footprint: Footprint {
                name: name.into(),
                about: None,
                lands: Vec::new(),
                ink: Vec::new(),
                keepout: None,
                solid: None,
            },
        }
    });
    let library = ModuleLibrary {
        modules: modules.collect(),
    };
    serialize_mod(&library).unwrap()
}

#[test]
fn a_module_cannot_choose_where_it_is_written() {
    // `\` separates folders on Windows, and `C:` there names another drive.
    for name in ["..\\escape", "..", "C:escape", "a:b"] {
        let dir = TempDir::new();
        dir.write("a.nva_mod", &modules(&[name]));
        let run = dir.nova(&["lib", "unpack", "a.nva_mod", "-o", "un"]);
        assert_eq!(run.code, 2, "{name}: {}", run.stdout);
        assert!(run.stderr.contains("cannot be used"), "{}", run.stderr);
        assert_eq!(dir.entries(), ["a.nva_mod"]);
    }
}

#[test]
fn names_that_differ_only_in_case_would_share_their_files() {
    let dir = TempDir::new();
    dir.write("a.nva_mod", &modules(&["a", "A"]));
    let run = dir.nova(&["lib", "unpack", "a.nva_mod", "-o", "un"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(run.stderr.contains("same files"), "{}", run.stderr);
    assert_eq!(dir.entries(), ["a.nva_mod"]);
}
