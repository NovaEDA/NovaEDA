use std::fs;

use nova_core::{Align, Contour, InkShape, Text};
use nova_parser::parser::fp_parser::{
    Footprint, Hole, LandKind, LandShape, Size, parse_fp, parse_fp_str, save_fp, serialize_fp,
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
    let keepout = footprint.keepout.unwrap().as_rectangle().unwrap();
    assert_eq!(keepout.to.x, 1_480_000);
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
    let drill = Size {
        width: 800_000,
        height: 800_000,
    };
    assert_eq!(footprint.lands[0].drill, Some(drill));

    let path = std::env::temp_dir().join(format!("nova-{}.nva_fp", Uuid::new_v4()));
    save_fp(&path, &footprint).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), text);

    let mut bad = footprint.clone();
    bad.lands[0].drill = None;
    assert!(matches!(save_fp(&path, &bad), Err(FileError::Invalid(_))));
    assert_eq!(fs::read_to_string(&path).unwrap(), text, "file unchanged");
    fs::remove_file(path).unwrap();
}

/// Every kind of entry with everything it can say.
const DRAWN: &str = r#"(footprint "drawn"
  (format 1)
  (land 1 :smd :rect :at 0mm 0mm :size 1mm 2mm :corner 0.25mm :turn 45deg)
  (land 2 :back :polygon :at 3mm 0mm :points -1mm -1mm 1mm -1mm 0mm 1mm)
  (land 3 :thru :oval :at 6mm 0mm :size 1.2mm 2.2mm :drill 0.6mm 1.6mm)
  (hole :at 9mm 0mm :drill 3.2mm)
  (hole :at 12mm 0mm :turn 30deg :drill 1mm 2mm)
  (ink :from 0mm 0mm :to 1mm 0mm :width 0.12mm)
  (ink :arc :from 1mm 0mm :over 0mm 1mm :to -1mm 0mm :width 0.12mm)
  (ink :circle :at 0mm 0mm :radius 0.2mm :filled :width 0mm)
  (ink :circle :at 0mm 0mm :radius 0.4mm :width 0.1mm)
  (ink :polygon :points 0mm 0mm over 1mm 1mm 2mm 0mm 1mm -1mm :width 0.1mm)
  (ink :text "A \"1\"" :at 0mm 3mm :size 1mm :turn 90deg :align left :width 0.15mm)
  (ink :text "+" :at 0mm 4mm :size 1mm :width 0.15mm)
  (keepout :points -2mm -2mm 14mm -2mm 14mm 2mm))
"#;

#[test]
fn reads_and_writes_every_figure() {
    let footprint = parse_fp_str(DRAWN).unwrap();
    assert_eq!(serialize_fp(&footprint).unwrap(), DRAWN);

    let at = |x: i64, y: i64| Point {
        x: x * 1_000_000,
        y: y * 1_000_000,
    };
    let [first, second, third] = &footprint.lands[..] else {
        panic!("{:?}", footprint.lands);
    };
    assert_eq!((first.corner, first.turn), (250_000, 45_000));
    assert_eq!(
        (second.kind, second.shape),
        (LandKind::Back, LandShape::Polygon)
    );
    assert_eq!(second.outline.points(), [at(-1, -1), at(1, -1), at(0, 1)]);
    assert_eq!(second.size, Size::default());
    let slot = Size {
        width: 600_000,
        height: 1_600_000,
    };
    assert_eq!(third.drill, Some(slot));
    let round = Size {
        width: 3_200_000,
        height: 3_200_000,
    };
    let hole = Hole {
        at: at(9, 0),
        drill: round,
        turn: 0,
    };
    assert_eq!(footprint.holes[0], hole);

    let ink = &footprint.ink;
    let arc = InkShape::Arc {
        from: at(1, 0),
        over: at(0, 1),
        to: at(-1, 0),
    };
    assert_eq!(ink[1].shape, arc);
    assert!(ink[2].shape.is_filled() && !ink[3].shape.is_filled());
    let InkShape::Polygon { contour, .. } = &ink[4].shape else {
        panic!("{ink:?}");
    };
    assert_eq!(contour.corners[0].over, Some(at(1, 1)));
    assert_eq!(contour.corners[1].at, at(2, 0));
    let text = Text {
        text: "A \"1\"".into(),
        at: at(0, 3),
        align: Align::Left,
        size: 1_000_000,
        turn: 90_000,
    };
    assert_eq!(ink[5].shape, InkShape::Text(text));
    let keepout = Contour::polygon([at(-2, -2), at(14, -2), at(14, 2)]);
    assert_eq!(footprint.keepout, Some(keepout));
}

#[test]
fn rejects_mistakes() {
    let footprint = |body: &str| format!("(footprint \"f\"\n  (format 1)\n  {body})\n");
    let land = "(land 1 :smd :rect :at 0mm 0mm :size 1mm 1mm)";
    let about = "(about \"a\")";
    for (body, expected) in [
        ("(pad 1)".to_string(), "unknown"),
        (format!("{about} {about}"), "only once"),
        (land.replace(":smd", ""), "needs one of :smd, :back, :thru"),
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
        (
            "(keepout :points 0mm 0mm 1mm 0mm)".into(),
            "encloses nothing",
        ),
        ("(keepout :points 0mm 0mm 1mm 0mm 1mm)".into(), "needs `y`"),
        (
            "(keepout :points over 0mm 0mm 1mm 0mm)".into(),
            "needs a corner",
        ),
        (land.replace("1mm 1mm", "1mm 1mm :corner 0.6mm"), "half"),
        (land.replace("1mm 1mm", "1mm 1mm :corner -1mm"), "negative"),
        (
            land.replace(":rect", ":circle")
                .replace("1mm 1mm", "1mm 1mm :corner 0.1mm"),
            "only for `:rect`",
        ),
        (land.replace(":rect", ":polygon"), "`:points`"),
        (
            land.replace("1mm 1mm", "1mm 1mm :points 0mm 0mm 1mm 0mm 1mm 1mm"),
            "only for `:polygon`",
        ),
        (
            land.replace(":smd", ":thru")
                .replace("1mm 1mm", "1mm 1mm :drill 1mm 1mm 1mm"),
            "one or two",
        ),
        ("(hole :at 0mm 0mm)".into(), "needs `:drill`"),
        ("(ink :circle :at 0mm 0mm :radius 1mm)".into(), "`:width`"),
        (
            "(ink :circle :at 0mm 0mm :radius 0mm :width 1mm)".into(),
            "more than zero",
        ),
        (
            "(ink :circle :at 0mm 0mm :radius 1mm :width 0mm)".into(),
            "more than zero",
        ),
        (
            "(ink :arc :circle :at 0mm 0mm :radius 1mm :width 1mm)".into(),
            "needs `:from`",
        ),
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
