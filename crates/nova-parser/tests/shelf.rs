use std::fs;
use std::path::{Path, PathBuf};

use nova_parser::parser::fp_parser::parse_fp;
use nova_parser::parser::mod_parser::parse_mod;
use nova_parser::parser::prj_parser::create_prj;
use nova_parser::parser::project::open_project;
use nova_parser::parser::shelf::{Shelf, folder_near, loaded_folder, loads_folder, use_loaded};
use nova_parser::parser::sym_parser::parse_sym;
use uuid::Uuid;

const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../example/files");

/// Two resistors in a group, and a part of a footprint that lies elsewhere.
const SYMBOLS: &str = r#"(symbols "Device"
  (format 1)
  (group "Passive" :prefix "R"
    (symbol "R"
      (box :from -1mm -2mm :to 1mm 2mm))
    (symbol "R_US"
      (box :from -1mm -2mm :to 1mm 2mm)))
  (symbol "Timer" :prefix "U" :footprint "SO_8"
    (box :from -1mm -2mm :to 1mm 2mm)))
"#;

const FOOTPRINT: &str = r#"(footprint "SO_8"
  (format 1)
  (land 1 :smd :rect :at 0mm 0mm :size 1mm 1mm))
"#;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("nova-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// A shelf with files at several depths.
    fn shelf(&self) -> Shelf {
        self.write(
            "std/Resistor/SMD/Chip/chips.nva_mod",
            &example("chips.nva_mod"),
        );
        self.write("std/Device.nva_sym", SYMBOLS);
        self.write("std/Package/SO/Narrow/SO_8.nva_fp", FOOTPRINT);
        self.write("std/README.md", "(");
        Shelf::open(self.0.join("std"))
    }

    /// An empty project.
    fn project(&self) -> PathBuf {
        let root = self.0.join("blink");
        create_prj(&root, "blink").unwrap();
        root
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn example(name: &str) -> String {
    fs::read_to_string(format!("{EXAMPLES}/{name}")).unwrap()
}

/// The library files of a project, below its library folder.
fn files(project: &Path) -> Vec<String> {
    let entries = fs::read_dir(project.join("lib")).into_iter().flatten();
    let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<_> = names.collect();
    names.sort();
    names
}

#[test]
fn finds_libraries_at_any_depth() {
    let dir = TempDir::new();
    let shelf = dir.shelf();
    assert!(shelf.problems().is_empty(), "{:?}", shelf.problems());
    let places: Vec<_> = shelf.files().map(|(place, _)| place.to_string()).collect();
    assert_eq!(places, ["", "Package/SO/Narrow", "Resistor/SMD/Chip"]);

    let symbol = shelf.symbol("R_0603/Resistor/0603").unwrap();
    assert_eq!(symbol.footprint.as_deref(), Some("R_0603"));
    assert_eq!(shelf.symbol("Device/Passive/R").unwrap().name, "R");
    assert!(shelf.symbol("Device/R").is_none());
    assert_eq!(shelf.footprint("R_0603").unwrap().name, "R_0603");
    assert_eq!(shelf.footprint("SO_8").unwrap().name, "SO_8");
    assert!(shelf.footprint("SO_16").is_none());
}

#[test]
fn a_broken_file_does_not_hide_the_others() {
    let dir = TempDir::new();
    dir.write("std/a/b/broken.nva_sym", "(");
    // Of two with the same name, the first is found.
    dir.write("std/z/again.nva_fp", FOOTPRINT);
    let shelf = dir.shelf();
    assert_eq!(shelf.problems().len(), 2, "{:?}", shelf.problems());
    assert!(shelf.symbol("Device/Timer").is_some());
    assert!(shelf.footprint("SO_8").is_some());

    let missing = Shelf::open(dir.0.join("nowhere"));
    assert_eq!(missing.problems().len(), 1);
    assert_eq!(missing.files().count(), 0);
}

#[test]
fn the_folder_is_found_beside_and_above_the_program() {
    let dir = TempDir::new();
    let program = dir.0.join("target/debug/nova");
    assert_eq!(folder_near(&program), None);
    fs::create_dir_all(dir.0.join("library/std")).unwrap();
    assert_eq!(folder_near(&program), Some(dir.0.join("library/std")));
    assert_eq!(
        folder_near(&dir.0.join("nova")),
        Some(dir.0.join("library/std"))
    );
    // Not from anywhere below.
    assert_eq!(folder_near(&dir.0.join("a/b/c/d/e/nova")), None);
}

#[test]
fn a_module_is_taken_into_a_project() {
    let dir = TempDir::new();
    let (shelf, project) = (dir.shelf(), dir.project());
    let taken = shelf.take("R_0603/Resistor/0603", &project).unwrap();
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].path, project.join("lib/R_0603.nva_mod"));
    let module = parse_mod(&taken[0].path).unwrap().modules.remove(0);
    assert_eq!(module.name, "R_0603");

    let libraries = open_project(&project).unwrap().project.libraries;
    assert!(libraries.symbol("R_0603/Resistor/0603").is_some());
    assert!(libraries.footprint("R_0603").is_some());

    // What is there is not taken again.
    assert_eq!(shelf.take("R_0603/Resistor/0603", &project).unwrap(), []);
    assert_eq!(shelf.take("R_0603", &project).unwrap(), []);
}

