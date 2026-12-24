//! Footprints that are made from a few numbers of a data sheet.

use std::collections::BTreeSet;

use nova_core::{Footprint, InkShape, Land, LandKind, LandShape, Point, Size};
use nova_layout::packages::{Package, Pattern, PatternError, built_in, find};
use nova_parser::parser::fp_parser::{parse_fp_str, serialize_fp};

const MM: i64 = 1_000_000;

fn size(width: i64, height: i64) -> Size {
    Size { width, height }
}

/// Eight pins on two sides.
fn so8() -> Pattern {
    Pattern {
        package: Package::TwoSides,
        rows: 4,
        pitch: 1_270_000,
        span: size(5 * MM, 0),
        pad: size(1_600_000, 600_000),
        body: size(3_900_000, 4_900_000),
        ..Pattern::default()
    }
}

fn at(footprint: &Footprint, number: &str) -> (i64, i64) {
    let land = land(footprint, number);
    (land.at.x, land.at.y)
}

fn land<'f>(footprint: &'f Footprint, number: &str) -> &'f Land {
    let mut lands = footprint.lands.iter();
    lands.find(|land| land.number == number).expect(number)
}

#[test]
fn a_chip_has_a_pad_at_each_end() {
    let chip = Pattern {
        package: Package::Chip,
        span: size(1_650_000, 0),
        pad: size(800_000, 950_000),
        body: size(1_600_000, 800_000),
        ..Pattern::default()
    };
    let made = chip.make("Chip").unwrap();
    assert_eq!(made.name, "Chip");
    assert_eq!(at(&made, "1"), (-825_000, 0));
    assert_eq!(at(&made, "2"), (825_000, 0));
    assert_eq!(land(&made, "1").size, size(800_000, 950_000));
    let area = made.keepout.unwrap();
    // A quarter of a millimeter around the pads.
    assert_eq!(
        area.corners[0].at,
        Point {
            x: -1_475_000,
            y: -725_000
        }
    );
}

#[test]
fn pins_go_down_the_left_side_and_up_the_right_one() {
    let made = so8().make("SO8").unwrap();
    assert_eq!(made.lands.len(), 8);
    assert_eq!(at(&made, "1"), (-2_500_000, -1_905_000));
    assert_eq!(at(&made, "4"), (-2_500_000, 1_905_000));
    assert_eq!(at(&made, "5"), (2_500_000, 1_905_000));
    assert_eq!(at(&made, "8"), (2_500_000, -1_905_000));
}

#[test]
fn places_without_a_pin_are_not_counted() {
    // Two pins on the left, and one between them on the right.
    let sot23 = Pattern {
        rows: 3,
        pitch: 950_000,
        without: vec![2, 4, 6],
        ..so8()
    };
    let made = sot23.make("SOT-23").unwrap();
    assert_eq!(made.lands.len(), 3);
    assert_eq!(at(&made, "2"), (-2_500_000, 950_000));
    assert_eq!(at(&made, "3"), (2_500_000, 0));
}

#[test]
fn a_tab_takes_the_right_side() {
    let made = Pattern {
        package: Package::Tab,
        rows: 3,
        pitch: 2_300_000,
        span: size(6_300_000, 0),
        pad: size(2 * MM, 1_500_000),
        slug: Some(size(2 * MM, 3_800_000)),
        ..so8()
    };
    let made = made.make("SOT-223").unwrap();
    assert_eq!(made.lands.len(), 4);
    // It is one with the pin in the middle.
    let tab = made.lands.last().unwrap();
    assert_eq!((tab.number.as_str(), tab.at.x), ("2", 3_150_000));
    assert_eq!(tab.size, size(2 * MM, 3_800_000));
}

#[test]
fn pins_go_around_four_sides_against_the_clock() {
    let qfp = Pattern {
        package: Package::FourSides,
        rows: 3,
        columns: 2,
        pitch: 800_000,
        span: size(8 * MM, 6 * MM),
        pad: size(1_500_000, 400_000),
        body: size(6 * MM, 4 * MM),
        slug: Some(size(2 * MM, MM)),
        ..Pattern::default()
    };
    let made = qfp.make("QFP").unwrap();
    assert_eq!(made.lands.len(), 11);
    assert_eq!(at(&made, "1"), (-4 * MM, -800_000));
    assert_eq!(at(&made, "4"), (-400_000, 3 * MM));
    assert_eq!(land(&made, "4").size, size(400_000, 1_500_000));
    assert_eq!(at(&made, "6"), (4 * MM, 800_000));
    assert_eq!(at(&made, "9"), (400_000, -3 * MM));
    // The one in the middle comes last.
    assert_eq!(at(&made, "11"), (0, 0));
}

