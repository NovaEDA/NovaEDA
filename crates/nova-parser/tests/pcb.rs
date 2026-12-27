use std::fs;

use nova_core::{
    Barred, Board, Caption, Hatch, InkShape, Joint, Kind, Layer, Making, Plane, Point, Quantity,
    Side, Size, Sizes, Span, Teardrops, Via,
};
use nova_parser::parser::pcb_parser::{parse_pcb, parse_pcb_str, save_pcb, serialize_pcb};
use nova_parser::parser::sexpr::FileError;
use uuid::Uuid;

const EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../example/files/demo-pcb.nva_pcb"
);
const ID1: &str = "44444444-4444-4444-8444-444444444444";

fn part(id: &str) -> String {
    format!("(part \"{id}\" :ref \"H1\" :at 0mm 0mm :turn 0deg :side bottom)")
}

fn track(id: &str) -> String {
    format!("(track \"{id}\" :from 0mm 0mm :to 1mm 0mm :width 0.2mm :side top)")
}

fn exception(id: &str) -> String {
    format!(
        "(exception \"{id}\" :rule \"clearance\" :about \"{ID1}\" :says \"near\" :note \"Net tie\")"
    )
}

/// A board with four layers and one of everything, as it is written.
fn full() -> String {
    let id = |number: u32| format!("{number:08}-0000-4000-8000-000000000000");
    let lines = [
        "(layers 4)".to_string(),
        "(defaults :clearance 0.15mm :width 0.2mm :via 0.5mm :drill 0.25mm)".into(),
        "(class \"Power\" :nets \"VCC\" \"GND*\" :clearance 0.2mm :width 0.5mm :via 0.8mm \
         :drill 0.4mm)"
            .into(),
        "(class \"USB\" :nets \"D+\" \"D-\" :clearance 0.2mm :width 0.25mm :via 0.6mm :drill 0.3mm \
         :pair-width 0.3mm :pair-gap 0.15mm)"
            .into(),
        "(rule \"High voltage\" :kinds track pad :nets \"HV*\" :classes \"!Power\" :parts \"U1\" \
         :areas \"BGA\" :to-kinds hole :to-nets \"GND\" :to-pairs \"!*\" :to-classes \"Power\" :to-parts \"R?\" \
         :to-areas \"!BGA\" :layers top inner1 :clearance min 1.5mm :hole-clearance min 0mm)"
            .into(),
        "(rule \"pairs\" :pairs \"D\" :pair-gap min 0.1mm usual 0.15mm max 0.2mm :uncoupled max 5mm \
         :length min 10mm usual 12mm max 13mm :skew max 0.1mm :spread max 1mm)"
            .into(),
        "(rule \"\" :width min 0.1mm usual 0.2mm max 0.3mm :via usual 0.5mm :drill max 0.4mm)"
            .into(),
        "(limits :clearance 0.1mm :width 0.1mm :via 0.4mm :drill 0.2mm :ring 0.1mm \
         :hole-gap 0.25mm :hole-clearance 0.2mm :edge-clearance 0.25mm :mask 0.05mm)"
            .into(),
        "(making :thickness 1mm :paste 0.03mm :vias open)".into(),
        "(teardrops :on pads vias :length 60 :width 80)".into(),
        "(level \"loose-end\" off)".into(),
        "(level \"print\" error)".into(),
        "(level \"short\" warning)".into(),
        "(outline :points 0mm 0mm 40mm 0mm over 45mm 10mm 40mm 20mm 0mm 20mm)".into(),
        format!("(cut \"{}\" :from 5mm 5mm :to 6mm 6mm)", id(1)),
        format!(
            "(part \"{}\" :ref \"R1\" :at 0mm 0mm :turn 0deg :side bottom \
             :caption 0mm -1.5mm 1mm 90deg :locked :nets 1 \"GND\" 2 \"Net (1)\")",
            id(2)
        ),
        format!(
            "(track \"{}\" :from 0mm 0mm :to 1mm 0mm :width 0.2mm :layer inner2 :net \"GND\")",
            id(3)
        ),
        format!(
            "(track \"{}\" :from 0mm 0mm :to 1mm 0mm :width 0.2mm :side bottom)",
            id(4)
        ),
        format!(
            "(via \"{}\" :at 1mm 0mm :size 0.6mm :drill 0.3mm :net \"GND\")",
            id(5)
        ),
        format!(
            "(via \"{}\" :at 2mm 0mm :size 0.6mm :drill 0.3mm :layers top inner1)",
            id(6)
        ),
        format!(
            "(zone \"{}\" :net \"GND\" :layers top inner1 bottom :from 0mm 0mm :to 9mm 9mm \
             :clearance 0.2mm :width 0.25mm :thermal 0.3mm 0.4mm :rank 2)",
            id(7)
        ),
        format!(
            "(zone \"{}\" :layers top :points 0mm 0mm 1mm 0mm 1mm 1mm :clearance 0mm \
             :width 0.25mm)",
            id(8)
        ),
        format!(
            "(zone \"{}\" :layers top :from 0mm 0mm :to 9mm 9mm :clearance 0.2mm \
             :width 0.25mm :apart :hatch 0.3mm 0.6mm 45deg)",
            id(9)
        ),
        format!(
            "(keepout \"{}\" :no tracks vias fill :layers top :from 0mm 0mm :to 9mm 9mm)",
            id(10)
        ),
        format!(
            "(keepout \"{}\" :name \"BGA\" :no :layers top :from 0mm 0mm :to 9mm 9mm)",
            id(20)
        ),
        format!("(hole \"{}\" :at 3mm 3mm :drill 3.2mm)", id(11)),
        format!(
            "(hole \"{}\" :at 3mm 3mm :turn 45deg :drill 3.2mm 4mm)",
            id(12)
        ),
        format!(
            "(drawing \"{}\" :side top :text \"Rev A\" :at 1mm 1mm :size 1mm :width 0.15mm)",
            id(13)
        ),
        format!(
            "(drawing \"{}\" :layer inner1 :net \"GND\" :from 1mm 1mm :to 2mm 1mm \
             :width 0.15mm)",
            id(14)
        ),
        format!(
            "(drawing \"{}\" :circle :at 1mm 1mm :radius 1mm :width 0.15mm)",
            id(15)
        ),
        format!(
            "(group \"{}\" \"Power\" :of \"{}\" \"{}\")",
            id(29),
            id(1),
            id(2)
        ),
        format!(
            "(exception \"{}\" :rule \"clearance\" :about \"{}\" \"{}\" \
             :says \"{{1}} is \\\"near\\\"\" :note \"Net tie\")",
            id(30),
            id(1),
            id(2)
        ),
        format!(
            "(exception \"{}\" :rule \"outline\" :says \"\")",
            id(31)
        ),
    ];
    format!("(board\n  (format 1)\n  {})\n", lines.join("\n  "))
}

