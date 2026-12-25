use std::fs;
use std::path::PathBuf;

use nova_parser::parser::prj_parser::create_prj;
use nova_parser::parser::project::{Library, LibraryFile, load_libraries};
use uuid::Uuid;

const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../example/files");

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

    /// What was read, as `path kind name`, with paths below this folder.
    fn describe(&self, files: &[LibraryFile]) -> Vec<String> {
        (files.iter())
            .map(|file| {
                let path = file.path.strip_prefix(&self.0).unwrap();
                let path = path.to_str().unwrap().replace('\\', "/");
                match &file.library {
                    Library::Symbols(library) => format!("{path} symbols {}", library.name),
                    Library::Footprint(footprint) => {
                        format!("{path} footprint {}", footprint.name)
                    }
                    Library::Modules(modules) => {
                        let names: Vec<_> = modules.iter().map(|m| m.name.as_str()).collect();
                        format!("{path} modules {}", names.join(" "))
                    }
                }
            })
            .collect()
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

#[test]
fn reads_every_library_below_a_folder_in_path_order() {
    let dir = TempDir::new();
    dir.write("chips.nva_mod", &example("chips.nva_mod"));
    dir.write("b/footprint.nva_fp", &example("footprint.nva_fp"));
    dir.write("a/symbol-lib.nva_sym", &example("symbol-lib.nva_sym"));
    // Not libraries, so they are not read.
    dir.write("broken.nva_sch", "(");
    dir.write("notes.txt", "(");

    let files = load_libraries(&dir.0).unwrap();
    assert_eq!(
        dir.describe(&files),
        [
            "a/symbol-lib.nva_sym symbols basic",
            "b/footprint.nva_fp footprint R_0603",
            "chips.nva_mod modules R_0603",
        ]
    );
}

#[test]
fn reads_only_the_library_folders_of_a_project() {
    let dir = TempDir::new();
    let root = dir.0.join("blink");
    create_prj(&root, "blink").unwrap();
    dir.write("blink/lib/chips.nva_mod", &example("chips.nva_mod"));
    dir.write("blink/outside.nva_fp", &example("footprint.nva_fp"));
    dir.write("blink/blink.nva_sch", "(");

    for path in [root.clone(), root.join("blink.nva_prj")] {
        let files = load_libraries(&path).unwrap();
        assert_eq!(
            dir.describe(&files),
            ["blink/lib/chips.nva_mod modules R_0603"]
        );
    }
}

#[test]
fn reads_one_library_file() {
    let dir = TempDir::new();
    dir.write("chips.nva_mod", &example("chips.nva_mod"));
    let files = load_libraries(dir.0.join("chips.nva_mod")).unwrap();
    assert_eq!(dir.describe(&files), ["chips.nva_mod modules R_0603"]);
}

#[test]
fn refuses_what_is_not_a_library() {
    let dir = TempDir::new();
    dir.write("a.nva_sch", "(schematic\n  (format 1))\n");
    let error = load_libraries(dir.0.join("a.nva_sch")).unwrap_err();
    assert!(error.to_string().contains("not a library file"), "{error}");
    let error = load_libraries(dir.0.join("nowhere.nva_sym")).unwrap_err();
    assert!(error.to_string().contains("cannot read"), "{error}");
}

#[test]
fn reports_every_problem_and_every_repeated_name() {
    let dir = TempDir::new();
    dir.write("one.nva_fp", &example("footprint.nva_fp"));
    dir.write("two.nva_fp", &example("footprint.nva_fp"));
    dir.write("broken.nva_sym", "(");
    let problems = load_libraries(&dir.0).unwrap_err().problems;
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems[0].path.ends_with("broken.nva_sym"));
    assert!(problems[1].path.ends_with("two.nva_fp"));
    assert!(problems[1].message.contains("is also in"), "{problems:?}");
}
