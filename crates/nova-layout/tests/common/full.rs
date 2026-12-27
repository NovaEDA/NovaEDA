//! A board with something of every kind on it, for the files that it is made
//! from.

#![allow(dead_code)]

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use nova_core::{
    Align, Build, Caption, Contour, Drawing, Entry, FIRST_SHEET, Footprint, Hole, Id, Ink,
    InkShape, Land, LandKind, LandShape, Layer, Order, Part, PlacedSymbol, Plane, Point, Project,
    Side, Size, SymbolInfo, SymbolLibrary, Text, Track, Via, Zone,
};
use nova_layout::fab::Form;

pub const MM: i64 = 1_000_000;

/// A point so many tenths of a millimeter from the origin.
pub fn t(x: i64, y: i64) -> Point {
    Point {
        x: x * MM / 10,
        y: y * MM / 10,
    }
}

pub fn id(number: u128) -> Id {
    Id::from_u128(number)
}

pub fn net(name: &str) -> Option<String> {
    Some(name.to_string())
}

pub fn land(number: &str, kind: LandKind, shape: LandShape, at: Point) -> Land {
    Land {
        number: number.into(),
        kind,
        shape,
        at,
        size: Size {
            width: MM,
            height: 6 * MM / 10,
        },
        ..Land::default()
    }
}

/// A board of four layers with something of every kind on it.
pub fn project() -> Project {
    let mut round = land("2", LandKind::Smd, LandShape::Rect, t(20, 0));
    round.corner = MM / 5;
    let mut thru = land("A,1", LandKind::Thru, LandShape::Oval, t(0, 30));
    thru.size.width = 2 * MM;
    thru.drill = Some(Size {
        width: 12 * MM / 10,
        height: 3 * MM / 10,
    });
    let mut odd = land("3", LandKind::Smd, LandShape::Polygon, t(20, 30));
    odd.outline = Contour::polygon([t(-6, -6), t(6, -6), t(0, 0), t(6, 6), t(-6, 6)]);
    let footprint = Footprint {
        name: "ODD".into(),
        lands: vec![
            land("1", LandKind::Smd, LandShape::Rect, t(0, 0)),
            round,
            thru,
            odd,
            land("4", LandKind::Back, LandShape::Circle, t(0, -20)),
        ],
        holes: vec![Hole {
            at: t(20, -20),
            drill: Size {
                width: MM,
                height: MM,
            },
            ..Hole::default()
        }],
        ink: vec![Ink {
            shape: InkShape::Line {
                from: t(-10, 0),
                to: t(30, 0),
            },
            width: MM / 5,
        }],
        ..Footprint::default()
    };
    let mut project = Project::default();
    project.libraries.footprints.push(footprint);
    let board = &mut project.board;
    board.layers = 4;
    board.rules.limits.mask = MM / 20;
    board.rules.making.paste = MM / 25;
    let mut outline = Contour::rectangle(t(0, 0), t(300, 200));
    outline.corners[0].over = Some(t(150, -20));
    board.outline = Some(outline);
    board.cuts.insert(id(90), Contour::circle(t(270, 100), MM));
    for (number, at, turn, side) in [
        (1, t(50, 50), 0, Side::Top),
        (2, t(120, 60), 30_000, Side::Top),
        (3, t(60, 130), 90_000, Side::Bottom),
    ] {
        let part = Part {
            symbol: Some(id(100 + number)),
            footprint: net("ODD"),
            reference: format!("U{number}"),
            at,
            turn,
            side,
            caption: Some(Caption {
                at: t(5, -40),
                size: MM,
                turn: 0,
            }),
            nets: [("1", "GND"), ("A,1", "IN*OUT")]
                .map(|(land, net)| (land.to_string(), net.to_string()))
                .into(),
            locked: false,
        };
        board.parts.insert(id(number), part);
    }
    let track = Track {
        from: t(50, 50),
        to: t(120, 90),
        width: MM / 4,
        layer: Layer::Top,
        net: net("GND"),
    };
    board.tracks.insert(id(10), track);
    let via = |at, from, to| Via {
        at,
        size: 6 * MM / 10,
        drill: 3 * MM / 10,
        from,
        to,
        net: net("GND"),
    };
    board
        .vias
        .insert(id(20), via(t(120, 90), Layer::Top, Layer::Bottom));
    board
        .vias
        .insert(id(21), via(t(150, 90), Layer::Top, Layer::Inner(1)));
    board
        .vias
        .insert(id(22), via(t(160, 90), Layer::Inner(1), Layer::Inner(2)));
    let zone = Zone {
        net: net("GND"),
        layers: BTreeSet::from([Layer::Top, Layer::Inner(1)]),
        contour: Contour::rectangle(t(5, 5), t(290, 195)),
        clearance: 200_000,
        width: 250_000,
        ..Zone::default()
    };
    board.zones.insert(id(30), zone);
    let hole = Hole {
        at: t(200, 150),
        drill: Size {
            width: 3 * MM,
            height: 3 * MM,
        },
        ..Hole::default()
    };
    board.holes.insert(id(40), hole);
    let text = |says: &str, at| {
        InkShape::Text(Text {
            text: says.into(),
            at,
            align: Align::Left,
            size: MM,
            turn: 0,
        })
    };
    let filled = InkShape::Polygon {
        contour: Contour::rectangle(t(200, 20), t(240, 40)),
        filled: true,
    };
    let drawings = [
        (Plane::Ink(Side::Top), text("Rev 1", t(180, 60))),
        (Plane::Ink(Side::Bottom), text("Back", t(180, 60))),
        (Plane::Copper(Layer::Bottom), text("Cu", t(180, 90))),
        (Plane::Ink(Side::Top), filled),
        (Plane::Note, text("Note", t(180, 120))),
    ];
    for (number, (plane, shape)) in drawings.into_iter().enumerate() {
        let drawing = Drawing {
            plane,
            net: None,
            ink: Ink {
                shape,
                width: MM / 5,
            },
        };
        board.drawings.insert(id(50 + number as u128), drawing);
    }
    project
}

