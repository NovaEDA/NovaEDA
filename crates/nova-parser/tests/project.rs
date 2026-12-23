use std::fs;
use std::path::{Path, PathBuf};

use nova_parser::parser::prj_parser::create_prj;
use nova_parser::parser::project::{OpenError, open_project};
use uuid::Uuid;

const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../example/files");

struct TempDir(PathBuf);

impl TempDir {
    /// A new project named `blink`.
    fn project() -> Self {
        let path = std::env::temp_dir().join(format!("nova-{}", Uuid::new_v4()));
        create_prj(&path, "blink").unwrap();
        TempDir(path)
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn edit(&self, name: &str, from: &str, to: &str) {
        let text = fs::read_to_string(self.0.join(name)).unwrap();
        assert!(text.contains(from), "{from}");
        self.write(name, &text.replace(from, to));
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

fn problems(path: &Path) -> Vec<String> {
    match open_project(path) {
        Err(OpenError { problems }) => problems.iter().map(ToString::to_string).collect(),
        Ok(opened) => panic!("opened {:?}", opened.project.name),
    }
}

#[test]
fn opens_a_folder_or_the_project_file() {
    for path in [EXAMPLES.to_string(), format!("{EXAMPLES}/demo.nva_prj")] {
        let opened = open_project(&path).unwrap();
        let project = &opened.project;
        assert_eq!(project.name, "demo");
        assert_eq!(project.id, opened.file.manifest().project.project_id);
        assert_eq!(project.schematic.symbols.len(), 2);
        assert_eq!(project.schematic.wires.len(), 1);
        assert_eq!(project.board.parts.len(), 2);
        assert_eq!(project.board.tracks.len(), 1);
    }
}

#[test]
fn reads_every_library_in_the_library_folders() {
    let dir = TempDir::project();
    dir.write("lib/parts.nva_sym", &example("symbol-lib.nva_sym"));
    dir.write("lib/Resistor/R_0603.nva_fp", &example("footprint.nva_fp"));
    dir.write("lib/chips.nva_mod", &example("chips.nva_mod"));
    dir.write("lib/notes.txt", "not a library");

    // `lib/` is listed for symbols and footprints, yet each file is read once.
    let libraries = open_project(&dir.0).unwrap().project.libraries;
    assert_eq!(libraries.symbols.len(), 1);
    assert_eq!(libraries.footprints.len(), 1);
    assert_eq!(libraries.modules.modules.len(), 1);
    assert!(libraries.modules.resolve("R_0603/Resistor/0603").is_some());
}

#[test]
fn a_library_folder_need_not_exist() {
    let dir = TempDir::project();
    fs::remove_dir(dir.0.join("lib")).unwrap();
    let project = open_project(&dir.0).unwrap().project;
    assert!(project.libraries.symbols.is_empty());
    assert!(project.schematic.symbols.is_empty());
}

#[test]
fn reports_everything_that_is_wrong() {
    let dir = TempDir::project();
    dir.write("blink.nva_sch", "(schematic\n  (format 1)\n  (oops))\n");
    fs::remove_file(dir.0.join("blink.nva_pcb")).unwrap();
    dir.write("lib/bad.nva_fp", "(footprint \"x\"\n");

    let found = problems(&dir.0);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(
        found[0].contains("blink.nva_sch:3:3: unknown entry"),
        "{found:?}"
    );
    assert!(found[1].contains("blink.nva_pcb: cannot read"), "{found:?}");
    assert!(found[2].contains("bad.nva_fp:1:1:"), "{found:?}");
}

#[test]
fn refuses_a_module_name_used_in_two_files() {
    let dir = TempDir::project();
    dir.write("lib/a.nva_mod", &example("chips.nva_mod"));
    dir.write("lib/b.nva_mod", &example("chips.nva_mod"));
    let found = problems(&dir.0);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("b.nva_mod: module \"R_0603\" is also in"),
        "{found:?}"
    );
}

#[test]
fn refuses_a_library_or_footprint_name_used_twice() {
    let dir = TempDir::project();
    dir.write("lib/a.nva_sym", &example("symbol-lib.nva_sym"));
    dir.write("lib/b.nva_sym", &example("symbol-lib.nva_sym"));
    dir.write("lib/c.nva_fp", &example("footprint.nva_fp"));
    dir.write("lib/d.nva_fp", &example("footprint.nva_fp"));
    let found = problems(&dir.0);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("b.nva_sym: symbol library"), "{found:?}");
    assert!(
        found[1].contains("d.nva_fp: footprint \"R_0603\" is also in"),
        "{found:?}"
    );
}

#[test]
fn refuses_what_it_cannot_open() {
    let dir = TempDir::project();
    dir.edit(
        "blink.nva_prj",
        "schematics = []",
        "schematics = [\"./more.nva_sch\"]",
    );
    assert!(problems(&dir.0)[0].contains("several schematic sheets"));

    dir.edit("blink.nva_prj", "[project]", "[project");
    assert!(problems(&dir.0)[0].contains("blink.nva_prj:"));

    dir.write("other.nva_prj", "");
    assert!(problems(&dir.0)[0].contains("several `.nva_prj` files"));

    fs::remove_file(dir.0.join("other.nva_prj")).unwrap();
    fs::remove_file(dir.0.join("blink.nva_prj")).unwrap();
    assert!(problems(&dir.0)[0].contains("no `.nva_prj` file"));
    assert!(problems(&dir.0.join("none.nva_prj"))[0].contains("cannot read"));
}