#[test]
fn everything_on_a_board_is_read_and_written_as_it_was() {
    let text = full();
    let board = parse_pcb_str(&text).unwrap();
    assert_eq!(serialize_pcb(&board).unwrap(), text);

    assert_eq!(board.layers, 4);
    assert_eq!(board.rules.defaults.clearance, 150_000);
    let power = board.rules.sizes_of(Some("GND2"));
    let expected = Sizes {
        clearance: 200_000,
        width: 500_000,
        via: 800_000,
        drill: 400_000,
        ..Sizes::default()
    };
    assert_eq!(power, expected);
    assert_eq!(board.rules.limits.edge_clearance, 250_000);
    let usb = board.rules.sizes_of(Some("D-"));
    assert_eq!((usb.width_in_pair(), usb.gap_in_pair()), (300_000, 150_000));
    assert_eq!(
        (power.width_in_pair(), power.gap_in_pair()),
        (500_000, 200_000)
    );
    let [rule, pairs, sizes] = &board.rules.custom[..] else {
        panic!("{:?}", board.rules.custom);
    };
    assert_eq!(
        (&*rule.name, &*rule.one.nets),
        ("High voltage", &["HV*".to_string()][..])
    );
    assert_eq!(rule.one.kinds, [Kind::Track, Kind::Pad].into());
    assert_eq!(rule.other.areas, ["!BGA"]);
    assert_eq!(rule.layers, [Layer::Top, Layer::Inner(1)].into());
    assert_eq!(rule.values[&Quantity::Clearance], Span::from(1_500_000));
    assert_eq!(pairs.values[&Quantity::Skew].most, Some(100_000));
    assert_eq!(pairs.values[&Quantity::Length].usual, Some(12_000_000));
    let width = Span {
        least: Some(100_000),
        usual: Some(200_000),
        most: Some(300_000),
    };
    assert!(sizes.one.is_all() && sizes.values[&Quantity::Width] == width);
    let area = board.keepouts.values().find(|area| area.name == "BGA");
    assert!(area.unwrap().barred.is_empty());
    let making = Making {
        thickness: 1_000_000,
        paste: 30_000,
        open_vias: true,
        teardrops: Teardrops {
            pads: true,
            vias: true,
            length: 60,
            width: 80,
        },
    };
    assert_eq!(board.rules.making, making);
    let outline = board.outline.as_ref().unwrap();
    assert!(outline.corners[1].over.is_some() && board.cuts.len() == 1);

    let part = board.parts.values().next().unwrap();
    let caption = Caption {
        at: Point {
            x: 0,
            y: -1_500_000,
        },
        size: 1_000_000,
        turn: 90_000,
    };
    assert_eq!(part.caption, Some(caption));
    assert_eq!(part.nets["2"], "Net (1)");
    let layers = board.tracks.values().map(|track| track.layer);
    assert!(layers.eq([Layer::Inner(2), Layer::Bottom]));
    let vias: Vec<&Via> = board.vias.values().collect();
    assert!(vias[0].is_through() && vias[1].to == Layer::Inner(1));
    assert_eq!(vias[0].net.as_deref(), Some("GND"));

    let joints = board.zones.values().map(|zone| zone.joint);
    let thermal = Joint::Thermal {
        gap: 300_000,
        spoke: 400_000,
    };
    assert!(joints.eq([thermal, Joint::Solid, Joint::Apart]));
    let zone = board.zones.values().next().unwrap();
    assert_eq!((zone.layers.len(), zone.rank), (3, 2));
    let hatch = Hatch {
        width: 300_000,
        gap: 600_000,
        turn: 45_000,
    };
    let hatches = board.zones.values().map(|zone| zone.hatch);
    assert!(hatches.eq([None, None, Some(hatch)]));
    let keepout = board.keepouts.values().next().unwrap();
    let barred = [Barred::Tracks, Barred::Vias, Barred::Fill];
    assert!(keepout.barred.iter().eq(&barred));
    let slot = Size {
        width: 3_200_000,
        height: 4_000_000,
    };
    assert_eq!(board.holes.values().nth(1).unwrap().drill, slot);
    let planes = board.drawings.values().map(|drawing| drawing.plane);
    let inner = Plane::Copper(Layer::Inner(1));
    assert!(planes.eq([Plane::Ink(Side::Top), inner, Plane::Note]));
    let text = &board.drawings.values().next().unwrap().ink.shape;
    assert!(matches!(text, InkShape::Text(text) if text.text == "Rev A"));
}

