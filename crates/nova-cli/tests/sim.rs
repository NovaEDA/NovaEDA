mod common;

use common::{Run, TempDir};

/// Two pins, `1` above and `2` below the middle of the symbol.
const PARTS: &str = "(symbols \"Parts\"\n  (format 1)\n  (symbol \"Two\"\n    \
    (pin 1 :passive :at 0mm -2mm :len 1mm :toward down)\n    \
    (pin 2 :passive :at 0mm 2mm :len 1mm :toward up))\n  (symbol \"Diode\"\n    \
    (pin 1 :passive :name \"K\" :at 0mm -2mm :len 1mm :toward down)\n    \
    (pin 2 :passive :name \"A\" :at 0mm 2mm :len 1mm :toward up)))\n";

const SIMULATIONS: &str = "
[[simulations]]
name = \"Step\"
analysis = \"time\"
stop = \"5ms\"
probes = [\"V(OUT)\", \"I(R1)\"]

[[simulations.sources]]
name = \"VIN\"
plus = \"IN\"
drive = \"PULSE(0 5)\"

[[simulations]]
name = \"Rest\"
analysis = \"point\"

[[simulations.sources]]
name = \"VIN\"
plus = \"IN\"
drive = \"5\"
";

fn symbol(number: u8, name: &str, reference: &str, value: &str, x: u8, more: &str) -> String {
    format!(
        "  (symbol \"00000000-0000-4000-8000-{number:012}\" :lib \"Parts/{name}\" \
         :ref \"{reference}\" :value \"{value}\" :at {x}mm 0mm :turn 0deg{more})\n"
    )
}

fn label(number: u8, name: &str, kind: &str, x: u8, y: i8) -> String {
    format!(
        "  (label \"22222222-0000-4000-8000-{number:012}\" :name \"{name}\" :kind {kind} \
         :at {x}mm {y}mm)\n"
    )
}

/// The project `rc`: 1 k from `IN` to `OUT`, and 1 uF from there to the
/// ground. In the variant `Slow` it is 10 k.
fn project() -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "rc", "--no-git"]).code, 0);
    let slow = "\n    (variant \"Slow\" :value \"10k\")";
    let schematic = [
        symbol(1, "Two", "R1", "1k", 0, slow),
        symbol(2, "Two", "C1", "1uF", 10, ""),
        label(1, "IN", "global", 0, -2),
        label(2, "OUT", "global", 0, 2),
        label(3, "OUT", "global", 10, -2),
        label(4, "GND", "ground", 10, 2),
    ];
    let schematic = format!("(schematic\n  (format 1)\n{})\n", schematic.concat());
    dir.write("rc/rc.nva_sch", &schematic);
    dir.write("rc/lib/parts.nva_sym", PARTS);
    let project = dir.read("rc/rc.nva_prj") + "\n[[variants]]\nname = \"Slow\"\n" + SIMULATIONS;
    dir.write("rc/rc.nva_prj", &project);
    dir
}

fn works(dir: &TempDir, args: &[&str]) -> String {
    let run = dir.nova(args);
    assert_eq!(run.code, 0, "{args:?}: {}{}", run.stdout, run.stderr);
    run.stdout
}

/// Runs simulations, if there is an ngspice on this computer.
fn simulate(dir: &TempDir, args: &[&str]) -> Option<Run> {
    let run = dir.nova(&[&["sim", "run", "rc"], args].concat());
    let is_missing = run.stderr.contains("ngspice was not found");
    let is_needed = std::env::var_os("NOVA_TEST_NGSPICE").is_some();
    assert!(!is_missing || !is_needed, "ngspice is not installed");
    (!is_missing).then_some(run)
}

#[test]
fn lists_simulations_and_shows_what_ngspice_gets() {
    let dir = project();
    assert_eq!(
        works(&dir, &["sim", "list", "rc"]),
        "Step  time   up to 5ms  VIN  V(OUT) I(R1)\n\
         Rest  point  -          VIN  -\n\
         2 simulations\n"
    );
    let info = works(&dir, &["info", "rc"]);
    assert!(info.contains("\nsimulated: Step, Rest\n"), "{info}");
    let netlist = works(&dir, &["sim", "netlist", "rc", "--name", "rest"]);
    assert!(netlist.starts_with("Nova\n* "), "{netlist}");
    assert!(
        netlist.contains("\nR1 ") && netlist.contains(" 1e3\n"),
        "{netlist}"
    );
    assert!(netlist.ends_with("\n.op\n.end\n"), "{netlist}");
    let slow = [
        "sim",
        "netlist",
        "rc",
        "--name",
        "Rest",
        "--variant",
        "slow",
    ];
    assert!(works(&dir, &slow).contains(" 1e4\n"));

    for (args, says) in [
        (
            &["netlist", "rc"][..],
            "say which one with `--name`: Step, Rest",
        ),
        (
            &["netlist", "rc", "--name", "x"],
            "no simulation \"x\", only Step, Rest",
        ),
        (&["run", "rc", "-o", "a.csv"], "say which one"),
    ] {
        let run = dir.nova(&[&["sim"], args].concat());
        assert_eq!(run.code, 2);
        assert!(run.stderr.contains(says), "{}", run.stderr);
    }
    assert_eq!(dir.nova(&["new", "empty", "--no-git"]).code, 0);
    let run = dir.nova(&["sim", "run", "empty"]);
    assert_eq!(
        (run.code, run.stderr.as_str()),
        (2, "error: the project has no simulations\n")
    );
}

