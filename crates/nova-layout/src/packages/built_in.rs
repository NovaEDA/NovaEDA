//! The footprints that come with the program.

use std::sync::LazyLock;

use nova_core::{Footprint, Size};

use super::{Package, Pattern};

/// The footprints that come with the program, in the order of their kinds.
pub fn built_in() -> &'static [Footprint] {
    static ALL: LazyLock<Vec<Footprint>> = LazyLock::new(make_all);
    &ALL
}

/// The footprint of this name that comes with the program.
pub fn find(name: &str) -> Option<&'static Footprint> {
    built_in().iter().find(|footprint| footprint.name == name)
}

/// A length in millimeters.
fn mm(length: f64) -> i64 {
    (length * 1e6).round() as i64
}

fn size((width, height): (f64, f64)) -> Size {
    Size {
        width: mm(width),
        height: mm(height),
    }
}

/// The footprints that are made so far.
#[derive(Default)]
struct Shelf(Vec<Footprint>);

impl Shelf {
    fn add(&mut self, name: &str, about: &str, pattern: Pattern) {
        let made = pattern.make(name);
        let mut footprint = made.unwrap_or_else(|error| panic!("{name}: {error}"));
        footprint.about = Some(about.to_string());
        self.0.push(footprint);
    }
}

/// Pins at both ends: the span and the lands, then the body.
fn chip(span: f64, pad: (f64, f64), body: (f64, f64)) -> Pattern {
    Pattern {
        package: Package::Chip,
        span: size((span, 0.0)),
        pad: size(pad),
        body: size(body),
        ..Pattern::default()
    }
}

/// Pins on two sides.
fn two_sides(rows: usize, pitch: f64, span: f64, pad: (f64, f64), body: (f64, f64)) -> Pattern {
    Pattern {
        package: Package::TwoSides,
        rows,
        pitch: mm(pitch),
        ..chip(span, pad, body)
    }
}

/// As many pins on each of four sides, of a square body.
fn four_sides(side: usize, pitch: f64, span: f64, pad: (f64, f64), body: f64) -> Pattern {
    Pattern {
        package: Package::FourSides,
        columns: side,
        span: size((span, span)),
        ..two_sides(side, pitch, span, pad, (body, body))
    }
}

fn make_all() -> Vec<Footprint> {
    let mut shelf = Shelf::default();
    add_chips(&mut shelf);
    add_diodes(&mut shelf);
    add_transistors(&mut shelf);
    add_small_outlines(&mut shelf);
    add_flat_packs(&mut shelf);
    add_with_leads(&mut shelf);
    add_headers(&mut shelf);
    shelf.0
}

/// Resistors, capacitors and inductors.
fn add_chips(shelf: &mut Shelf) {
    for (code, span, pad, body) in [
        ("0201", 0.64, (0.46, 0.4), (0.6, 0.3)),
        ("0402", 1.02, (0.54, 0.64), (1.0, 0.5)),
        ("0603", 1.65, (0.8, 0.95), (1.6, 0.8)),
        ("0805", 1.825, (1.025, 1.4), (2.0, 1.25)),
        ("1206", 2.925, (1.125, 1.75), (3.2, 1.6)),
        ("1210", 2.925, (1.125, 2.65), (3.2, 2.5)),
        ("2010", 4.625, (1.225, 2.65), (5.0, 2.5)),
        ("2512", 5.925, (1.225, 3.35), (6.3, 3.2)),
    ] {
        let (long, wide) = body;
        let about = format!("Chip part {code}, {long} x {wide} mm");
        shelf.add(&format!("Chip_{code}"), &about, chip(span, pad, body));
    }
    let crystal = two_sides(2, 2.2, 1.7, (1.2, 1.4), (2.5, 3.2));
    shelf.add("Crystal_3225", "Crystal with 4 pads, 3.2 x 2.5 mm", crystal);
}

/// Parts whose first pin is the cathode.
fn add_diodes(shelf: &mut Shelf) {
    for (name, span, pad, body) in [
        ("LED_0603", 1.65, (0.8, 0.95), (1.6, 0.8)),
        ("LED_0805", 1.875, (0.975, 1.4), (2.0, 1.25)),
        ("SOD-323", 2.1, (0.6, 0.45), (1.7, 1.25)),
        ("SOD-123", 3.3, (0.9, 1.2), (2.7, 1.6)),
        ("SMA", 4.0, (2.5, 1.8), (4.3, 2.6)),
        ("SMB", 4.3, (2.5, 2.3), (4.6, 3.6)),
        ("SMC", 6.8, (2.5, 3.3), (6.9, 5.9)),
    ] {
        let (long, wide) = body;
        let about = format!("{name}, {long} x {wide} mm, pad 1 is the cathode");
        let pattern = Pattern {
            is_polar: true,
            ..chip(span, pad, body)
        };
        shelf.add(name, &about, pattern);
    }
}

