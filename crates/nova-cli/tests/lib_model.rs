//! Linking footprints to 3D models.

mod common;

use common::TempDir;
use nova_parser::parser::fp_parser::parse_fp;
use nova_parser::parser::mod_parser::parse_mod;

fn module(name: &str) -> String {
    format!(
        r#"{{
      "name": "{name}",
      "sym": ["(symbols \"basic\"", "  (format 1)", "  (symbol \"R\" :footprint \"{name}\"))"],
      "fp": ["(footprint \"{name}\"", "  (format 1)", "  (land 1 :smd :rect :at 0mm 0mm :size 1mm 1mm))"]
    }}"#
    )
}

/// A module file in `lib/` with these modules, and models in `models/`.
fn library(names: &[&str]) -> TempDir {
    let dir = TempDir::new();
    let modules: Vec<_> = names.iter().map(|name| module(name)).collect();
    let modules = modules.join(",\n");
    let text = format!("{{\"format_version\": \"1.0.0\", \"modules\": [{modules}]}}\n");
    dir.write("lib/chips.nva_mod", &text);
    for model in ["models/r.step", "models/Big.STP", "models/r.pdf"] {
        dir.write(model, "ISO-10303-21;\n");
    }
    dir
}

fn solids(dir: &TempDir) -> Vec<Option<String>> {
    let modules = parse_mod(dir.path("lib/chips.nva_mod")).unwrap().modules;
    let solids = modules.into_iter().map(|module| module.footprint.solid);
    solids.collect()
}

#[test]
fn a_module_is_linked_to_a_model_and_unlinked() {
    let dir = library(&["R_0603"]);
    let file = "lib/chips.nva_mod";
    let run = dir.nova(&["lib", "model", file]);
    assert_eq!((run.code, &*run.stderr), (0, ""));
    assert!(run.stdout.contains("R_0603  -"), "{}", run.stdout);
    assert!(run.stdout.ends_with("1 footprint, 0 with a 3D model\n"));

    let before = parse_mod(dir.path(file)).unwrap();
    let run = dir.nova(&["lib", "model", file, "models/r.step"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "linked R_0603 to ../models/r.step\n");
    assert_eq!(solids(&dir), [Some("../models/r.step".to_string())]);
    // Nothing else is changed.
    let mut after = parse_mod(dir.path(file)).unwrap();
    after.modules[0].footprint.solid = None;
    assert_eq!(after, before);

    // It is the same however the file is named.
    let model = dir.path("models/r.step");
    let run = dir.nova(&["lib", "model", file, model.to_str().unwrap()]);
    assert_eq!(run.stdout, "linked R_0603 to ../models/r.step\n");
    let run = dir.nova(&["lib", "model", file]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("../models/r.step"), "{}", run.stdout);
    assert!(run.stdout.ends_with("1 footprint, 1 with a 3D model\n"));

    // A link that leads nowhere is found.
    std::fs::remove_file(model).unwrap();
    let run = dir.nova(&["lib", "model", file]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert!(run.stdout.contains("not there"), "{}", run.stdout);

    let run = dir.nova(&["lib", "model", file, "--remove"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stdout, "R_0603 has no 3D model\n");
    assert_eq!(solids(&dir), [None]);
}

#[test]
fn a_model_beside_the_file_needs_no_link() {
    let dir = library(&["R_0603"]);
    let file = "lib/chips.nva_mod";
    let before = dir.read(file);
    dir.write("lib/chips.step", "ISO-10303-21;\n");
    let run = dir.nova(&["lib", "model", file]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("R_0603  chips.step"), "{}", run.stdout);
    assert_eq!(dir.read(file), before);

    // It is used again when a link is taken away.
    let run = dir.nova(&["lib", "model", file, "models/r.step"]);
    assert_eq!(run.stdout, "linked R_0603 to ../models/r.step\n");
    let run = dir.nova(&["lib", "model", file, "--remove"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "R_0603 has no link, and uses chips.step beside the file\n"
    );
    assert_eq!(solids(&dir), [None]);

    // In another folder it has to be named.
    let run = dir.nova(&["lib", "unpack", file, "-o", "parts"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    let footprint = parse_fp(dir.path("parts/R_0603.nva_fp")).unwrap();
    assert_eq!(footprint.solid.as_deref(), Some("../lib/chips.step"));
    std::fs::create_dir(dir.path("out")).unwrap();
    let parts = ["parts/R_0603.nva_sym", "parts/R_0603.nva_fp"];
    dir.write("parts/R_0603.stl", "");
    let text = dir.read(parts[1]);
    let text = text.replace("(solid \"../lib/chips.step\")", "");
    dir.write(parts[1], &text);
    let run = dir.nova(&["lib", "pack", parts[0], parts[1], "-o", "out/r.nva_mod"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(dir.read("out/r.nva_mod").contains("../parts/R_0603.stl"));
}

#[test]
fn one_of_several_modules_is_named() {
    let dir = library(&["R_0402", "R_0603"]);
    let link = ["lib", "model", "lib/chips.nva_mod", "models/Big.STP"];
    let run = dir.nova(&link);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(
        run.stderr.contains("--name: R_0402, R_0603"),
        "{}",
        run.stderr
    );
    assert_eq!(solids(&dir), [None, None]);

    let run = dir.nova(&[&link[..], &["--name", "R_0603"]].concat());
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(solids(&dir), [None, Some("../models/Big.STP".to_string())]);

    let run = dir.nova(&[&link[..], &["--name", "R_1206"]].concat());
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(
        run.stderr.contains("no footprint \"R_1206\""),
        "{}",
        run.stderr
    );
}

#[test]
fn a_footprint_by_itself_is_linked_too() {
    let dir = library(&[]);
    dir.write("lib/r.nva_fp", "(footprint \"R\"\n  (format 1))\n");
    dir.write("lib/r.wrl", "#VRML V2.0 utf8\n");
    let run = dir.nova(&["--json", "lib", "model", "lib/r.nva_fp", "lib/r.wrl"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains(r#""model": "r.wrl""#), "{}", run.stdout);
    let footprint = parse_fp(dir.path("lib/r.nva_fp")).unwrap();
    assert_eq!(footprint.solid.as_deref(), Some("r.wrl"));
}

#[test]
fn what_cannot_be_linked_changes_nothing() {
    let dir = library(&["R_0603"]);
    dir.write("lib/r.nva_sym", "(symbols \"r\"\n  (format 1))\n");
    dir.write("folder.step/inside", "");
    let before = dir.read("lib/chips.nva_mod");
    for (file, model, reason) in [
        ("lib/chips.nva_mod", "models/r.pdf", "not a 3D model"),
        (
            "lib/chips.nva_mod",
            "models/gone.step",
            "models/gone.step: ",
        ),
        ("lib/chips.nva_mod", "folder.step", "this is not a file"),
        (
            "lib/r.nva_sym",
            "models/r.step",
            "there is no footprint in it",
        ),
        ("lib", "models/r.step", "this is not a file"),
    ] {
        let run = dir.nova(&["lib", "model", file, model]);
        assert_eq!(run.code, 2, "{file} {model}: {}", run.stdout);
        assert!(run.stderr.contains(reason), "{}", run.stderr);
    }
    assert_eq!(dir.read("lib/chips.nva_mod"), before);
    let run = dir.nova(&[
        "lib",
        "model",
        "lib/chips.nva_mod",
        "models/r.step",
        "--remove",
    ]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert_eq!(dir.read("lib/chips.nva_mod"), before);
}