#[test]
fn a_model_comes_along_with_its_footprint() {
    let dir = TempDir::new();
    // The module names its model, and the footprint has one beside it.
    dir.write("std/Resistor/SMD/Chip/r_0603.step", "a resistor");
    dir.write("std/Package/SO/Narrow/SO_8.step", "a chip");
    let (shelf, project) = (dir.shelf(), dir.project());
    let read = |name: &str| fs::read_to_string(project.join("lib").join(name)).unwrap();

    shelf.take("R_0603", &project).unwrap();
    shelf.take("SO_8", &project).unwrap();
    let module = parse_mod(project.join("lib/R_0603.nva_mod")).unwrap();
    let solid = module.modules[0].footprint.solid.as_deref();
    assert_eq!(solid, Some("R_0603.step"));
    assert_eq!(read("R_0603.step"), "a resistor");
    let footprint = parse_fp(project.join("lib/SO_8.nva_fp")).unwrap();
    assert_eq!(footprint.solid.as_deref(), Some("SO_8.step"));
    assert_eq!(read("SO_8.step"), "a chip");
}

#[test]
fn a_model_of_the_project_is_not_written_over() {
    let dir = TempDir::new();
    dir.write("std/Package/SO/Narrow/SO_8.step", "a chip");
    let (shelf, project) = (dir.shelf(), dir.project());
    dir.write("blink/lib/SO_8.step", "my own");
    let taken = shelf.take("SO_8", &project).unwrap();
    assert_eq!(taken.len(), 1);
    let model = project.join("lib/SO_8.step");
    assert_eq!(fs::read_to_string(&model).unwrap(), "my own");

    // Nothing is left if the footprint cannot be written.
    fs::remove_file(&model).unwrap();
    fs::remove_file(project.join("lib/SO_8.nva_fp")).unwrap();
    fs::create_dir(project.join("lib/SO_8.nva_fp")).unwrap();
    shelf.take("SO_8", &project).unwrap_err();
    assert!(!model.exists());
}

#[test]
fn only_models_of_the_library_come_along() {
    let dir = TempDir::new();
    dir.write("private.step", "a secret");
    let named = FOOTPRINT.replace("(format 1)", "(format 1)\n  (solid \"../../private.step\")");
    dir.write("std/Other/named.nva_fp", &named.replace("SO_8", "NAMED"));
    dir.write(
        "std/Other/LINKED.nva_fp",
        &FOOTPRINT.replace("SO_8", "LINKED"),
    );
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        dir.0.join("private.step"),
        dir.0.join("std/Other/LINKED.step"),
    )
    .unwrap();
    let (shelf, project) = (dir.shelf(), dir.project());
    shelf.take("NAMED", &project).unwrap();
    shelf.take("LINKED", &project).unwrap();
    assert_eq!(files(&project), ["LINKED.nva_fp", "NAMED.nva_fp"]);
}

