mod common;

use common::TempDir;

const MODULES: &str = include_str!("../../../example/files/chips.nva_mod");
const RESISTOR: &str = "R_0603/Resistor/0603";

fn symbol(number: u8, reference: &str, y: &str) -> String {
    format!(
        "  (symbol \"00000000-0000-4000-8000-{number:012}\" :lib \"{RESISTOR}\" \
         :ref \"{reference}\" :value \"330\" :at 25.4mm {y} :turn 0deg)\n"
    )
}

fn label(number: u8, name: &str, at: &str) -> String {
    format!("  (label \"11111111-0000-4000-8000-{number:012}\" :name \"{name}\" :at {at})\n")
}

/// A folder holding the project `blink` with this schematic.
fn project(lines: &[String]) -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    let text = format!("(schematic\n  (format 1)\n{})\n", lines.concat());
    dir.write("blink/blink.nva_sch", &text);
    dir.write("blink/lib/chips.nva_mod", MODULES);
    dir
}

/// Two resistors side by side between `IN` and `OUT`. The pins are `3.81mm`
/// above and below the middle of a resistor.
fn pair(first: &str, second: &str) -> TempDir {
    project(&[
        symbol(1, first, "25.4mm"),
        symbol(2, second, "50.8mm"),
        label(1, "IN", "25.4mm 21.59mm"),
        label(2, "IN", "25.4mm 46.99mm"),
        label(3, "OUT", "25.4mm 29.21mm"),
        label(4, "OUT", "25.4mm 54.61mm"),
    ])
}

