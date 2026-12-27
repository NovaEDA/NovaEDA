//! Pads that are led out to vias.

mod common;

use std::collections::BTreeSet;

use nova_core::{
    Contour, Footprint, Land, LandShape, Layer, Object, Part, Point, Project, Size, Sizes, Zone,
};
use nova_layout::{BoardItem, FanOut, Fanned, Fault, Rule, drc};

use common::*;

/// Leads the pads of some parts out.
fn fan(bench: &mut Bench, parts: &[u128], which: FanOut) -> Fanned {
    let items = parts.iter().map(|part| BoardItem::Object(id(*part)));
    bench.editor.select(items);
    let fanned = bench.editor.fan_out(&bench.project, which);
    bench.done(fanned.step.clone());
    fanned
}

fn pad(number: String, at: Point, width: i64, height: i64) -> Land {
    Land {
        number,
        at,
        size: Size { width, height },
        ..Land::default()
    }
}

/// Two parts with the same pads, each of which has a net of its own.
fn twins(lands: Vec<Land>, clearance: i64, via: i64) -> Bench {
    let mut project = Project::default();
    let nets = lands.iter().map(|land| {
        let net = format!("N{}", land.number);
        (land.number.clone(), net)
    });
    let nets = nets.collect();
    project.libraries.footprints.push(Footprint {
        name: "MANY".into(),
        lands,
        ..Footprint::default()
    });
    let board = &mut project.board;
    board.outline = Some(Contour::rectangle(mm(0, 0), mm(60, 40)));
    for (number, x) in [(1, 15), (2, 45)] {
        let part = Part {
            footprint: Some("MANY".into()),
            reference: format!("U{number}"),
            at: mm(x, 20),
            nets: Clone::clone(&nets),
            ..Part::default()
        };
        board.parts.insert(id(number), part);
    }
    board.rules.defaults = Sizes {
        clearance,
        width: 150_000,
        via,
        drill: via / 2,
        ..Sizes::default()
    };
    Bench::of_project(project)
}

/// What is wrong with the board, but that it is not finished.
fn faults(bench: &Bench) -> Vec<Fault> {
    let mut faults = drc(&bench.project);
    let is_open = |rule| matches!(rule, Rule::Open | Rule::LooseVia | Rule::Schematic);
    faults.retain(|fault| !is_open(fault.rule));
    faults
}

#[test]
fn each_pad_gets_a_via_beside_it() {
    let mut bench = Bench::new();
    let fanned = fan(&mut bench, &[1, 2], FanOut::Open);
    assert!(fanned.left.is_empty());
    assert_eq!(fanned.step.unwrap().name, "Lead 4 pads out to vias");
    // The pads that go through the board need none.
    assert_eq!(bench.project.board.vias.len(), 4);
    assert!(bench.tracks().iter().all(|track| is_neat(track)));
    assert!(bench.project.board.vias.values().all(|via| {
        let pads = [mm(8, 10), mm(12, 10), mm(28, 20), mm(32, 20)];
        let away = |pad: &Point| (via.at.x - pad.x).abs().max((via.at.y - pad.y).abs());
        let nearest = pads.iter().map(away).min();
        nearest.is_some_and(|away| (MM..=3 * MM / 2).contains(&away))
    }));
    bench.check();
    // Then there is nothing more to do.
    let fanned = fan(&mut bench, &[1, 2], FanOut::Open);
    assert_eq!((fanned.step, fanned.left), (None, vec![]));
}

#[test]
fn only_pads_of_nets_with_a_zone_can_be_led_out() {
    let zone = Object::Zone(Zone {
        net: Some("B".into()),
        layers: BTreeSet::from([Layer::Bottom]),
        contour: Contour::rectangle(mm(1, 1), mm(59, 39)),
        clearance: MM / 5,
        width: MM / 5,
        ..Zone::default()
    });
    let mut bench = Bench::around(vec![zone]);
    let fanned = fan(&mut bench, &[1], FanOut::ToZones);
    assert_eq!(fanned.step.unwrap().name, "Lead R1 out to vias");
    fan(&mut bench, &[2], FanOut::ToZones);
    let vias = bench.project.board.vias.values();
    let nets: Vec<Option<&str>> = vias.map(|via| via.net.as_deref()).collect();
    assert_eq!(nets, [Some("B"); 2]);
    assert_eq!((bench.open("A"), bench.open("B")), (1, 0));
    bench.check();
}

#[test]
fn vias_of_a_ball_grid_are_between_the_balls() {
    let pitch = 800_000;
    let balls = (0..10).flat_map(|row| {
        (0..10).map(move |column| {
            let at = Point {
                x: column * pitch - 9 * pitch / 2,
                y: row * pitch - 9 * pitch / 2,
            };
            Land {
                shape: LandShape::Oval,
                ..pad(format!("{row}{column}"), at, 350_000, 350_000)
            }
        })
    });
    let mut bench = twins(balls.collect(), 150_000, 450_000);
    let fanned = fan(&mut bench, &[1], FanOut::Open);
    assert_eq!(fanned.left, Vec::<String>::new());
    let board = &bench.project.board;
    assert_eq!(board.vias.len(), 100);
    for via in board.vias.values() {
        // Each is in the middle between four, but those around all of them.
        let (x, y) = (via.at.x - 15 * MM, via.at.y - 20 * MM);
        let is_outside = x.abs().max(y.abs()) > 9 * pitch / 2;
        let is_between = (x % pitch, y % pitch) == (0, 0) && x != 0 && y != 0;
        assert!(is_outside || is_between, "{:?}", via.at);
    }
    assert_eq!(faults(&bench), []);
}

#[test]
fn narrow_pads_in_a_row_are_led_out_to_both_sides() {
    let mut pads = Vec::new();
    for number in 0..48_i64 {
        let along = (number % 12) * 500_000 - 5_500_000 / 2;
        let far = 4_200_000;
        let ((x, y), (width, height)) = match number / 12 {
            0 => ((-far, along), (1_500_000, 300_000)),
            1 => ((along, far), (300_000, 1_500_000)),
            2 => ((far, -along), (1_500_000, 300_000)),
            _ => ((-along, -far), (300_000, 1_500_000)),
        };
        pads.push(pad(number.to_string(), Point { x, y }, width, height));
    }
    let mut bench = twins(pads, 150_000, 600_000);
    let fanned = fan(&mut bench, &[1, 2], FanOut::Open);
    assert_eq!(fanned.left, Vec::<String>::new());
    assert_eq!(bench.project.board.vias.len(), 96);
    assert_eq!(faults(&bench), []);
}

#[test]
fn pads_without_room_are_named() {
    // Walls around the pad on the left of R1, and all over the back.
    let mut walls = vec![
        wall(mm(4, 8), mm(9, 8)),
        wall(mm(4, 12), mm(9, 12)),
        wall(mm(6, 8), mm(6, 12)),
    ];
    for y in 1..20 {
        let Object::Track(track) = wall(mm(3, 2 * y), mm(11, 2 * y)) else {
            unreachable!();
        };
        walls.push(Object::Track(nova_core::Track {
            layer: Layer::Bottom,
            net: Some("X".into()),
            ..track
        }));
    }
    let mut bench = Bench::around(walls);
    let fanned = fan(&mut bench, &[1], FanOut::Open);
    assert_eq!(fanned.left, ["R1.1 (A)"]);
    assert_eq!(bench.project.board.vias.len(), 1);
    assert_eq!(fan(&mut bench, &[], FanOut::Open).step, None);
}
