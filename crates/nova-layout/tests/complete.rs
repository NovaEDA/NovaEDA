//! Tracks that are led to their end by themselves.

mod common;

use std::collections::BTreeSet;

use nova_core::{Command, Contour, Layer, Object, Point, Zone};
use nova_layout::{BoardTool, RouteMode, drc};

use common::*;

/// Begins a track on a pad and completes it.
fn complete(bench: &mut Bench, from: Point) -> Result<Option<String>, String> {
    bench.route();
    bench.click(from)?;
    let step = bench.editor.complete(&bench.project, from, 0)?;
    Ok(bench.done(step))
}

/// A zone of a net all over the back.
fn plane(net: &str) -> Object {
    Object::Zone(Zone {
        net: Some(net.into()),
        layers: BTreeSet::from([Layer::Bottom]),
        contour: Contour::rectangle(mm(1, 1), mm(59, 39)),
        clearance: MM / 5,
        width: MM / 5,
        ..Zone::default()
    })
}

#[test]
fn a_track_is_led_to_the_next_pad() {
    let mut bench = Bench::around(vec![wall(mm(20, 12), mm(20, 18))]);
    let done = complete(&mut bench, mm(8, 10));
    assert_eq!(done, Ok(Some("Route A".into())));
    assert_eq!(bench.open("A"), 0);
    assert!(bench.of("A").iter().all(|track| is_neat(track)));
    assert!(bench.project.board.vias.is_empty());
    assert!(is_led(&bench, "A", mm(8, 10), mm(28, 20)));
    bench.check();
    // Another one can be begun at once.
    assert_eq!(*bench.editor.tool(), BoardTool::Route(None));
}

#[test]
fn it_goes_on_from_where_the_track_is() {
    let mut bench = Bench::new();
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(8, 30)).unwrap();
    let step = bench.editor.complete(&bench.project, mm(50, 5), 0).unwrap();
    assert_eq!(bench.done(step), Some("Route A".into()));
    let is_there = |at: Point| {
        let mut tracks = bench.tracks().into_iter();
        tracks.any(|track| track.from == at || track.to == at)
    };
    assert!(is_there(mm(8, 30)) && !is_there(mm(50, 5)));
    assert_eq!(bench.open("A"), 0);
}

#[test]
fn it_goes_through_the_board_where_it_has_to() {
    let mut bench = Bench::around(vec![fence(Layer::Top)]);
    assert!(complete(&mut bench, mm(8, 10)).unwrap().is_some());
    assert_eq!(bench.open("A"), 0);
    let vias = bench.project.board.vias.values();
    let vias: Vec<Point> = vias.map(|via| via.at).collect();
    assert_eq!(vias.len(), 2);
    // They are beside the pads, and not on them.
    for pad in [mm(8, 10), mm(28, 20)] {
        let nearest = vias.iter().map(|via| {
            let away = (via.x - pad.x).abs().max((via.y - pad.y).abs());
            away as f64 / MM as f64
        });
        let nearest = nearest.fold(f64::INFINITY, f64::min);
        assert!((1.0..3.0).contains(&nearest), "{nearest}");
    }
    let mut layers = bench.of("A").into_iter().map(|track| track.layer);
    assert!(layers.any(|layer| layer == Layer::Bottom));
    bench.check();

    // Pads that go through the board lead to the other side themselves.
    assert!(complete(&mut bench, mm(10, 14)).unwrap().is_some());
    assert_eq!(bench.open("C"), 0);
    assert_eq!(bench.project.board.vias.len(), 2);
    bench.check();
}

#[test]
fn a_zone_on_the_other_side_is_reached_with_one_via() {
    let mut bench = Bench::around(vec![plane("A")]);
    assert_eq!(bench.open("A"), 1);
    assert!(complete(&mut bench, mm(8, 10)).unwrap().is_some());
    assert_eq!(bench.project.board.vias.len(), 1);
    assert!(length(&bench.of("A")) < 2.5);
    // Then there is the other pad.
    assert!(complete(&mut bench, mm(28, 20)).unwrap().is_some());
    assert_eq!(bench.project.board.vias.len(), 2);
    assert_eq!(bench.open("A"), 0);
    bench.check();
}