fn board(body: &str) -> String {
    format!("(board\n  (format 1)\n  {body})\n")
}

#[test]
fn reads_the_example() {
    let board = parse_pcb(EXAMPLE).unwrap();
    assert_eq!((board.parts.len(), board.tracks.len()), (2, 1));
    let outline = board.outline.unwrap().as_rectangle().unwrap();
    assert_eq!(outline.to.x, 20_000_000);
    assert_eq!(board.layers, 2);
    let part = &board.parts[&ID1.parse().unwrap()];
    assert_eq!(part.footprint.as_deref(), Some("R_0603"));
    assert_eq!(
        part.symbol.unwrap().to_string(),
        "11111111-1111-4111-8111-111111111111"
    );
    assert_eq!((part.reference.as_str(), part.side), ("R1", Side::Top));
    assert_eq!(board.tracks.values().next().unwrap().width, 250_000);
}

#[test]
fn writes_the_example_back_byte_for_byte() {
    let text = fs::read_to_string(EXAMPLE).unwrap();
    assert_eq!(serialize_pcb(&parse_pcb_str(&text).unwrap()).unwrap(), text);
}

#[test]
fn writes_an_empty_board_like_a_new_project() {
    let text = serialize_pcb(&Board::default()).unwrap();
    assert_eq!(text, "(board\n  (format 1))\n");
}

