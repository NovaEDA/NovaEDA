mod common;

use common::TempDir;

const ID: [&str; 2] = [
    "11111111-1111-4111-8111-111111111111",
    "22222222-2222-4222-8222-222222222222",
];

/// The project `blink` with `R1` of 1k and `R2` of 2k. There is no `R2` in the
/// variant `Lite`, and `R1` has 10k in `Pro`.
fn project() -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    let schematic = format!(
        "(schematic\n  (format 1)\n  \
         (symbol \"{}\" :ref \"R1\" :value \"1k\" :at 0mm 0mm :turn 0deg\n    \
         (variant \"Pro\" :value \"10k\"))\n  \
         (symbol \"{}\" :ref \"R2\" :value \"2k\" :at 20mm 0mm :turn 0deg\n    \
         (variant \"Lite\" :fit no)))\n",
        ID[0], ID[1]
    );
    dir.write("blink/blink.nva_sch", &schematic);
    let part = |number: usize| {
        format!(
            "  (part \"44444444-4444-4444-8444-44444444444{number}\" :symbol \"{}\" \
             :ref \"R{}\" :at 10mm 10mm :turn 0deg :side top)",
            ID[number],
            number + 1
        )
    };
    let board = format!("(board\n  (format 1)\n{}\n{})\n", part(0), part(1));
    dir.write("blink/blink.nva_pcb", &board);
    let list = "\n[[variants]]\nname = \"Lite\"\ndescription = \"Without the radio\"\n\n\
                [[variants]]\nname = \"Pro\"\n";
    let project = dir.read("blink/blink.nva_prj");
    dir.write("blink/blink.nva_prj", &(project + list));
    dir
}

fn works(dir: &TempDir, args: &[&str]) -> String {
    let run = dir.nova(args);
    assert_eq!(run.code, 0, "{args:?}: {}", run.stderr);
    run.stdout
}

#[test]
fn exports_what_a_variant_is_made_of() {
    let dir = project();
    let bom = |more: &[&str]| {
        let text = works(&dir, &[&["export", "bom", "blink"], more].concat());
        let lines = text.lines().skip(1);
        lines.map(str::to_string).collect::<Vec<_>>()
    };
    assert_eq!(bom(&[]), ["R1,1,1k,,,,", "R2,1,2k,,,,"]);
    assert_eq!(bom(&["--variant", "Lite"]), ["R1,1,1k,,,,"]);
    assert_eq!(bom(&["--variant", "pro"]), ["R1,1,10k,,,,", "R2,1,2k,,,,"]);

    let said = ["export", "bom", "blink", "--variant", "Lite", "-o", "a.csv"];
    assert_eq!(works(&dir, &said), "wrote a.csv: 1 part in 1 line\n");
    let pos = ["export", "pos", "blink", "--variant", "Lite"];
    assert_eq!(works(&dir, &pos).lines().count(), 2);
    let svg = ["export", "svg", "blink", "--variant", "Pro"];
    let svg = works(&dir, &svg);
    assert!(svg.contains(">10k<") && !svg.contains(">1k<"), "{svg}");
    let pdf = ["export", "pdf", "blink", "--variant", "Pro", "-o", "a.pdf"];
    works(&dir, &pdf);
    assert!(dir.read("a.pdf").contains("(10k)"));
}

#[test]
fn says_which_variants_there_are() {
    let dir = project();
    let run = dir.nova(&["export", "bom", "blink", "--variant", "Max"]);
    assert_eq!(run.code, 2);
    assert_eq!(
        run.stderr,
        "error: there is no variant \"Max\", only Lite, Pro\n"
    );
    let info = works(&dir, &["info", "blink"]);
    assert!(info.contains("\nvariants:  Lite, Pro\n"), "{info}");
    let json = works(&dir, &["info", "blink", "--json"]);
    assert!(json.contains("\"variants\""), "{json}");

    let plain = TempDir::new();
    works(&plain, &["new", "blink", "--no-git"]);
    assert!(!works(&plain, &["info", "blink"]).contains("variants"));
    let run = plain.nova(&["export", "bom", "blink", "--variant", "Max"]);
    assert_eq!(run.stderr, "error: the design has no variants\n");
}

#[test]
fn packs_the_lists_of_a_variant_for_a_factory() {
    let dir = project();
    let fab = |more: &[&str]| {
        let args = [&["export", "fab", "blink", "-o", "a.zip", "--json"], more].concat();
        dir.nova(&args);
        std::fs::read(dir.path("a.zip")).unwrap()
    };
    let (all, lite) = (fab(&[]), fab(&["--variant", "Lite"]));
    let has = |file: &[u8], text: &[u8]| file.windows(text.len()).any(|part| part == text);
    assert!(has(&all, b"bom") && has(&lite, b"bom"));
    assert_ne!(all, lite);
}