#[test]
fn a_header_is_counted_across() {
    let header = Pattern {
        package: Package::Header,
        rows: 3,
        columns: 2,
        pitch: 2_540_000,
        pad: size(1_700_000, 1_700_000),
        drill: MM,
        body: size(5_080_000, 7_620_000),
        ..Pattern::default()
    };
    let made = header.make("Header").unwrap();
    assert_eq!(at(&made, "1"), (-1_270_000, -2_540_000));
    assert_eq!(at(&made, "2"), (1_270_000, -2_540_000));
    assert_eq!(at(&made, "3"), (-1_270_000, 0));
    let (first, second) = (land(&made, "1"), land(&made, "2"));
    assert_eq!((first.kind, first.shape), (LandKind::Thru, LandShape::Rect));
    assert_eq!(second.shape, LandShape::Circle);
    assert_eq!(second.drill, Some(size(MM, MM)));
}

#[test]
fn balls_have_a_letter_for_their_row() {
    let balls = Pattern {
        package: Package::Balls,
        rows: 10,
        columns: 3,
        pitch: 500_000,
        pad: size(250_000, 250_000),
        body: size(2 * MM, 6 * MM),
        without: vec![5],
        ..Pattern::default()
    };
    let made = balls.make("BGA").unwrap();
    assert_eq!(made.lands.len(), 29);
    assert_eq!(at(&made, "A1"), (-500_000, -2_250_000));
    // Without the letters that look like a number.
    assert_eq!(at(&made, "K3"), (500_000, 2_250_000));
    assert!(
        made.lands
            .iter()
            .all(|land| land.number != "B2" && !land.number.starts_with('I'))
    );
}

#[test]
fn what_cannot_be_made_is_said() {
    let wrong = |change: &dyn Fn(&mut Pattern)| {
        let mut pattern = so8();
        change(&mut pattern);
        pattern.make("X").unwrap_err()
    };
    assert_eq!(wrong(&|p| p.rows = 0), PatternError::Pins);
    assert_eq!(wrong(&|p| p.rows = 5000), PatternError::Pins);
    assert_eq!(wrong(&|p| p.pad.width = 0), PatternError::Pad);
    assert_eq!(wrong(&|p| p.pitch = 600_000), PatternError::Pitch);
    assert_eq!(wrong(&|p| p.span.width = 1_500_000), PatternError::Span);
    assert_eq!(wrong(&|p| p.drill = 600_000), PatternError::Drill);
    assert_eq!(wrong(&|p| p.pitch = i64::MAX / 2), PatternError::TooLarge);
    assert_eq!(
        wrong(&|p| p.without = (1..=8).collect()),
        PatternError::Pins
    );
    assert_eq!(
        wrong(&|p| p.slug = Some(size(4 * MM, MM))),
        PatternError::Slug
    );
}

#[test]
fn there_is_an_example_of_every_package() {
    for package in Package::ALL {
        let example = Pattern::example(package);
        assert_eq!(example.package, package);
        let made = example.make("X");
        assert!(made.is_ok(), "{package:?}: {made:?}");
    }
}

/// The rectangle that a land takes, `more` larger on each side.
fn taken(land: &Land, more: i64) -> [i64; 4] {
    let (width, height) = (land.size.width / 2 + more, land.size.height / 2 + more);
    [
        land.at.x - width,
        land.at.y - height,
        land.at.x + width,
        land.at.y + height,
    ]
}

fn meet(a: [i64; 4], b: [i64; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

#[test]
fn every_built_in_footprint_is_sound() {
    let mut names = BTreeSet::new();
    for footprint in built_in() {
        let name = &footprint.name;
        assert!(names.insert(name.clone()), "{name} is there twice");
        assert!(footprint.about.is_some(), "{name}");
        let text = serialize_fp(footprint).unwrap();
        assert_eq!(&parse_fp_str(&text).unwrap(), footprint, "{name}");
        for (index, land) in footprint.lands.iter().enumerate() {
            // Far enough apart for solder mask between them.
            for other in &footprint.lands[..index] {
                assert!(
                    !meet(taken(land, 50_000), taken(other, 50_000)),
                    "{name}: {}",
                    land.number
                );
            }
            for ink in &footprint.ink {
                let ends = match &ink.shape {
                    InkShape::Line { from, to } => [from.x, from.y, to.x, to.y],
                    InkShape::Circle { at, radius, .. } => {
                        [at.x - radius, at.y - radius, at.x + radius, at.y + radius]
                    }
                    other => panic!("{name}: {other:?}"),
                };
                let half = ink.width / 2;
                let area = [
                    ends[0].min(ends[2]) - half,
                    ends[1].min(ends[3]) - half,
                    ends[0].max(ends[2]) + half,
                    ends[1].max(ends[3]) + half,
                ];
                assert!(
                    !meet(taken(land, 149_000), area),
                    "{name}: ink on {}",
                    land.number
                );
            }
        }
        let corners = &footprint.keepout.as_ref().unwrap().corners;
        let (low, high) = (corners[0].at, corners[2].at);
        for land in &footprint.lands {
            let [left, top, right, bottom] = taken(land, 240_000);
            assert!(
                low.x <= left && low.y <= top && right <= high.x && bottom <= high.y,
                "{name}"
            );
        }
    }
    for name in [
        "Chip_0402",
        "Chip_1206",
        "SOIC-8",
        "SOT-23",
        "LQFP-48",
        "QFN-32",
        "DIP-8",
        "Header_1x04",
        "Header_2x05",
    ] {
        assert!(find(name).is_some(), "{name}");
    }
}
