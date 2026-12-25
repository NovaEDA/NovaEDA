//! Paths from footprints to 3D models.

use std::path::{Path, PathBuf};

use nova_core::Module;
use nova_parser::parser::project::{Library, load_libraries};
use nova_parser::parser::solid::{solid_beside, solid_path};

/// A folder for one test, removed when the test ends.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let name = format!("nova-solid-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    fn write(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "").unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_path_leads_from_the_folder_to_the_model() {
    let dir = TempDir::new("path");
    let model = dir.write("lib/models/chip.step");
    for (folder, expected) in [
        ("lib", "models/chip.step"),
        ("lib/models", "chip.step"),
        ("lib/small", "../models/chip.step"),
        ("other/../lib", "models/chip.step"),
    ] {
        let path = solid_path(&model, &dir.0.join(folder)).unwrap();
        assert_eq!(path, expected, "{folder}");
    }
}

#[test]
fn a_model_beside_a_library_is_found_by_its_name() {
    let dir = TempDir::new("beside");
    let file = dir.0.join("lib/chip.nva_mod");
    assert_eq!(solid_beside(&file, "SO_8", true), None);
    dir.write("lib/chip.step");
    assert_eq!(solid_beside(&file, "SO_8", true).unwrap(), "chip.step");
    // It could be of any of several footprints.
    assert_eq!(solid_beside(&file, "SO_8", false), None);
    // The name of the footprint says more than that of the file.
    dir.write("lib/SO_8.step");
    assert_eq!(solid_beside(&file, "SO_8", true).unwrap(), "SO_8.step");
    assert_eq!(solid_beside(&file, "SO_8", false).unwrap(), "SO_8.step");
    // A name does not lead to another folder.
    dir.write("secret.step");
    assert_eq!(solid_beside(&file, "../secret", false), None);
}

#[test]
fn modules_are_loaded_with_the_models_beside_them() {
    let dir = TempDir::new("load");
    let module = |name: &str, solid: &str| {
        format!(
            r#"{{"name": "{name}",
      "sym": ["(symbols \"s\"", "  (format 1)", "  (symbol \"U\" :footprint \"{name}\"))"],
      "fp": ["(footprint \"{name}\"", "  (format 1){solid})"]}}"#
        )
    };
    let write = |file: &str, modules: &[String]| {
        let modules = modules.join(", ");
        let text = format!(r#"{{"format_version": "1.0.0", "modules": [{modules}]}}"#);
        std::fs::write(dir.write(file), text).unwrap();
    };
    let named = module("C", r#" (solid \"mine.step\")"#);
    write("one.nva_mod", &[module("REG_ONE", "")]);
    write("two.nva_mod", &[module("A", ""), module("B", ""), named]);
    for model in ["one.step", "two.step", "B.stl", "C.step"] {
        dir.write(model);
    }
    let files = load_libraries(&dir.0).unwrap();
    let solids: Vec<_> = (files.iter())
        .flat_map(|file| match &file.library {
            Library::Modules(modules) => modules.as_slice(),
            _ => &[],
        })
        .map(|Module { footprint, .. }| (&*footprint.name, footprint.solid.as_deref()))
        .collect();
    let expected = [
        ("REG_ONE", Some("one.step")),
        ("A", None),
        ("B", Some("B.stl")),
        ("C", Some("mine.step")),
    ];
    assert_eq!(solids, expected);
}

#[cfg(unix)]
#[test]
fn a_folder_with_two_names_is_one_folder() {
    let dir = TempDir::new("names");
    let model = dir.write("real/lib/chip.step");
    std::os::unix::fs::symlink(dir.0.join("real"), dir.0.join("named")).unwrap();
    let folder = dir.0.join("named/lib");
    assert_eq!(solid_path(&model, &folder).unwrap(), "chip.step");
    // A folder that is linked into the library stays where it seems to be.
    let model = dir.write("shared/chip.step");
    std::os::unix::fs::symlink(dir.0.join("shared"), dir.0.join("real/lib/models")).unwrap();
    let linked = dir.0.join("real/lib/models/chip.step");
    let path = solid_path(&linked, &dir.0.join("real/lib")).unwrap();
    assert_eq!(path, "models/chip.step");
    assert!(model.is_file());
}

#[test]
fn only_models_that_are_there_have_a_path() {
    let dir = TempDir::new("there");
    let error = |path: &Path| solid_path(path, &dir.0).unwrap_err();
    assert!(error(&dir.write("chip.pdf")).contains("not a 3D model"));
    assert!(error(&dir.write("step")).contains("not a 3D model"));
    assert!(error(&dir.0.join("gone.step")).contains("gone.step: "));
    let inside = dir.write("folder.step/inside");
    assert!(error(inside.parent().unwrap()).contains("not a file"));
}
