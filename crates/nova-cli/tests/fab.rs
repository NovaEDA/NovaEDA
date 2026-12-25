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
