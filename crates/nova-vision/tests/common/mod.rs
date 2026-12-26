//! A small board.

#![allow(dead_code)]

use std::collections::BTreeSet;

use nova_core::{
    Contour, Footprint, Hole, Id, Land, LandKind, LandShape, Part, Point, Project, Side, Size,
};
use nova_layout::Look;

const MM: i64 = 1_000_000;

fn at(x: i64, y: i64) -> Point {
    Point {
        x: x * MM,
        y: y * MM,
    }
}

/// A board of 40 mm by 20 mm that begins far from the origin, with a hole of
/// 4 mm in its middle and a part on each side.
pub fn project() -> Project {
    let land = |number: &str, x: i64| Land {
        number: number.into(),
        kind: LandKind::Smd,
        shape: LandShape::Rect,
        at: at(x, 0),
        size: Size {
            width: MM,
            height: 2 * MM,
        },
        ..Land::default()
    };
    let footprint = Footprint {
        name: "R".into(),
        lands: vec![land("1", -2), land("2", 2)],
        ..Footprint::default()
    };
    let mut project = Project::default();
    project.libraries.footprints.push(footprint);
    let board = &mut project.board;
    board.rules.making.thickness = 16 * MM / 10;
    board.outline = Some(Contour::rectangle(at(100, 100), at(140, 120)));
    let hole = Hole {
        at: at(120, 110),
        drill: Size {
            width: 4 * MM,
            height: 4 * MM,
        },
        ..Hole::default()
    };
    board.holes.insert(Id::from_u128(9), hole);
    for (number, at, turn, side) in [
        (1, at(110, 105), 90_000, Side::Top),
        (2, at(130, 115), 0, Side::Bottom),
    ] {
        let part = Part {
            symbol: None,
            footprint: Some("R".into()),
            reference: format!("R{number}"),
            at,
            turn,
            side,
            caption: None,
            nets: Default::default(),
            locked: false,
        };
        board.parts.insert(Id::from_u128(number), part);
    }
    project
}

pub fn look() -> Look {
    Look::new(&project(), &BTreeSet::new())
}
