//! Tracks that make room for others.

mod common;

use nova_core::{Command, Layer, Object, Point, Track, Via};
use nova_layout::{RouteMode, Step};

use common::*;

/// A narrow track on the front.
fn track(net: &str, from: Point, to: Point) -> Object {
    Object::Track(Track {
        from,
        to,
        width: MM / 4,
        layer: Layer::Top,
        net: Some(net.into()),
    })
}

fn via(net: &str, at: Point) -> Object {
    Object::Via(Via {
        at,
        size: MM,
        drill: MM / 2,
        net: Some(net.into()),
        ..Via::default()
    })
}

/// A board with this copper on it, where new tracks push it aside.
fn pushing(objects: Vec<Object>) -> Bench {
    let mut bench = Bench::around(objects);
    bench.editor.set_mode(RouteMode::Push);
    bench
}

/// The highest and the lowest place of the tracks of a net.
fn heights(bench: &Bench, net: &str) -> (i64, i64) {
    let tracks = bench.of(net).into_iter();
    let ends = tracks.flat_map(|track| [track.from.y, track.to.y]);
    let ends: Vec<i64> = ends.collect();
    (*ends.iter().min().unwrap(), *ends.iter().max().unwrap())
}

#[test]
fn a_track_pushes_another_one_aside() {
    let mut bench = pushing(vec![track("B", mm(3, 30), mm(57, 30))]);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    let preview = bench.editor.preview(&bench.project, mm(8, 30), 0);
    assert_eq!(preview.clash, None);
    // It is shown where it goes, and not where it was.
    assert_eq!(preview.gone, [id(100)].into());
    assert!(!preview.instead.is_empty());
    assert_eq!(bench.click(mm(8, 30)), Ok(None));
    let step = bench.editor.finish(&bench.project);
    assert_eq!(bench.done(step), Some("Route A".into()));
    bench.check();
    assert!(is_led(&bench, "A", mm(8, 10), mm(8, 30)));
    assert!(is_led(&bench, "B", mm(3, 30), mm(57, 30)));
    // It goes around the end at the least distance, and only there.
    let away = MM / 4 + MM / 5;
    assert_eq!(heights(&bench, "B"), (30 * MM, 30 * MM + away));
    let tracks = bench.of("B");
    assert!(tracks.iter().all(|track| is_neat(track)), "{tracks:?}");
    assert_eq!(tracks.len(), 5, "{tracks:?}");
    let straight = tracks
        .iter()
        .filter(|track| track.from.y == 30 * MM && track.to.y == 30 * MM);
    assert!(length(&straight.copied().collect::<Vec<_>>()) > 52.0);
}

#[test]
fn what_is_pushed_pushes_on() {
    let lines = (0..4).map(|line| {
        let y = 30 * MM + line * MM / 2;
        let net = ["B", "C", "D", "E"][line as usize];
        track(net, Point { x: 3 * MM, y }, Point { x: 57 * MM, y })
    });
    let mut bench = pushing(lines.collect());
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    assert_eq!(bench.click(mm(8, 30)), Ok(None));
    let step = bench.editor.finish(&bench.project);
    bench.done(step);
    bench.check();
    for (line, net) in ["B", "C", "D", "E"].into_iter().enumerate() {
        let y = 30 * MM + line as i64 * MM / 2;
        assert!(is_led(
            &bench,
            net,
            Point { x: 3 * MM, y },
            Point { x: 57 * MM, y }
        ));
        // Each one goes only as far as it has to.
        let (_, lowest) = heights(&bench, net);
        assert_eq!(
            lowest,
            30 * MM + (line as i64 + 1) * (MM / 4 + MM / 5),
            "{net}"
        );
    }
}

#[test]
fn a_via_is_pushed_with_its_tracks() {
    let mut bench = pushing(vec![
        via("B", mm(20, 30)),
        track("B", mm(20, 30), mm(40, 30)),
        Object::Track(Track {
            from: mm(20, 30),
            to: mm(20, 5),
            width: MM / 4,
            layer: Layer::Bottom,
            net: Some("B".into()),
        }),
    ]);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(8, 25)).unwrap();
    assert_eq!(bench.click(mm(20, 30)), Ok(None));
    let step = bench.editor.finish(&bench.project);
    bench.done(step);
    bench.check();
    assert!(is_led(&bench, "A", mm(8, 10), mm(20, 30)));
    assert!(is_led(&bench, "B", mm(40, 30), mm(20, 5)));
    let vias: Vec<&Via> = bench.project.board.vias.values().collect();
    assert_eq!(vias.len(), 1);
    assert_ne!(vias[0].at, mm(20, 30));
    assert_eq!(vias[0].size, MM);
}

#[test]
fn a_track_goes_around_what_has_no_room() {
    // Behind the track is a row of vias that cannot go anywhere: the edge is
    // next to it.
    let mut bench = pushing(vec![
        track("B", mm(12, 38), mm(30, 38)),
        track("C", mm(12, 39), mm(30, 39)),
    ]);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(8, 37)).unwrap();
    // Between the two tracks there is no room, and none below them.
    let low = Point {
        x: 20 * MM,
        y: 38 * MM + MM / 2,
    };
    bench.click(low).unwrap();
    let step = bench.editor.finish(&bench.project);
    bench.done(step);
    bench.check();
    assert!(is_led(&bench, "B", mm(12, 38), mm(30, 38)));
    assert!(is_led(&bench, "C", mm(12, 39), mm(30, 39)));
}