#[test]
fn allows_a_part_without_symbol_or_footprint() {
    let text = board(&part(ID1));
    let parsed = parse_pcb_str(&text).unwrap();
    assert_eq!(serialize_pcb(&parsed).unwrap(), text);
}

#[test]
fn rejects_mistakes() {
    let outline = "(outline :from 0mm 0mm :to 1mm 1mm)";
    for (body, expected) in [
        (format!("{} {}", part(ID1), track(ID1)), "used twice"),
        (format!("{outline} {outline}"), "only once"),
        (part(ID1).replace("bottom", "left"), "top, bottom"),
        (part(ID1).replace(":ref", ":symbol \"R1\" :ref"), "UUID"),
        (track(ID1).replace("0.2mm", "0mm"), "more than zero"),
        (track(ID1).replace(":side top", ""), "needs `:layer`"),
        (
            track(ID1).replace("side top", "layer inner0"),
            "top, inner1",
        ),
        (
            track(ID1).replace("side top", "layer inner31"),
            "top, inner1",
        ),
        ("(layers 1)".into(), "2 to 32"),
        ("(layers 33)".into(), "2 to 32"),
        ("(layers 4) (layers 4)".into(), "only once"),
        ("(limits :clearance -1mm)".into(), "negative"),
        ("(making :thickness 0mm)".into(), "more than zero"),
        ("(making :vias shut)".into(), "covered, open"),
        ("(teardrops :on holes)".into(), "pads, vias"),
        ("(teardrops :on pads :length 0)".into(), "1 to 400"),
        ("(teardrops :on pads :width 101)".into(), "1 to 100"),
        ("(defaults :width 0mm)".into(), "more than zero"),
        ("(class \"a\" :width 1mm)".into(), "needs `:nets`"),
        (
            "(rule \"a\" :kinds wing)".into(),
            "track, via, pad, zone, drawing, hole",
        ),
        ("(rule \"a\" :width 1mm)".into(), "min, usual, max"),
        ("(rule \"a\" :width min)".into(), "a length after"),
        ("(rule \"a\" :width)".into(), "needs a length"),
        ("(rule \"a\" :width min 1mm min 2mm)".into(), "twice"),
        ("(rule \"a\" :width min 1mm max 0.5mm)".into(), "in order"),
        ("(rule \"a\" :width usual 0mm)".into(), "more than zero"),
        ("(rule \"a\" :clearance max 1mm)".into(), "only `min`"),
        ("(rule \"a\" :skew min 1mm)".into(), "only `max` goes with"),
        ("(defaults :pair-gap 0mm)".into(), "more than zero"),
        ("(rule \"a\" :clearance min -1mm)".into(), "negative"),
        ("(rule \"a\" :wings min 1mm)".into(), "unexpected `:wings`"),
        (
            format!(
                "(zone \"{ID1}\" :layers top :from 0mm 0mm :to 1mm 1mm :clearance 0mm \
                 :width 1mm :hatch 1mm 0mm 0deg)"
            ),
            "more than zero",
        ),
        (
            format!("(via \"{ID1}\" :at 0mm 0mm :size 1mm :drill 1mm :layers bottom top)"),
            "front to the back",
        ),
        (
            format!("(via \"{ID1}\" :at 0mm 0mm :size 0mm :drill 1mm)"),
            "more than zero",
        ),
        (
            format!("(keepout \"{ID1}\" :no wings :layers top :from 0mm 0mm :to 1mm 1mm)"),
            "tracks, vias, lands, fill, parts",
        ),
        (
            format!("{} (hole \"{ID1}\" :at 0mm 0mm :drill 1mm)", part(ID1)),
            "used twice",
        ),
        (
            part(ID1).replace(":side bottom", ":side bottom :nets 1"),
            "a net after",
        ),
        (
            part(ID1).replace(":side bottom", ":side bottom :nets 1 \"A\" 1 \"B\""),
            "twice",
        ),
        (
            format!("(drawing \"{ID1}\" :side top :layer top :from 0mm 0mm :to 1mm 1mm)"),
            "`:side` and `:layer`",
        ),
        (
            format!(
                "(drawing \"{ID1}\" :side top :net \"A\" :from 0mm 0mm :to 1mm 1mm :width 1mm)"
            ),
            "unexpected `:net`",
        ),
        ("(rail)".into(), "unknown"),
        ("(level \"print\" bad)".into(), "error, warning, off"),
        (
            "(level \"print\" off) (level \"print\" off)".into(),
            "twice",
        ),
        (
            exception(ID1).replace(":says \"near\"", ""),
            "needs `:says`",
        ),
        (exception("R1"), "UUID"),
        (exception(ID1).replace(":note", ":why"), "unexpected `:why`"),
        (format!("{} {}", track(ID1), exception(ID1)), "used twice"),
    ] {
        match parse_pcb_str(&board(&body)) {
            Err(FileError::Parse(error)) => {
                assert_eq!(error.line, 3, "{body}: {error}");
                assert!(error.message.contains(expected), "{body}: {error}");
            }
            other => panic!("{body}: {other:?}"),
        }
    }
    assert!(parse_pcb_str("(schematic (format 1))").is_err());
}