#[test]
fn works_out_a_filter() {
    let dir = project();
    let Some(run) = simulate(&dir, &[]) else {
        return;
    };
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert_eq!(
        run.stdout,
        "Step:\n          \
           lowest  at   highest  at    last\n  \
         V(OUT)  0 V     0 s  4.966 V  5 ms  4.966 V\n  \
         I(R1)   0 A     0 s  5 mA     5 ns  33.69 \u{b5}A\n\
         Rest:\n  \
         V(IN)   5 V\n  \
         V(OUT)  5 V\n\
         2 simulations\n"
    );
    let args = ["--name", "Step", "--variant", "Slow", "-o", "slow.csv"];
    let run = simulate(&dir, &args).unwrap();
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(
        run.stdout.ends_with("303.3 \u{b5}A\nwrote slow.csv\n"),
        "{}",
        run.stdout
    );
    let table = dir.read("slow.csv");
    let mut lines = table.lines();
    assert_eq!(lines.next(), Some("time (s),V(OUT) (V),I(R1) (A)"));
    let last: Vec<f64> = (lines.last().unwrap().split(','))
        .map(|cell| cell.parse().unwrap())
        .collect();
    // Half a time constant.
    let expected = 5.0 * (1.0 - (-0.5f64).exp());
    assert!((last[1] - expected).abs() < 5e-3, "{last:?}");

    let run = simulate(&dir, &["--json", "--name", "Rest"]).unwrap();
    assert!(run.stdout.contains("\"axis\": null"), "{}", run.stdout);
    assert!(run.stdout.contains("\"name\": \"V(IN)\""), "{}", run.stdout);
}

#[test]
fn takes_models_from_the_library_folders() {
    let dir = project();
    let diode = symbol(3, "Diode", "D1", "1N4148", 20, "");
    let labels = label(5, "GND", "ground", 20, -2) + &label(6, "OUT", "global", 20, 2);
    let schematic = dir
        .read("rc/rc.nva_sch")
        .replace("(format 1)\n", "(format 1)\n@");
    dir.write("rc/rc.nva_sch", &schematic.replace('@', &(diode + &labels)));
    let netlist = ["sim", "netlist", "rc", "--name", "Rest"];
    let run = dir.nova(&netlist);
    assert_eq!(run.code, 1);
    assert_eq!(
        run.stdout,
        "D1: there is no model for \"1N4148\": say which one it has, or leave it out of the \
         simulation\n1 problem\n"
    );

    dir.write("rc/lib/a/Diodes.LIB", ".MODEL 1n4148 D(IS=2.52n RS=.568)\n");
    // A file as Windows had it, with a sign that is not Unicode.
    let old =
        b".model Old D(CJO=1\xb5)\n.model Bad D(IS=1)\n.include x\n.subckt Evil a\n.control\n.ends";
    std::fs::write(dir.path("rc/lib/old.mod"), old).unwrap();
    assert!(works(&dir, &netlist).contains("\n.model 1n4148 D (IS=2.52n RS=.568)\n"));
    let run = dir.nova(&["sim", "models", "rc"]);
    assert_eq!(run.code, 1, "{}", run.stderr);
    assert_eq!(
        run.stdout,
        "1n4148  diode    lib/a/Diodes.LIB\n\
         Bad     diode    lib/old.mod\n\
         Evil    circuit  lib/old.mod       the model \"Evil\" of lib/old.mod cannot be used: \
         `.control` is not known\n\
         Old     diode    lib/old.mod\n\
         4 models, 1 of them of no use\n"
    );
    if let Some(run) = simulate(&dir, &["--name", "Rest"]) {
        assert!(
            run.stdout.contains("V(OUT)  375.7 mV"),
            "{}{}",
            run.stdout,
            run.stderr
        );
    }
}