fn add_transistors(shelf: &mut Shelf) {
    let sot23 = |without: &[usize]| Pattern {
        without: without.to_vec(),
        ..two_sides(3, 0.95, 2.275, (1.325, 0.6), (1.6, 2.9))
    };
    let three = Pattern {
        without: vec![2, 4, 6],
        ..two_sides(3, 0.95, 1.875, (1.475, 0.6), (1.3, 2.9))
    };
    let sc70 = |without: &[usize]| Pattern {
        without: without.to_vec(),
        ..two_sides(3, 0.65, 1.775, (0.925, 0.45), (1.25, 2.0))
    };
    shelf.add("SOT-23", "SOT-23 with 3 pins", three);
    shelf.add("SOT-23-5", "SOT-23 with 5 pins", sot23(&[5]));
    shelf.add("SOT-23-6", "SOT-23 with 6 pins", sot23(&[]));
    shelf.add("SOT-323", "SOT-323 (SC-70) with 3 pins", sc70(&[2, 4, 6]));
    shelf.add("SOT-353", "SOT-353 (SC-70) with 5 pins", sc70(&[5]));
    shelf.add("SOT-363", "SOT-363 (SC-70) with 6 pins", sc70(&[]));

    let tab = |pitch, span, pad, body, slug, without: &[usize]| Pattern {
        package: Package::Tab,
        slug: Some(size(slug)),
        without: without.to_vec(),
        ..two_sides(3, pitch, span, pad, body)
    };
    let sot223 = tab(2.3, 6.3, (2.0, 1.5), (3.5, 6.5), (2.0, 3.8), &[]);
    shelf.add("SOT-223", "SOT-223, the tab is pin 2", sot223);
    let dpak = tab(2.28, 8.4, (2.2, 1.2), (0.0, 0.0), (6.4, 5.8), &[2]);
    shelf.add("TO-252", "TO-252 (DPAK), the tab is pin 2", dpak);
    let d2pak = tab(2.54, 11.55, (4.6, 1.1), (0.0, 0.0), (9.4, 10.8), &[2]);
    shelf.add("TO-263", "TO-263 (D2PAK), the tab is pin 2", d2pak);
}

/// Small packages with pins on two sides.
fn add_small_outlines(shelf: &mut Shelf) {
    for (family, pins, pitch, span, pad, body) in [
        ("SOIC", 8, 1.27, 4.95, (1.95, 0.6), (3.9, 4.9)),
        ("SOIC", 14, 1.27, 4.95, (1.95, 0.6), (3.9, 8.7)),
        ("SOIC", 16, 1.27, 4.95, (1.95, 0.6), (3.9, 9.9)),
        ("SOICW", 16, 1.27, 9.3, (2.05, 0.6), (7.5, 10.3)),
        ("SOICW", 18, 1.27, 9.3, (2.05, 0.6), (7.5, 11.6)),
        ("SOICW", 20, 1.27, 9.3, (2.05, 0.6), (7.5, 12.8)),
        ("SOICW", 24, 1.27, 9.3, (2.05, 0.6), (7.5, 15.4)),
        ("SOICW", 28, 1.27, 9.3, (2.05, 0.6), (7.5, 17.9)),
        ("MSOP", 8, 0.65, 4.225, (1.625, 0.4), (3.0, 3.0)),
        ("MSOP", 10, 0.5, 4.2, (1.5, 0.35), (3.0, 3.0)),
        ("TSSOP", 8, 0.65, 5.725, (1.475, 0.4), (4.4, 3.0)),
        ("TSSOP", 14, 0.65, 5.725, (1.475, 0.4), (4.4, 5.0)),
        ("TSSOP", 16, 0.65, 5.725, (1.475, 0.4), (4.4, 5.0)),
        ("TSSOP", 20, 0.65, 5.725, (1.475, 0.4), (4.4, 6.5)),
        ("TSSOP", 24, 0.65, 5.725, (1.475, 0.4), (4.4, 7.8)),
        ("TSSOP", 28, 0.65, 5.725, (1.475, 0.4), (4.4, 9.7)),
        ("SSOP", 20, 0.65, 7.0, (1.9, 0.4), (5.3, 7.2)),
        ("SSOP", 24, 0.65, 7.0, (1.9, 0.4), (5.3, 8.2)),
        ("SSOP", 28, 0.65, 7.0, (1.9, 0.4), (5.3, 10.2)),
    ] {
        let (wide, long) = body;
        let about = format!("{family} with {pins} pins, {wide} x {long} mm, {pitch} mm pitch");
        let pattern = two_sides(pins / 2, pitch, span, pad, body);
        shelf.add(&format!("{family}-{pins}"), &about, pattern);
    }
}

