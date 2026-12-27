mod common;

use common::TempDir;
use nova_layout::fab::unpack;

/// A project with a board of 20 by 20 mm that has these lines too.
fn project(lines: &str) -> TempDir {
    let dir = TempDir::new();
    assert_eq!(dir.nova(&["new", "blink", "--no-git"]).code, 0);
    let text = format!(
        "(board\n  (format 1)\n  (outline :from 0mm 0mm :to 20mm 20mm)\n  {VIA}\n  {lines}\n)\n"
    );
    dir.write("blink/blink.nva_pcb", &text);
    dir
}

const VIA: &str = r#"(via "88888888-8888-4888-8888-888888888888" :at 10mm 10mm :size 0.6mm :drill 0.3mm :net "A")
  (track "66666666-6666-4666-8666-666666666666" :from 5mm 5mm :to 10mm 10mm :width 0.25mm :side top :net "A")
  (track "66666666-6666-4666-8666-666666666667" :from 5mm 5mm :to 10mm 10mm :width 0.25mm :side bottom :net "A")"#;
const NEAR: &str = r#"(track "77777777-7777-4777-8777-777777777777" :from 5mm 5.35mm :to 5mm 12mm :width 0.25mm :side top :net "B")"#;

#[test]
fn writes_a_gerber_file_for_each_layer() {
    let dir = project("");
    let run = dir.nova(&["export", "gerber", "blink", "-o", "out/gerber"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stdout.contains("wrote 9 files to out/gerber"),
        "{}",
        run.stdout
    );
    let copper = dir.read("out/gerber/blink-copper-top.gtl");
    assert!(copper.starts_with("%TF."), "{copper}");
    for name in [
        "copper-bottom.gbl",
        "mask-top.gts",
        "print-top.gto",
        "outline.gko",
    ] {
        let path = dir.path(&format!("out/gerber/blink-{name}"));
        assert!(path.is_file(), "{name}");
    }
}

#[test]
fn writes_the_places_to_drill() {
    let dir = project("");
    let run = dir.nova(&["export", "drill", "blink", "-o", "drill"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stdout.contains("wrote 1 file to drill"),
        "{}",
        run.stdout
    );
    let holes = dir.read("drill/blink-plated.drl");
    assert!(holes.contains("X10.0Y-10.0"), "{holes}");
}

#[test]
fn packs_all_that_a_factory_needs() {
    let dir = project("");
    let run = dir.nova(&["export", "fab", "blink", "-o", "blink.zip"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    let files = unpack(&std::fs::read(dir.path("blink.zip")).unwrap()).unwrap();
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    for name in [
        "blink-copper-top.gtl",
        "blink-plated.drl",
        "blink-bom.csv",
        "blink-positions.csv",
    ] {
        assert!(names.contains(&name), "{names:?}");
    }
    let json = dir.nova(&["export", "fab", "blink", "-o", "blink.zip", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(json["file"], "blink.zip");
    assert_eq!(json["files"].as_array().unwrap().len(), files.len());
    assert_eq!(json["errors"], 0);
}

#[test]
fn writes_all_of_a_board_into_one_file() {
    let dir = project("");
    let run = dir.nova(&["export", "ipc2581", "blink", "-o", "blink.xml"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stdout.contains("wrote blink.xml: 0 parts, 1 net"),
        "{}",
        run.stdout
    );
    let text = dir.read("blink.xml");
    assert!(text.contains("<IPC-2581 revision=\"C\""), "{text}");
    assert!(text.contains("<Step name=\"blink\""), "{text}");
    // It is made now.
    let made = text.split("origination=\"").nth(1).unwrap();
    let year: u32 = made[..4].parse().unwrap();
    assert!(year > 2025, "{made}");

    let json = dir.nova(&["export", "ipc2581", "blink", "-o", "blink.xml", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(
        (&json["file"], &json["errors"]),
        (&"blink.xml".into(), &0.into())
    );
    let near = project(NEAR);
    let run = near.nova(&["export", "ipc2581", "blink", "-o", "blink.xml"]);
    assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
}

#[test]
fn warns_if_the_board_is_against_the_rules() {
    let dir = project(NEAR);
    let run = dir.nova(&["export", "fab", "blink", "-o", "blink.zip"]);
    // The files are there, but the exit code says that something is wrong.
    assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stdout.contains("1 error against the rules"),
        "{}",
        run.stdout
    );
    assert!(dir.path("blink.zip").is_file());
}

#[test]
fn never_writes_over_a_nova_file() {
    let dir = project("");
    let before = dir.read("blink/blink.nva_pcb");
    let run = dir.nova(&["export", "fab", "blink", "-o", "blink/blink.nva_pcb"]);
    assert_eq!(run.code, 2, "{}{}", run.stdout, run.stderr);
    assert_eq!(dir.read("blink/blink.nva_pcb"), before);
}

#[test]
fn writes_all_of_a_board_into_a_packed_folder() {
    let dir = project("");
    let run = dir.nova(&["export", "odb", "blink", "-o", "blink.tgz"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stdout.contains("wrote blink.tgz: 0 parts, 1 net"),
        "{}",
        run.stdout
    );
    // Other programs can take it apart.
    let tar = |arguments: &[&str]| {
        let mut tar = std::process::Command::new("tar");
        // Some take what is before a colon, as in `C:`, for another computer.
        tar.args(arguments).current_dir(dir.path(""));
        let run = tar.output().unwrap();
        assert!(run.status.success(), "{run:?}");
        String::from_utf8(run.stdout).unwrap()
    };
    let list = tar(&["-tzf", "blink.tgz"]);
    assert!(list.lines().all(|name| name.starts_with("blink/")));
    for name in ["matrix/matrix", "steps/pcb/layers/top/features"] {
        let name = format!("blink/{name}");
        assert!(list.lines().any(|line| line == name), "{list}");
    }
    // It is made now.
    let info = tar(&["-xzOf", "blink.tgz", "blink/misc/info"]);
    let made = info.split("CREATION_DATE=").nth(1).unwrap();
    let year: u32 = made[..4].parse().unwrap();
    assert!(year > 2025, "{made}");

    let json = dir.nova(&["export", "odb", "blink", "-o", "blink.tgz", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(
        (&json["file"], &json["errors"]),
        (&"blink.tgz".into(), &0.into())
    );
    let near = project(NEAR);
    let run = near.nova(&["export", "odb", "blink", "-o", "blink.tgz"]);
    assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
}

#[test]
fn writes_the_board_as_a_document_with_a_page_for_each_layer() {
    let dir = project("");
    let run = dir.nova(&["export", "board", "blink", "-o", "blink.pdf"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    // Only the copper has something on it, and the outline is on both pages.
    assert!(
        run.stdout.contains("wrote blink.pdf: 2 pages"),
        "{}",
        run.stdout
    );
    let pdf = dir.read("blink.pdf");
    for title in ["blink, copper-top, 1:1", "blink, copper-bottom, 1:1"] {
        assert!(pdf.contains(&format!("({title}) Tj")), "{pdf}");
    }

    let run = dir.nova(&[
        "export",
        "board",
        "blink",
        "-o",
        "blink.pdf",
        "--together",
        "--scale",
        "2",
        "--json",
    ]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    let page = ["copper-top", "copper-bottom", "outline"];
    assert_eq!(json["pages"], serde_json::json!([page]));
    assert!(dir.read("blink.pdf").contains("(blink, 2:1) Tj"));
}

#[test]
fn writes_the_board_as_a_picture_with_the_wanted_layers() {
    let dir = project("");
    let export = |more: &[&str]| {
        let mut args = vec!["export", "board", "blink"];
        args.extend(more);
        dir.nova(&args)
    };
    let run = export(&["-o", "a.svg", "--layers", "Outline, copper-bottom"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert!(
        run.stdout.contains("wrote a.svg: 2 layers"),
        "{}",
        run.stdout
    );
    let svg = dir.read("a.svg");
    assert!(svg.contains("id=\"copper-bottom\"") && svg.contains("id=\"outline\""));
    assert!(!svg.contains("copper-top") && !svg.contains("matrix(-1"));

    let run = export(&[
        "-o",
        "a.svg",
        "--layers",
        "copper-bottom",
        "--mirror",
        "back",
    ]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert!(dir.read("a.svg").contains("matrix(-1"));

    for (args, message) in [
        (
            &["-o", "a.svg", "--layers", "gold"][..],
            "only copper-top, ",
        ),
        (&["-o", "a.svg", "--layers", ","], "names no layer"),
        (&["-o", "a.svg", "--scale", "2"], "--scale is only for PDF"),
        (&["-o", "a.pdf", "--scale", "0"], "from 0.01 to 100"),
        (&["-o", "a.pdf", "--scale", "nan"], "from 0.01 to 100"),
        (&["-o", "a.png"], "has to end with .svg or .pdf"),
        (&["-o", "blink/blink.nva_pcb"], "has to end with"),
    ] {
        let run = export(args);
        assert_eq!(run.code, 2, "{args:?}: {}", run.stdout);
        assert!(run.stderr.contains(message), "{args:?}: {}", run.stderr);
    }
    assert!(!dir.path("a.pdf").exists() && !dir.path("a.png").exists());
}

#[test]
fn writes_the_board_with_its_parts_as_a_solid_body() {
    let part = |number: u32, footprint: &str| {
        format!(
            r#"(part "11111111-1111-4111-8111-11111111111{number}" :footprint "{footprint}" :ref "R{number}" :at {number}mm 9mm :turn 0deg :side top)"#
        )
    };
    let parts = [part(1, "R"), part(2, "R"), part(3, "S"), part(4, "S")].join("\n  ");
    let dir = project(&parts);
    let land =
        |number: u32| format!(r#"(land {number} :smd :rect :at {number}mm 0mm :size 0.5mm 0.5mm)"#);
    for (name, solid) in [("R", "brick.step"), ("S", "gone.wrl")] {
        let (one, two) = (land(1), land(2));
        let text = format!(
            "(footprint \"{name}\"\n  (format 1)\n  (solid \"{solid}\")\n  {one}\n  {two})\n"
        );
        dir.write(&format!("blink/lib/{name}.nva_fp"), &text);
    }
    // A board without parts is as good as any other model.
    let run = dir.nova(&["new", "brick", "--no-git"]);
    assert_eq!(run.code, 0);
    dir.write(
        "brick/brick.nva_pcb",
        "(board\n  (format 1)\n  (outline :from 0mm 0mm :to 2mm 1mm))\n",
    );
    let run = dir.nova(&["export", "step", "brick", "-o", "blink/lib/brick.step"]);
    assert_eq!(run.stdout, "wrote blink/lib/brick.step: 0 parts\n");

    let run = dir.nova(&["export", "step", "blink", "-o", "blink.step"]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert_eq!(
        run.stdout,
        "gone.wrl: only models in the format STEP can be written\n\
         Parts without a STEP model are left out: R3, R4\n\
         wrote blink.step: 2 parts\n"
    );
    let text = dir.read("blink.step");
    assert_eq!(text.matches("=MANIFOLD_SOLID_BREP(").count(), 2);
    assert!(text.contains("'R1'") && !text.contains("'R3'"));
    assert!(text.contains("(20.,-20.,1.6)"), "{text}");

    let more = ["--boxes", "--centered", "--json", "-o", "blink.step"];
    let run = dir.nova(&[&["export", "step", "blink"], &more[..]].concat());
    assert!(run.stdout.contains("\"parts\": 4"), "{}", run.stdout);
    let text = dir.read("blink.step");
    assert_eq!(text.matches("=MANIFOLD_SOLID_BREP(").count(), 3);
    assert!(text.contains("(10.,-10.,1.6)"), "{text}");

    let run = dir.nova(&["export", "step", "blink", "-o", "blink/blink.nva_pcb"]);
    assert!(run.stderr.contains("not writing over a Nova file"));
}
