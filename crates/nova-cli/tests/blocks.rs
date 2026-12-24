//! Designs with a sheet that is used twice.

mod common;

use common::{Run, TempDir};

fn works(run: Run) -> String {
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    run.stdout
}

/// The project `amp`: `R1` on its first sheet, and the sheet `Channel` with
/// `R2` between a port and ground, which the blocks `Left` and `Right` show.
fn project() -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "amp", "--no-git"]).code, 0);
    let symbol = |number: u8, reference: &str, value: &str| {
        format!(
            "  (symbol \"00000000-0000-4000-8000-{number:012}\" :lib \"std/Passive/R\" \
             :ref \"{reference}\" :value \"{value}\" :at 25.4mm 25.4mm :turn 0deg)\n"
        )
    };
    let block = |number: u8, name: &str, y: &str| {
        format!(
            "  (block \"00000000-0000-4000-8000-{number:012}\" :name \"{name}\" \
             :sheet \"sheets/channel.nva_sch\" :at 50.8mm {y} :size 12.7mm 12.7mm\n    \
             (pin \"IN\" :at 50.8mm {y}))\n"
        )
    };
    let main = [
        symbol(1, "R1", "330"),
        block(11, "Left", "50.8mm"),
        block(12, "Right", "76.2mm"),
    ];
    let main = format!(
        "(schematic\n  (format 1)\n  (name \"Main\")\n{})\n",
        main.concat()
    );
    dir.write("amp/amp.nva_sch", &main);
    let channel = format!(
        "(schematic\n  (format 1)\n  (name \"Channel\")\n{}  \
         (label \"00000000-0000-4000-8000-000000000021\" :name \"IN\" :kind port :at 25.4mm 21.59mm))\n",
        symbol(2, "R2", "10k")
    );
    dir.write("amp/sheets/channel.nva_sch", &channel);
    let manifest = dir.read("amp/amp.nva_prj");
    let more = manifest.replace(
        "schematics = []",
        "schematics = [\"./sheets/channel.nva_sch\"]",
    );
    assert_ne!(more, manifest);
    dir.write("amp/amp.nva_prj", &more);
    dir
}

#[test]
fn the_symbols_of_a_sheet_are_listed_for_each_time() {
    let dir = project();
    let list = works(dir.nova(&["sch", "list", "amp"]));
    let ends = |start: &str, end: &str| {
        let mut lines = list.lines();
        lines.any(|line| line.starts_with(start) && line.ends_with(end))
    };
    assert!(ends("R1", "Main") && ends("R2", "Left"), "{list}");
    assert!(
        ends("R2", "Right") && ends("3 symbols", "0 wires"),
        "{list}"
    );
    let json = works(dir.nova(&["--json", "sch", "list", "amp"]));
    assert!(json.contains("\"sheet\": \"Right\""), "{json}");
    let info = works(dir.nova(&["info", "amp"]));
    assert!(info.contains("sheets:    3\n"), "{info}");
    assert!(info.contains("symbols:   3\n"), "{info}");
}

#[test]
fn every_copy_gets_a_number_of_its_own() {
    let dir = project();
    let channel = dir.read("amp/sheets/channel.nva_sch");
    let said = works(dir.nova(&["sch", "annotate", "amp"]));
    assert!(said.contains("R2 -> R3"), "{said}");
    // What the copy is called is kept with the block.
    assert_eq!(dir.read("amp/sheets/channel.nva_sch"), channel);
    let main = dir.read("amp/amp.nva_sch");
    assert!(main.contains("(ref \"R3\""), "{main}");
    let nets = dir.nova(&["sch", "nets", "amp"]).stdout;
    assert!(nets.contains("R2.1") && nets.contains("R3.1"), "{nets}");
    let bom = works(dir.nova(&["export", "bom", "amp"]));
    assert!(bom.contains("R2") && bom.contains("R3"), "{bom}");
}

#[test]
fn a_document_has_a_page_for_each_time() {
    let dir = project();
    works(dir.nova(&["sch", "annotate", "amp"]));
    let said = works(dir.nova(&["export", "pdf", "amp", "-o", "all.pdf"]));
    assert_eq!(said, "wrote all.pdf: 3 symbols\n");
    let pdf = dir.read("all.pdf");
    assert!(pdf.contains("/Count 3 >>"), "{pdf}");
    assert!(pdf.contains("(R2) Tj") && pdf.contains("(R3) Tj"));
}

#[test]
fn a_picture_is_of_one_block() {
    let dir = project();
    works(dir.nova(&["sch", "annotate", "amp"]));
    let picture = |sheet: &str| works(dir.nova(&["export", "svg", "amp", "--sheet", sheet]));
    assert!(picture("left").contains(">R2<"));
    assert!(picture("Right").contains(">R3<"));
    // The sheet by itself is that of the first block.
    assert_eq!(picture("Channel"), picture("Left"));
    let run = dir.nova(&["export", "svg", "amp", "--sheet", "Audio"]);
    assert!(run.stderr.contains("Main, Left, Right"), "{}", run.stderr);
}
