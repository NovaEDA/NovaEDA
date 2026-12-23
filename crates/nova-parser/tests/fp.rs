use std::fs;

use nova_parser::parser::fp_parser::{
    Footprint, LandKind, LandShape, Size, parse_fp, parse_fp_str, save_fp, serialize_fp,
};
use nova_parser::parser::sexpr::FileError;
use nova_parser::parser::sym_parser::parse_sym_str;
use nova_parser::utils::units::Point;
use uuid::Uuid;

const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../example/files/");

fn example() -> Footprint {
    parse_fp(format!("{EXAMPLES}footprint.nva_fp")).unwrap()
}

#[test]
fn reads_the_example() {
    let footprint = example();
    assert_eq!(footprint.name, "R_0603");
    assert_eq!(
        footprint.about.as_deref(),
        Some("Resistor 0603 (1608 metric)")
    );
    let land = &footprint.lands[0];
    assert_eq!(
        (land.number.as_str(), land.kind, land.shape),
        ("1", LandKind::Smd, LandShape::Rect)
    );
    assert_eq!(land.at, Point { x: -825_000, y: 0 });
    assert_eq!(
        land.size,
        Size {
            width: 800_000,
            height: 950_000
        }
    );
    assert_eq!(land.drill, None);
    assert_eq!(footprint.ink[0].width, 120_000);
    assert_eq!(footprint.keepout.unwrap().to.x, 1_480_000);
    assert_eq!(footprint.solid.as_deref(), Some("r_0603.step"));
}

#[test]
fn writes_the_example_back_byte_for_byte() {
    let text = fs::read_to_string(format!("{EXAMPLES}footprint.nva_fp")).unwrap();
    assert_eq!(serialize_fp(&example()).unwrap(), text);
}

#[test]
fn reads_every_module_of_the_example() {
    let text = fs::read_to_string(format!("{EXAMPLES}chips.nva_mod")).unwrap();
    let modules: serde_json::Value = serde_json::from_str(&text).unwrap();
    for module in modules["modules"].as_array().unwrap() {
        let join = |key: &str| {
            let lines = module[key].as_array().unwrap().iter();
            lines
                .map(|l| l.as_str().unwrap())
                .collect::<Vec<_>>()
                .join("\n")
        };
        parse_sym_str(&join("sym")).unwrap();
        assert_eq!(parse_fp_str(&join("fp")).unwrap().name, module["name"]);
    }
}

#[test]
fn reads_through_holes_and_saves_them() {
    let text = "(footprint \"pin\"\n  (format 1)\n  (land A1 :thru :circle :at 0mm 0mm :size 1.6mm 1.6mm :drill 0.8mm)\n  (land A1 :smd :oval :at 2mm 0mm :size 1mm 2mm))\n";
    let footprint = parse_fp_str(text).unwrap();
    assert_eq!(footprint.lands[0].drill, Some(800_000));

    let path = std::env::temp_dir().join(format!("nova-{}.nva_fp", Uuid::new_v4()));
    save_fp(&path, &footprint).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), text);

    let mut bad = footprint.clone();
    bad.lands[0].drill = None;
    assert!(matches!(save_fp(&path, &bad), Err(FileError::Invalid(_))));
    assert_eq!(fs::read_to_string(&path).unwrap(), text, "file unchanged");
    fs::remove_file(path).unwrap();
}

#[test]
fn rejects_mistakes() {
    let footprint = |body: &str| format!("(footprint \"f\"\n  (format 1)\n  {body})\n");
    let land = "(land 1 :smd :rect :at 0mm 0mm :size 1mm 1mm)";
    let about = "(about \"a\")";
    for (body, expected) in [
        ("(pad 1)".to_string(), "unknown"),
        (format!("{about} {about}"), "only once"),
        (land.replace(":smd", ""), "needs one of :smd, :thru"),
        (land.replace(":rect", ":star"), "needs one of :rect"),
        (land.replace(":smd", ":thru"), "needs `:drill`"),
        (land.replace("1mm 1mm", "1mm 1mm :drill 1mm"), "only for"),
        (land.replace("1mm 1mm", "0mm 1mm"), "more than zero"),
        (land.replace(":at 0mm 0mm", ""), "needs `:at`"),
        (
            "(ink :from 0mm 0mm :to 1mm 0mm :width 0mm)".into(),
            "more than zero",
        ),
        ("(solid \"/models/a.step\")".into(), "absolute"),
        ("(solid \"https://x.com/a.step\")".into(), "relative"),
        ("(keepout :from 0mm 0mm)".into(), "needs `:to`"),
    ] {
        match parse_fp_str(&footprint(&body)) {
            Err(FileError::Parse(error)) => {
                assert_eq!(error.line, 3, "{body}: {error}");
                assert!(error.message.contains(expected), "{body}: {error}");
            }
            other => panic!("{body}: {other:?}"),
        }
    }
    assert!(parse_fp_str("(footprint \"a/b\" (format 1))").is_err());
}