#[test]
fn only_the_wanted_symbols_of_a_library_are_taken() {
    let dir = TempDir::new();
    let (shelf, project) = (dir.shelf(), dir.project());
    shelf.take("Device/Passive/R", &project).unwrap();
    let file = project.join("lib/Device.nva_sym");
    let library = parse_sym(&file).unwrap();
    // With what it had from its group.
    let symbol = library.resolve("Passive/R").unwrap();
    assert_eq!(symbol.prefix.as_deref(), Some("R"));
    assert!(library.resolve("Passive/R_US").is_none());

    shelf.take("Device/Passive/R_US", &project).unwrap();
    let library = parse_sym(&file).unwrap();
    assert!(library.resolve("Passive/R").is_some());
    assert!(library.resolve("Passive/R_US").is_some());
    assert_eq!(files(&project), ["Device.nva_sym"]);
}

#[test]
fn a_symbol_brings_its_footprint_along() {
    let dir = TempDir::new();
    let (shelf, project) = (dir.shelf(), dir.project());
    let taken = shelf.take("Device/Timer", &project).unwrap();
    assert_eq!(taken.len(), 2);
    assert_eq!(files(&project), ["Device.nva_sym", "SO_8.nva_fp"]);
    let footprint = parse_fp(project.join("lib/SO_8.nva_fp")).unwrap();
    assert_eq!(footprint.lands.len(), 1);
}

#[test]
fn a_footprint_is_taken_alone() {
    let dir = TempDir::new();
    let (shelf, project) = (dir.shelf(), dir.project());
    shelf.take("SO_8", &project).unwrap();
    assert_eq!(files(&project), ["SO_8.nva_fp"]);
}

#[test]
fn what_cannot_be_taken_changes_nothing() {
    let dir = TempDir::new();
    let (shelf, project) = (dir.shelf(), dir.project());
    let error = shelf.take("Device/Nothing", &project).unwrap_err();
    assert!(error.contains("Device/Nothing"), "{error}");
    assert!(files(&project).is_empty());

    // Another library of the project has the name of the module.
    let other = SYMBOLS.replace("\"Device\"", "\"R_0603\"");
    dir.write("blink/lib/mine.nva_sym", &other);
    let error = shelf.take("R_0603/Resistor/0603", &project).unwrap_err();
    assert!(error.contains("mine.nva_sym"), "{error}");
    assert_eq!(files(&project), ["mine.nva_sym"]);

    // A module cannot take in a symbol.
    let chips = example("chips.nva_mod").replace("R_0603", "Device");
    dir.write("blink/lib/chips.nva_mod", &chips);
    let error = shelf.take("Device/Passive/R", &project).unwrap_err();
    assert!(error.contains("chips.nva_mod"), "{error}");
}

#[test]
fn nothing_is_written_outside_of_a_project() {
    let dir = TempDir::new();
    let (shelf, project) = (dir.shelf(), dir.project());
    let manifest = project.join("blink.nva_prj");
    let text = fs::read_to_string(&manifest).unwrap();
    let text = text.replace("lib/", "../elsewhere/");
    fs::write(&manifest, text).unwrap();
    for name in ["R_0603", "SO_8", "Device/Passive/R"] {
        let error = shelf.take(name, &project).unwrap_err();
        assert!(error.contains("outside of the project"), "{error}");
    }
    assert!(!dir.0.join("elsewhere").exists());
}

#[test]
fn the_library_that_was_loaded_last_is_used() {
    let dir = TempDir::new();
    let data = dir.0.join("data");
    assert_eq!(loaded_folder(&data), None);
    for name in ["parts-1", "parts-2"] {
        let folder = loads_folder(&data).join(name).join("std");
        fs::create_dir_all(&folder).unwrap();
        use_loaded(&data, name).unwrap();
        assert_eq!(loaded_folder(&data), Some(folder));
    }

    // Nothing else is taken for it.
    for name in ["parts-3", "../data/library/parts-1", "..", ""] {
        use_loaded(&data, name).unwrap();
        assert_eq!(loaded_folder(&data), None, "{name}");
    }
}