/// Packages with pins on four sides, and those with balls.
fn add_flat_packs(shelf: &mut Shelf) {
    for (pins, pitch, span, pad, body) in [
        (32, 0.8, 8.35, (1.5, 0.5), 7.0),
        (44, 0.8, 11.325, (1.475, 0.55), 10.0),
        (48, 0.5, 8.325, (1.475, 0.3), 7.0),
        (64, 0.5, 11.35, (1.55, 0.3), 10.0),
        (100, 0.5, 15.35, (1.6, 0.3), 14.0),
        (144, 0.5, 21.325, (1.475, 0.3), 20.0),
    ] {
        let about = format!("LQFP with {pins} pins, {body} x {body} mm, {pitch} mm pitch");
        let pattern = four_sides(pins / 4, pitch, span, pad, body);
        shelf.add(&format!("LQFP-{pins}"), &about, pattern);
    }
    for (pins, body, slug) in [
        (16, 3.0, 1.7),
        (20, 4.0, 2.5),
        (24, 4.0, 2.6),
        (28, 5.0, 3.3),
        (32, 5.0, 3.3),
        (40, 6.0, 4.5),
        (48, 7.0, 5.3),
        (56, 8.0, 5.6),
        (64, 9.0, 6.0),
    ] {
        let about = format!(
            "QFN with {pins} pins, {body} x {body} mm, 0.5 mm pitch, pad of {slug} mm below"
        );
        let pattern = Pattern {
            slug: Some(size((slug, slug))),
            ..four_sides(pins / 4, 0.5, body - 0.125, (0.875, 0.25), body)
        };
        shelf.add(&format!("QFN-{pins}"), &about, pattern);
    }
    for (balls, side, pitch, pad, body) in [
        (64, 8, 0.8, 0.4, 7.0),
        (100, 10, 1.0, 0.45, 11.0),
        (256, 16, 1.0, 0.45, 17.0),
    ] {
        let about = format!("BGA with {balls} balls, {body} x {body} mm, {pitch} mm pitch");
        let pattern = Pattern {
            package: Package::Balls,
            columns: side,
            ..two_sides(side, pitch, 0.0, (pad, pad), (body, body))
        };
        shelf.add(&format!("BGA-{balls}"), &about, pattern);
    }
}

/// Parts whose leads go through the board.
fn add_with_leads(shelf: &mut Shelf) {
    let drilled = |drill, pattern| Pattern {
        drill: mm(drill),
        ..pattern
    };
    for pins in [4, 6, 8, 14, 16, 18, 20, 24, 28, 40] {
        let rows = pins / 2;
        let long = rows as f64 * 2.54;
        for (name, span) in [("DIP", 7.62), ("DIPW", 15.24)] {
            // Few pins never come in wide, and many always do.
            if (name == "DIPW" && pins < 24) || (name == "DIP" && pins == 40) {
                continue;
            }
            let about = format!("{name} with {pins} pins, {span} mm between the rows");
            let pattern = two_sides(rows, 2.54, span, (1.6, 1.6), (span - 1.27, long));
            shelf.add(&format!("{name}-{pins}"), &about, drilled(0.8, pattern));
        }
    }
    for (name, about, span, pad, drill, body) in [
        (
            "Axial_7.62mm",
            "Part with leads bent to 7.62 mm",
            7.62,
            1.6,
            0.8,
            (3.6, 1.6),
        ),
        (
            "Axial_10.16mm",
            "Part with leads bent to 10.16 mm",
            10.16,
            1.6,
            0.8,
            (6.3, 2.5),
        ),
        (
            "Axial_15.24mm",
            "Part with leads bent to 15.24 mm",
            15.24,
            2.4,
            1.2,
            (9.0, 3.2),
        ),
        (
            "Disc_2.50mm",
            "Disc capacitor, 2.5 mm between the leads",
            2.5,
            1.6,
            0.8,
            (5.0, 2.5),
        ),
        (
            "Disc_5.00mm",
            "Disc capacitor, 5 mm between the leads",
            5.0,
            1.6,
            0.8,
            (7.0, 2.5),
        ),
        (
            "Crystal_HC49",
            "Crystal HC-49 with leads",
            4.88,
            1.5,
            0.8,
            (11.0, 4.7),
        ),
    ] {
        shelf.add(name, about, drilled(drill, chip(span, (pad, pad), body)));
    }
}

/// Pin headers and terminals.
fn add_headers(shelf: &mut Shelf) {
    let header = |rows: usize, columns: usize, pitch: f64, pad: f64, drill: f64, wide: f64| {
        let body = (wide, rows as f64 * pitch);
        Pattern {
            package: Package::Header,
            columns,
            drill: mm(drill),
            ..two_sides(rows, pitch, 0.0, (pad, pad), body)
        }
    };
    let single = (1..=10).chain([12, 15, 16, 20, 40]).map(|rows| (1, rows));
    let double = (2..=10).chain([13, 20]).map(|rows| (2, rows));
    for (columns, rows) in single.chain(double) {
        let about = format!("Pin header, {columns} x {rows} pins, 2.54 mm pitch");
        let pattern = header(rows, columns, 2.54, 1.7, 1.0, columns as f64 * 2.54);
        shelf.add(&format!("Header_{columns}x{rows:02}"), &about, pattern);
    }
    for rows in 2..=4 {
        let about = format!("Screw terminal with {rows} pins, 5.08 mm pitch");
        let pattern = header(rows, 1, 5.08, 2.6, 1.3, 9.0);
        shelf.add(&format!("Terminal_1x{rows:02}"), &about, pattern);
    }
}
