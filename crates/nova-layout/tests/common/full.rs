//! A board with something of every kind on it, for the files that it is made
//! from.

#![allow(dead_code)]

use std::collections::BTreeSet;

use nova_core::{
    Align, Caption, Contour, Drawing, Footprint, Hole, Id, Ink, InkShape, Land, LandKind,
    LandShape, Layer, Part, Plane, Point, Project, Side, Size, Text, Track, Via, Zone,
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