/// Whether there is something at a point, as the last piece there says.
pub fn is_there(plot: &[(bool, &Form)], point: Point) -> bool {
    let mut over = plot.iter().rev().filter(|(_, form)| form.has(point));
    over.next().is_some_and(|(is_clear, _)| !is_clear)
}

/// How far a point is from every edge, at least.
pub fn is_near_edge(plot: &[(bool, &Form)], point: Point) -> bool {
    let is = is_there(plot, point);
    let around = [
        (-1, 0),
        (1, 0),
        (0, -1),
        (0, 1),
        (-1, -1),
        (1, 1),
        (-1, 1),
        (1, -1),
    ];
    around.iter().any(|(x, y)| {
        let beside = Point {
            x: point.x + x * 6_000,
            y: point.y + y * 6_000,
        };
        is_there(plot, beside) != is
    })
}

/// The last second of a leap day.
pub fn made() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_709_251_199)
}

/// A board with parts of a schematic: two alike, another of these that is left
/// out, one that has a code and one without a symbol.
pub fn bought() -> Project {
    let mut project = Project::default();
    project.libraries.footprints.push(Footprint {
        name: "R_0603".into(),
        lands: vec![
            land("1", LandKind::Smd, LandShape::Rect, t(-8, 0)),
            land("2", LandKind::Smd, LandShape::Rect, t(8, 0)),
        ],
        ..Footprint::default()
    });
    project.libraries.footprints.push(Footprint {
        name: "Logo".into(),
        ..Footprint::default()
    });
    let symbol = SymbolInfo {
        name: "Chip".into(),
        order: Some(Order {
            maker: "Some & Co".into(),
            code: "AB<12>".into(),
        }),
        ..SymbolInfo::default()
    };
    project.libraries.symbols.push(SymbolLibrary {
        name: "own".into(),
        entries: vec![Entry::Symbol(symbol)],
    });
    project.board.outline = Some(Contour::rectangle(t(0, 0), t(300, 200)));
    for (number, reference, value, lib, is_left_out) in [
        (1, "R10", "10k", None, false),
        (2, "R2", "10k", None, false),
        (3, "R3", "10k", None, true),
        (4, "U1", "Chip", Some("own/Chip"), false),
    ] {
        let symbol = PlacedSymbol {
            sheet: FIRST_SHEET,
            lib: lib.map(str::to_string),
            unit: None,
            reference: reference.into(),
            value: value.into(),
            footprint: net("R_0603"),
            fields: Default::default(),
            at: Point::default(),
            turn: 0,
            flip: false,
            build: Build {
                is_left_out,
                ..Build::default()
            },
            spice: Default::default(),
            swaps: Default::default(),
        };
        project.schematic.symbols.insert(id(100 + number), symbol);
        let part = part(
            reference,
            "R_0603",
            Some(id(100 + number)),
            t(40 * number as i64, 50),
        );
        project.board.parts.insert(id(number), part);
    }
    let logo = part("G1", "Logo", None, t(200, 150));
    project.board.parts.insert(id(5), logo);
    project
}

pub fn part(reference: &str, footprint: &str, symbol: Option<Id>, at: Point) -> Part {
    Part {
        symbol,
        footprint: net(footprint),
        reference: reference.into(),
        at,
        ..Part::default()
    }
}

/// Holds what was read against what the board shows, at many points of it.
pub fn assert_alike(name: &str, own: &[(bool, &Form)], read: &[(bool, &Form)]) {
    let mut on = 0;
    for x in (-100_000..30_500_000).step_by(170_003) {
        for y in (-2_500_000..20_500_000).step_by(130_007) {
            let point = Point { x, y };
            let is = is_there(own, point);
            on += usize::from(is);
            assert!(
                is_there(read, point) == is || is_near_edge(own, point),
                "{name}: {point:?} is {is}"
            );
        }
    }
    assert!(on > 3, "{name}: {on}");
}