#[test]
fn it_says_why_there_is_no_way() {
    let mut bench = Bench::around(vec![fence(Layer::Top), fence(Layer::Bottom)]);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(12, 25)).unwrap();
    let tool = bench.editor.tool().clone();
    let done = bench.editor.complete(&bench.project, mm(8, 10), 0);
    assert_eq!(done, Err("There is no way to R2.1 (A)".into()));
    // What was drawn is still in hand.
    assert_eq!(*bench.editor.tool(), tool);
    assert_eq!(bench.editor.layer(), Layer::Top);

    let mut bench = Bench::new();
    let done = bench.editor.complete(&bench.project, mm(50, 30), 0);
    assert_eq!(done, Err("There is no net here".into()));
    assert!(complete(&mut bench, mm(8, 10)).unwrap().is_some());
    let done = complete(&mut bench, mm(8, 10));
    assert_eq!(done, Err("All of A is connected".into()));
}

#[test]
fn it_begins_at_the_pointer_if_nothing_is_begun() {
    let mut bench = Bench::new();
    let step = bench.editor.complete(&bench.project, mm(12, 10), 0);
    assert_eq!(bench.done(step.unwrap()), Some("Route B".into()));
    assert_eq!(bench.open("B"), 0);
    assert_eq!(*bench.editor.tool(), BoardTool::Select);
}

#[test]
fn tracks_are_pushed_aside_if_that_is_the_only_way() {
    let mut bench = Bench::around(vec![fence(Layer::Top), fence(Layer::Bottom)]);
    assert!(complete(&mut bench, mm(8, 10)).is_err());
    bench.editor.cancel();
    bench.editor.set_mode(RouteMode::Push);
    let before = bench.open("B");
    assert!(complete(&mut bench, mm(8, 10)).unwrap().is_some());
    assert_eq!((bench.open("A"), bench.open("B")), (0, before));
    bench.check();
}

#[test]
fn on_any_board_it_stays_away_from_others() {
    let mut seed = 11;
    let mut led = 0;
    for round in 0..60 {
        let mut objects = Vec::new();
        for _ in 0..14 {
            let from = mm(14 + random(&mut seed, 42), 1 + random(&mut seed, 38));
            let layer = [Layer::Top, Layer::Bottom][random(&mut seed, 2) as usize];
            let (x, y) = [(0, 9), (9, 0), (6, 6)][random(&mut seed, 3) as usize];
            let to = Point {
                x: (from.x + x * MM).min(59 * MM),
                y: (from.y + y * MM).min(39 * MM),
            };
            let Object::Track(track) = wall(from, to) else {
                unreachable!();
            };
            let net = Some(format!("N{}", objects.len()));
            objects.push(Object::Track(nova_core::Track {
                layer,
                net,
                ..track
            }));
        }
        let mut bench = Bench::around(objects);
        let faults = |bench: &Bench| {
            let faults = drc(&bench.project).into_iter();
            let faults = faults.filter(|fault| fault.rule == nova_layout::Rule::Clearance);
            faults.count()
        };
        let before = faults(&bench);
        for (net, from) in [("A", mm(8, 10)), ("B", mm(12, 10)), ("C", mm(10, 14))] {
            if complete(&mut bench, from).is_ok() {
                assert_eq!(bench.open(net), 0, "{net} of {round}");
                led += 1;
            }
        }
        assert_eq!(faults(&bench), before, "{round}");
    }
    assert!(led > 150, "only {led} of 180");
}

#[test]
fn it_is_one_step_that_can_be_undone() {
    let mut bench = Bench::around(vec![fence(Layer::Top)]);
    let step = bench.editor.complete(&bench.project, mm(8, 10), 0);
    let step = step.unwrap().unwrap();
    let adds = |command: &Command| matches!(command, Command::Add(..));
    assert!(step.commands.iter().all(adds));
}