#[test]
fn a_rule_that_is_not_there_is_the_usual_one() {
    let text = board("(limits :width 0.2mm) (defaults :via 0.7mm) (making :paste 0.1mm)");
    let rules = parse_pcb_str(&text).unwrap().rules;
    let usual = Board::default().rules;
    assert_eq!(
        (rules.making.paste, rules.making.thickness),
        (100_000, 1_600_000)
    );
    assert!(!rules.making.open_vias);
    assert_eq!((rules.limits.width, rules.defaults.via), (200_000, 700_000));
    assert_eq!(rules.limits.clearance, usual.limits.clearance);
    assert_eq!(rules.defaults.drill, usual.defaults.drill);
}

#[test]
fn saves_and_reloads() {
    let path = std::env::temp_dir().join(format!("nova-{}.nva_pcb", Uuid::new_v4()));
    let mut board = parse_pcb(EXAMPLE).unwrap();
    save_pcb(&path, &board).unwrap();
    assert_eq!(parse_pcb(&path).unwrap(), board);

    for track in board.tracks.values_mut() {
        track.width = 0;
    }
    assert!(matches!(
        save_pcb(&path, &board),
        Err(FileError::Invalid(_))
    ));
    fs::remove_file(path).unwrap();
}

const DIMENSIONS: &str = concat!(
    r#"(dimension "11111111-1111-4111-8111-111111111111" :measure level :from 0mm 0mm :to 40mm 0mm :away -5mm :size 1.5mm :width 0.15mm)"#,
    "\n  ",
    r#"(dimension "22222222-2222-4222-8222-222222222222" :side top :measure diameter :from 5mm 5mm :to 6.6mm 5mm :away 2mm :size 1mm :width 0.12mm)"#,
);

#[test]
fn dimensions_come_back_as_they_were() {
    let text = format!("(board\n  (format 1)\n  {DIMENSIONS})\n");
    let board = parse_pcb_str(&text).unwrap();
    let said: Vec<String> = board.dimensions.values().map(|it| it.text()).collect();
    assert_eq!(said, ["40", "\u{2300}3.2"]);
    let planes = board.dimensions.values().map(|it| it.plane);
    assert!(planes.eq([Plane::Note, Plane::Ink(Side::Top)]));
    assert_eq!(serialize_pcb(&board).unwrap(), text);

    for (from, to, says) in [
        (":measure level", ":measure width", "one of level, upright"),
        (":size 1.5mm", ":size 0mm", "more than"),
        (":away -5mm ", "", ":away"),
        (":side top", ":layer top", ":layer"),
    ] {
        let error = parse_pcb_str(&text.replace(from, to)).unwrap_err();
        assert!(error.to_string().contains(says), "{to}: {error}");
    }
}