#[test]
fn parts_are_not_pushed() {
    let mut bench = pushing(Vec::new());
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    // The other pads of the part are in the way.
    bench.click(mm(20, 12)).unwrap();
    let step = bench.editor.finish(&bench.project).unwrap();
    let is_own = |command: &Command| matches!(command, Command::Add(_, Object::Track(_)));
    assert!(step.commands.iter().all(is_own), "{step:?}");
    bench.take(step);
    bench.check();
}

#[test]
fn what_was_pushed_comes_back() {
    let mut bench = pushing(vec![track("B", mm(3, 30), mm(57, 30))]);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(8, 32)).unwrap();
    // It is pushed on from where it is now.
    let preview = bench.editor.preview(&bench.project, mm(8, 34), 0);
    assert_eq!((preview.clash, preview.gone.len()), (None, 1));
    assert!(bench.editor.step_back());
    let preview = bench.editor.preview(&bench.project, mm(8, 25), 0);
    assert!(preview.gone.is_empty() && preview.instead.is_empty());
    bench.click(mm(8, 25)).unwrap();
    let step = bench.editor.finish(&bench.project).unwrap();
    assert_eq!(step.commands.len(), 1);
}

#[test]
fn a_via_of_a_route_makes_room_too() {
    let mut bench = pushing(vec![track("B", mm(3, 30), mm(57, 30))]);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    let below = Point {
        x: 8 * MM,
        y: 29 * MM + MM / 2,
    };
    (bench
        .editor
        .go_to_layer(&bench.project, below, 0, Layer::Bottom))
    .unwrap();
    bench.click(mm(20, 35)).unwrap();
    let step = bench.editor.finish(&bench.project);
    bench.done(step);
    bench.check();
    assert!(is_led(&bench, "B", mm(3, 30), mm(57, 30)));
}

#[test]
fn where_tracks_meet_they_stay_together() {
    // Another track of the net comes to the middle of the one that is pushed.
    let mut bench = pushing(vec![
        track("B", mm(3, 30), mm(57, 30)),
        track("B", mm(12, 30), mm(12, 39)),
    ]);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(8, 30)).unwrap();
    let step = bench.editor.finish(&bench.project);
    bench.done(step);
    bench.check();
    let ends = [mm(3, 30), mm(57, 30), mm(12, 39)];
    let metal = &bench.editor.scene().metal;
    let is_joined = |at: Point| {
        let near = metal.copper_near(&nova_layout::Blob::dot(at, 0).area(), 0);
        near.into_iter()
            .any(|number| metal.copper[number].blob.distance(at) <= 0.0)
    };
    assert!(ends.into_iter().all(is_joined));
    assert!(is_joined(mm(12, 30)));
}

#[test]
fn nothing_that_was_pushed_is_too_near_or_apart() {
    let mut seed = 5;
    let (mut accepted, mut pushed) = (0, 0);
    for _ in 0..40 {
        let mut objects = Vec::new();
        let mut ends = Vec::new();
        for line in 0..6 {
            let net = ["D", "E", "F", "G", "H", "I"][line as usize];
            let x = 16 * MM + line * 3 * MM / 2 + random(&mut seed, 5) * MM / 10;
            let (from, to) = (Point { x, y: 3 * MM }, Point { x, y: 37 * MM });
            let middle = Point {
                x,
                y: 8 * MM + random(&mut seed, 24) * MM,
            };
            match random(&mut seed, 2) {
                0 => objects.push(track(net, from, to)),
                _ => objects.extend([
                    track(net, from, middle),
                    via(net, middle),
                    track(net, middle, to),
                ]),
            }
            ends.push((net, from, to));
        }
        let mut bench = pushing(objects);
        for _ in 0..3 {
            bench.route();
            let start = [mm(8, 10), mm(12, 10), mm(10, 14)][random(&mut seed, 3) as usize];
            bench.click(start).unwrap();
            for _ in 0..3 {
                let at = Point {
                    x: 5 * MM + random(&mut seed, 25) * MM,
                    y: 4 * MM + random(&mut seed, 30) * MM,
                };
                accepted += usize::from(bench.click(at).is_ok());
                if !bench.editor.is_routing() {
                    break;
                }
            }
            if let Some(step) = bench.editor.finish(&bench.project) {
                let is_other = |command: &Command| !matches!(command, Command::Add(..));
                pushed += usize::from(step.commands.iter().any(is_other));
                bench.take(step);
            }
            bench.check();
            for (net, from, to) in &ends {
                assert!(
                    is_led(&bench, net, *from, *to),
                    "{net}: {:?}",
                    bench.of(net)
                );
            }
        }
    }
    assert!(accepted > 200 && pushed > 60, "{accepted} and {pushed}");
}

/// Takes a step that is not the last thing done.
#[test]
fn a_push_is_one_step() {
    let mut bench = pushing(vec![track("B", mm(3, 30), mm(57, 30))]);
    bench.route();
    bench.click(mm(8, 10)).unwrap();
    bench.click(mm(8, 30)).unwrap();
    let step: Step = bench.editor.finish(&bench.project).unwrap();
    let replaced = step.commands.iter();
    let replaced = replaced.filter(|command| matches!(command, Command::Replace(..)));
    assert_eq!(replaced.count(), 1);
}
