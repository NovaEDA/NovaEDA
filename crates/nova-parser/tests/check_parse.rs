use std::fs;
use std::path::{Path, PathBuf};

use nova_parser::parser::check_parse::{Report, check, check_dir, check_file};
use nova_parser::parser::prj_parser::create_prj;
use uuid::Uuid;

const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../example/files");

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("nova-{}", Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        TempDir(path)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn names(base: &Path, paths: &[PathBuf]) -> Vec<String> {
    let relative = |p: &PathBuf| {
        let path = p.strip_prefix(base).unwrap().to_string_lossy();
        path.replace('\\', "/")
    };
    paths.iter().map(relative).collect()
}

fn messages(report: &Report) -> String {
    let lines: Vec<_> = report.problems.iter().map(ToString::to_string).collect();
    lines.join("\n")
}

#[test]
fn the_examples_have_no_problems() {
    let report = check(EXAMPLES);
    assert!(report.is_ok(), "{}", messages(&report));
    assert_eq!(report.checked.len(), 6, "{:?}", report.checked);
    assert!(report.skipped.is_empty());
}

#[test]
fn tells_a_file_from_a_folder() {
    let file = Path::new(EXAMPLES).join("footprint.nva_fp");
    assert_eq!(check(&file).checked, std::slice::from_ref(&file));
    assert_eq!(check_file(&file).checked, std::slice::from_ref(&file));
    assert!(check_dir(EXAMPLES).checked.len() > 1);
    assert!(!check_file(EXAMPLES).is_ok(), "a folder is not a file");
    assert!(!check_dir(&file).is_ok(), "a file is not a folder");
}

#[test]
fn checks_every_nova_file_below_a_folder() {
    let dir = TempDir::new();
    dir.write("a.nva_prj", "format_version = \"1.0.0\"\n[project\n");
    dir.write("b.nva_sch", "(schematic\n  (format 1)\n  (oops))\n");
    dir.write("c.nva_pcb", "(board\n  (format 1)\n");
    dir.write("good.nva_sch", "(schematic (format 1))");
    dir.write(
        "lib/d.nva_sym",
        "(symbols \"d\"\n  (format 1)\n  (symbol \"x\"\n    (link :note \"/a.pdf\")))\n",
    );
    dir.write("lib/deep/e.nva_fp", "(footprint \"e\"\n  (format 9))\n");
    dir.write(
        "lib/f.nva_mod",
        "{\n  \"format_version\": \"1.0.0\",\n  \"modules\": [}\n",
    );
    dir.write("g.nva_lck", "anything");
    dir.write("notes.txt", "(");

    let report = check(&dir.0);
    assert_eq!(
        names(&dir.0, &report.checked),
        [
            "a.nva_prj",
            "b.nva_sch",
            "c.nva_pcb",
            "good.nva_sch",
            "lib/d.nva_sym",
            "lib/deep/e.nva_fp",
            "lib/f.nva_mod",
        ]
    );
    assert_eq!(names(&dir.0, &report.skipped), ["g.nva_lck"]);

    let found: Vec<_> = report
        .problems
        .iter()
        .map(|p| (p.path.file_name().unwrap().to_str().unwrap(), p.line))
        .collect();
    assert_eq!(
        found,
        [
            ("a.nva_prj", Some(2)),
            ("b.nva_sch", Some(3)),
            ("c.nva_pcb", Some(1)),
            ("d.nva_sym", Some(4)),
            ("e.nva_fp", None),
            ("f.nva_mod", Some(3)),
        ],
        "{}",
        messages(&report)
    );
    assert!(messages(&report).contains("b.nva_sch:3:3: unknown entry `oops`"));
    assert!(messages(&report).contains("e.nva_fp: Unsupported"));
}

#[test]
fn checks_inside_a_module_file() {
    let good = fs::read_to_string(format!("{EXAMPLES}/chips.nva_mod")).unwrap();
    let dir = TempDir::new();
    let check_text = |text: &str| check(dir.write("m.nva_mod", text));
    assert!(check_text(&good).is_ok());
    assert!(check_text(&format!("\u{feff}{good}")).is_ok());

    let mut twice: serde_json::Value = serde_json::from_str(&good).unwrap();
    let copy = twice["modules"][0].clone();
    twice["modules"].as_array_mut().unwrap().push(copy);

    for (text, expected) in [
        (
            good.replace(r#"(footprint \"R_0603"#, r#"(footprint \"R_0402"#),
            "is named \"R_0402\"",
        ),
        (
            good.replace("(land 1 :smd", "(land 1 :sm"),
            "`fp`: line 4, column 3",
        ),
        (good.replace("(box :from", "(bx :from"), "`sym`: line 5"),
        (
            good.replace(r#" :footprint \"R_0603\""#, ""),
            "Resistor/0603 in `sym` does not name the footprint",
        ),
        (twice.to_string(), "used twice"),
        (good.replace("\"1.0.0\"", "\"2.0.0\""), "version: 2.0.0"),
        (good.replace("\"name\":", "\"nom\":"), "unknown field `nom`"),
    ] {
        let report = check_text(&text);
        assert!(
            messages(&report).contains(expected),
            "{expected}: {}",
            messages(&report)
        );
    }
}

#[test]
fn reports_what_cannot_be_checked() {
    let dir = TempDir::new();
    let report = check(dir.0.join("nothing"));
    assert!(
        messages(&report).contains("cannot read"),
        "{}",
        messages(&report)
    );
    for name in ["notes.txt", "a.nva_lck"] {
        let report = check(dir.write(name, "x"));
        assert!(messages(&report).contains("not a Nova file"), "{name}");
        assert!(report.checked.is_empty());
    }
    let empty = TempDir::new();
    let report = check(&empty.0);
    assert!(report.is_ok() && report.checked.is_empty());
}

#[test]
fn a_new_project_has_no_problems() {
    let dir = TempDir::new();
    create_prj(&dir.0, "blink").unwrap();
    let report = check(&dir.0);
    assert!(report.is_ok(), "{}", messages(&report));
    assert_eq!(
        names(&dir.0, &report.checked),
        ["blink.nva_pcb", "blink.nva_prj", "blink.nva_sch"]
    );
}

#[test]
fn keeps_path_order_with_many_files() {
    let dir = TempDir::new();
    let expected: Vec<_> = (0..100).map(|n| format!("{n:03}.nva_sch")).collect();
    for (n, name) in expected.iter().enumerate() {
        // Files of different sizes finish in a different order.
        let filler = "\n".repeat((100 - n) * 200);
        dir.write(name, &format!("(schematic (format 1){filler} (oops))"));
    }
    let report = check(&dir.0);
    let found: Vec<_> = report.problems.iter().map(|p| p.path.clone()).collect();
    assert_eq!(names(&dir.0, &found), expected);
}
