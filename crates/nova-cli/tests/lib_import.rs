mod common;

use common::TempDir;

const LIBRARY: &str = concat!(
    "(kicad_symbol_lib\n",
    "  (symbol \"R\"\n",
    "    (property \"Reference\" \"R\")\n",
    "    (symbol \"R_1_1\"\n",
    "      (pin passive line (at 0 3.81 270) (length 1.27) (number \"1\"))))\n",
    "  (symbol \"GND\" (power) (property \"Reference\" \"#PWR\")))\n",
);

#[test]
fn turns_a_kicad_library_into_a_nova_library() {
    let dir = TempDir::new();
    dir.write("Device.kicad_sym", LIBRARY);
    let run = dir.nova(&["lib", "import", "Device.kicad_sym", "-o", "device.nva_sym"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert_eq!(
        run.stdout,
        "left out the power symbol GND; use a power label\n\
         wrote device.nva_sym: 1 symbol\n"
    );
    assert!(
        dir.read("device.nva_sym")
            .starts_with("(symbols \"device\"")
    );
    let run = dir.nova(&["lib", "show", "device/R", "device.nva_sym"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
}

#[test]
fn does_not_write_over_a_file_or_take_other_names() {
    let dir = TempDir::new();
    dir.write("Device.kicad_sym", LIBRARY);
    dir.write("device.nva_sym", "kept");
    for output in ["device.nva_sym", "device.txt"] {
        let run = dir.nova(&["lib", "import", "Device.kicad_sym", "-o", output]);
        assert_eq!(run.code, 2, "{output}: {}", run.stdout);
    }
    assert_eq!(dir.read("device.nva_sym"), "kept");
}

#[test]
fn says_where_a_file_is_wrong() {
    let dir = TempDir::new();
    dir.write("bad.kicad_sym", "(kicad_symbol_lib\n  (symbol))\n");
    let run = dir.nova(&["lib", "import", "bad.kicad_sym", "-o", "bad.nva_sym"]);
    assert_eq!(run.code, 2, "{}", run.stdout);
    assert!(
        run.stderr.contains("bad.kicad_sym: line 2"),
        "{}",
        run.stderr
    );
    assert!(!dir.path("bad.nva_sym").exists());
}