#[test]
fn erc_says_when_a_circuit_is_sound() {
    let run = pair("R1", "R2").nova(&["erc", "blink"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert_eq!(run.stdout, "no problems\n");
}

#[test]
fn erc_lists_what_is_wrong() {
    let dir = project(&[symbol(1, "R1", "25.4mm")]);
    let run = dir.nova(&["erc", "blink"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "error  R1: pin 1 is not connected\n\
         error  R1: pin 2 is not connected\n\
         2 errors\n"
    );
    let run = dir.nova(&["erc", "blink", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(json["findings"][0]["kind"], "pin-not-connected");
    assert_eq!(json["findings"][0]["level"], "error");
}

#[test]
fn a_schematic_says_what_is_fine() {
    let pin = |number: u32| {
        format!(
            "(exception \"0000000{number}-0000-4000-8000-000000000000\" \
             :rule \"pin-not-connected\" :about \"00000000-0000-4000-8000-000000000001\" \
             :says \"{{1}}: pin {number} is not connected\" :note \"For probes\")"
        )
    };
    let dir = project(&[symbol(1, "R1", "25.4mm"), pin(1)]);
    let run = dir.nova(&["erc", "blink"]);
    assert_eq!(
        (run.code, &*run.stdout),
        (
            1,
            "error  R1: pin 2 is not connected\n1 error, 1 accepted\n"
        )
    );
    let dir = project(&[symbol(1, "R1", "25.4mm"), pin(1), pin(2), pin(3)]);
    let run = dir.nova(&["erc", "blink"]);
    let told = "no problems, 2 accepted, 1 exception not needed\n";
    assert_eq!((run.code, &*run.stdout), (0, told));
    let run = dir.nova(&["erc", "blink", "--verbose"]);
    assert_eq!(
        run.stdout,
        format!(
            "accepted  R1: pin 1 is not connected (For probes)\n\
             accepted  R1: pin 2 is not connected (For probes)\n\
             exception 00000003-0000-4000-8000-000000000000 is not needed: \
             R1: pin 3 is not connected\n{told}"
        )
    );
    let run = dir.nova(&["erc", "blink", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(json["findings"], serde_json::json!([]));
    assert_eq!(json["accepted"][1]["note"], "For probes");
    assert_eq!(json["accepted"][1]["kind"], "pin-not-connected");
    let unused = &json["unused_exceptions"][0];
    assert_eq!(unused["exception"], "00000003-0000-4000-8000-000000000000");
}

#[test]
fn a_schematic_says_how_bad_something_is() {
    let level = |word: &str| format!("(level \"pin-not-connected\" {word})");
    let dir = project(&[level("warning"), symbol(1, "R1", "25.4mm")]);
    let run = dir.nova(&["erc", "blink"]);
    assert_eq!(run.code, 1);
    assert!(run.stdout.ends_with("2 warnings\n"), "{}", run.stdout);
    assert_eq!(dir.nova(&["erc", "blink", "--errors"]).code, 0);
    let dir = project(&[level("off"), symbol(1, "R1", "25.4mm")]);
    let run = dir.nova(&["erc", "blink"]);
    assert_eq!((run.code, &*run.stdout), (0, "no problems\n"));
}

#[test]
fn annotate_numbers_the_new_symbols() {
    let dir = pair("R?", "R1");
    let run = dir.nova(&["sch", "annotate", "blink"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert_eq!(run.stdout, "R? -> R2\nnumbered 1 symbol\n");
    assert!(dir.read("blink/blink.nva_sch").contains(":ref \"R2\""));

    let again = dir.nova(&["sch", "annotate", "blink"]);
    assert_eq!(again.stdout, "every symbol has a number\n");

    let all = dir.nova(&["sch", "annotate", "blink", "--reset"]);
    assert_eq!(all.stdout, "R2 -> R1\nR1 -> R2\nnumbered 2 symbols\n");
}

#[test]
fn annotate_leaves_a_project_alone_that_is_open() {
    let dir = pair("R?", "R1");
    let open = nova_parser::utils::fs::try_lock(&dir.path("blink/blink.nva_lck"));
    let _open = open.unwrap().expect("nobody has it");
    let run = dir.nova(&["sch", "annotate", "blink"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(
        run.stderr.contains("open in another program"),
        "{}",
        run.stderr
    );
    assert!(dir.read("blink/blink.nva_sch").contains(":ref \"R?\""));
}

#[test]
fn exports_the_netlist() {
    let dir = pair("R1", "R2");
    let run = dir.nova(&["export", "netlist", "blink"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    let netlist = concat!(
        "(netlist\n",
        "  (format 1)\n",
        "  (part \"R1\" :value \"330\" :symbol \"R_0603/Resistor/0603\" :footprint \"R_0603\")\n",
        "  (part \"R2\" :value \"330\" :symbol \"R_0603/Resistor/0603\" :footprint \"R_0603\")\n",
        "  (net \"IN\"\n",
        "    (pin \"R1\" \"1\")\n",
        "    (pin \"R2\" \"1\"))\n",
        "  (net \"OUT\"\n",
        "    (pin \"R1\" \"2\")\n",
        "    (pin \"R2\" \"2\")))\n",
    );
    assert_eq!(run.stdout, netlist);

    let run = dir.nova(&["export", "netlist", "blink", "-o", "blink.net"]);
    assert_eq!(run.stdout, "wrote blink.net: 2 parts, 2 nets\n");
    assert_eq!(dir.read("blink.net"), netlist);

    let run = dir.nova(&["export", "netlist", "blink", "-o", "blink/blink.nva_sch"]);
    assert_eq!(run.code, 2);
    assert!(run.stderr.contains("not writing over a Nova file"));
}

#[test]
fn does_not_export_a_netlist_that_would_be_wrong() {
    let dir = pair("R1", "R1");
    let run = dir.nova(&["export", "netlist", "blink", "-o", "blink.net"]);
    assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
    assert_eq!(
        run.stdout,
        "reference R1 is used by 2 symbols\nnot written: 1 problem\n"
    );
    assert!(!dir.path("blink.net").exists());
}

#[test]
fn the_bom_takes_the_footprint_of_the_symbol_first() {
    let dir = project(&[symbol(1, "R1", "25.4mm").replace(":at", ":footprint \"R_0402\" :at")]);
    let run = dir.nova(&["export", "bom", "blink"]);
    assert!(run.stdout.contains("R1,1,330,R_0402,"), "{}", run.stdout);
}

#[test]
fn exports_the_schematic_as_svg_and_pdf() {
    let dir = pair("R1", "R2");
    let run = dir.nova(&["export", "svg", "blink"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert!(run.stdout.starts_with("<svg "), "{}", run.stdout);
    assert!(run.stdout.contains(">R1</text>"), "{}", run.stdout);

    for (format, start) in [("svg", "<svg "), ("pdf", "%PDF-1.4")] {
        let file = format!("blink.{format}");
        let run = dir.nova(&["export", format, "blink", "-o", &file]);
        assert_eq!(
            run.stdout,
            format!("wrote {file}: 2 symbols\n"),
            "{}",
            run.stderr
        );
        assert!(dir.read(&file).starts_with(start));
    }

    let run = dir.nova(&["export", "pdf", "blink"]);
    assert_eq!(run.code, 2, "a PDF is not for a terminal");
    let run = dir.nova(&["export", "svg", "blink", "-o", "blink/blink.nva_pcb"]);
    assert!(
        run.stderr.contains("not writing over a Nova file"),
        "{}",
        run.stderr
    );
}

#[test]
fn the_check_of_a_project_keeps_to_what_the_schematic_says() {
    let unknown = symbol(1, "R1", "25.4mm").replace(RESISTOR, "none/X");
    let dir = project(std::slice::from_ref(&unknown));
    let run = dir.nova(&["check", "blink"]);
    let told = "design: R1: no symbol \"none/X\" in the libraries\n1 problem\n";
    assert_eq!((run.code, &*run.stdout), (1, told));
    let run = dir.nova(&["check", "blink", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(json["findings"][0]["level"], "error");

    let off = "(level \"missing-library-symbol\" off)\n".to_string();
    let run = project(&[off, unknown]).nova(&["check", "blink"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
}
