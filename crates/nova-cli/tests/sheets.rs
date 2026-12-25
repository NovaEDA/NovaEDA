//! Designs with a schematic of several sheets.

mod common;

use common::{Run, TempDir};

/// A resistor, an ID, a reference and a value.
fn resistor(number: u8, reference: &str, value: &str) -> String {
    format!(
        "  (symbol \"00000000-0000-4000-8000-{number:012}\" :lib \"std/Passive/R\" \
         :ref \"{reference}\" :value \"{value}\" :at 25.4mm 25.4mm :turn 0deg)\n"
    )
}

fn sheet(name: &str, lines: &str) -> String {
    let lines = lines.trim_end();
    format!("(schematic\n  (format 1)\n  (name \"{name}\")\n{lines})\n")
}

/// A repository with the project `blink`: `R?` on its first sheet, and `R1` on
/// the sheet `Power`.
fn project() -> TempDir {
    let dir = TempDir::new();
    dir.git(&["init", "-q", "-b", "main"]);
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    dir.write(
        "blink/blink.nva_sch",
        &sheet("Main", &resistor(1, "R?", "330")),
    );
    let power = sheet("Power", &resistor(2, "R1", "10k"));
    dir.write("blink/sheets/power.nva_sch", &power);
    let manifest = dir.read("blink/blink.nva_prj");
    let more = manifest.replace(
        "schematics = []",
        "schematics = [\"./sheets/power.nva_sch\"]",
    );
    assert_ne!(more, manifest);
    dir.write("blink/blink.nva_prj", &more);
    dir.git(&["add", "."]);
    dir.git(&["commit", "-qm", "first"]);
    dir
}

fn works(run: Run) -> String {
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    run.stdout
}

#[test]
fn the_symbols_of_every_sheet_are_listed() {
    let dir = project();
    let list = works(dir.nova(&["sch", "list", "blink"]));
    let lines: Vec<&str> = list.lines().collect();
    assert_eq!(lines.len(), 3, "{list}");
    assert!(
        lines[0].starts_with("R1") && lines[0].ends_with("Power"),
        "{list}"
    );
    assert!(
        lines[1].starts_with("R?") && lines[1].ends_with("Main"),
        "{list}"
    );
    let json = works(dir.nova(&["--json", "sch", "list", "blink"]));
    assert!(json.contains("\"sheet\": \"Power\""), "{json}");

    let info = works(dir.nova(&["info", "blink"]));
    assert!(info.contains("sheets:    2\n"), "{info}");
    assert!(info.contains("symbols:   2\n"), "{info}");
}

#[test]
fn numbers_go_over_all_sheets_and_only_changed_files_are_written() {
    let dir = project();
    let power = dir.read("blink/sheets/power.nva_sch");
    let said = works(dir.nova(&["sch", "annotate", "blink"]));
    assert!(said.contains("R? -> R2"), "{said}");
    assert!(dir.read("blink/blink.nva_sch").contains(":ref \"R2\""));
    assert_eq!(dir.read("blink/sheets/power.nva_sch"), power);
}

#[test]
fn a_change_on_any_sheet_is_found() {
    let dir = project();
    let power = dir.read("blink/sheets/power.nva_sch");
    dir.write("blink/sheets/power.nva_sch", &power.replace("10k", "22k"));
    let said = works(dir.nova(&["diff", "--path", "blink"]));
    assert_eq!(
        said,
        "schematic:\n  ~ symbol R1: value 10k -> 22k\n1 change\n"
    );

    // Two sheets that use one ID cannot be compared.
    dir.write(
        "blink/sheets/power.nva_sch",
        &power.replace("000000000002", "000000000001"),
    );
    let run = dir.nova(&["diff", "--path", "blink"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(
        run.stderr.contains("sheets/power.nva_sch"),
        "{}",
        run.stderr
    );
}

#[test]
fn a_document_has_a_page_for_each_sheet() {
    let dir = project();
    works(dir.nova(&["export", "pdf", "blink", "-o", "all.pdf"]));
    let pdf = dir.read("all.pdf");
    assert!(pdf.contains("/Count 2 >>"), "{pdf}");
    assert!(pdf.contains("(330) Tj") && pdf.contains("(10k) Tj"));
}

#[test]
fn a_picture_is_of_one_sheet() {
    let dir = project();
    let first = works(dir.nova(&["export", "svg", "blink"]));
    assert!(first.contains("330") && !first.contains("10k"));
    let power = works(dir.nova(&["export", "svg", "blink", "--sheet", "power"]));
    assert!(power.contains("10k") && !power.contains("330"));

    let said = works(dir.nova(&["export", "svg", "blink", "-o", "main.svg"]));
    assert_eq!(said, "wrote main.svg: 1 symbol, sheet Main of 2\n");
    let run = dir.nova(&["export", "svg", "blink", "--sheet", "Audio"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("no sheet \"Audio\"") && run.stderr.contains("Main, Power"));
}
