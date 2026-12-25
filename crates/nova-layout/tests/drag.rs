//! Tracks and vias that are dragged keep what is connected to them.

mod common;

use nova_core::{Object, Point, Track, Via};
use nova_layout::{Blob, BoardItem, RouteMode};

use common::*;

/// A board with this copper, numbered from 100 on, and one of it selected.
fn holding(objects: Vec<Object>, number: u128) -> Bench {
    let mut bench = Bench::around(objects);
    bench.editor.select([BoardItem::Object(id(number))]);
    bench
}

/// Drags what is selected, and does what comes of it.
fn drag(bench: &mut Bench, by: Point) -> Result<Option<String>, String> {
    let shown = bench.editor.dragged(&bench.project, by);
    let step = bench.editor.drag(&bench.project, by);
    assert_eq!(shown.clash, step.as_ref().err().cloned());
    let step = step?;
    let name = bench.done(step);
    if shown.tracks.is_empty() && shown.vias.is_empty() {
        return Ok(name);
    }
    // It is where it was shown.
    let board = &bench.project.board;
    let ends = |track: &Track| {
        let mut ends = [track.from, track.to];
        ends.sort_by_key(|at| (at.x, at.y));
        ends
    };
    let is_there = |track: &Track| {
        board
            .tracks
            .values()
            .any(|other| ends(other) == ends(track))
    };
    let shown_tracks: Vec<&Track> = shown.tracks.values().flatten().collect();
    assert!(
        shown_tracks.iter().all(|track| is_there(track)),
        "{shown:?}"
    );
    for (id, via) in &shown.vias {
        assert_eq!(&board.vias[id], via);
    }
    Ok(name)
}

/// The ends of the tracks of a net, each from left to right and from top to
/// bottom.
fn ends(bench: &Bench, net: &str) -> Vec<(Point, Point)> {
    let tracks = bench.of(net).into_iter().map(|track| {
        let key = |at: &Point| (at.x, at.y);
        let mut ends = [track.from, track.to];
        ends.sort_by_key(key);
        (ends[0], ends[1])
    });
    let mut ends: Vec<_> = tracks.collect();
    ends.sort_by_key(|(from, to)| (from.x, from.y, to.x, to.y));
    ends
}

#[test]
fn the_tracks_beside_a_dragged_one_keep_their_directions() {
    let mut bench = holding(
        vec![
            track("D", mm(15, 25), mm(20, 30)),
            track("D", mm(40, 30), mm(20, 30)),
            track("D", mm(40, 30), mm(45, 25)),
        ],
        101,
    );
    assert_eq!(
        drag(&mut bench, mm(0, 2)),
        Ok(Some("Move track D".to_string()))
    );
    let expected = vec![
        (mm(15, 25), mm(22, 32)),
        (mm(22, 32), mm(38, 32)),
        (mm(38, 32), mm(45, 25)),
    ];
    assert_eq!(ends(&bench, "D"), expected);
    // How far it is dragged along itself does not count.
    drag(&mut bench, mm(5, -2)).unwrap();
    assert_eq!(ends(&bench, "D")[1], (mm(20, 30), mm(40, 30)));
    assert_eq!(drag(&mut bench, mm(5, 0)), Ok(None));
}

#[test]
fn a_track_between_two_vias_gets_a_bend_at_each() {
    let objects = vec![
        via("D", mm(15, 30)),
        via("D", mm(45, 30)),
        track("D", mm(15, 30), mm(45, 30)),
    ];
    let mut bench = holding(objects, 102);
    drag(&mut bench, mm(0, -3)).unwrap();
    let expected = vec![
        (mm(15, 30), mm(18, 27)),
        (mm(18, 27), mm(42, 27)),
        (mm(42, 27), mm(45, 30)),
    ];
    assert_eq!(ends(&bench, "D"), expected);
}

#[test]
fn a_slanted_track_can_be_dragged() {
    let objects = vec![
        track("D", mm(15, 20), mm(20, 20)),
        track("D", mm(20, 20), mm(30, 30)),
        via("D", mm(30, 30)),
        via("D", mm(15, 20)),
    ];
    let mut bench = holding(objects, 101);
    drag(&mut bench, mm(4, 0)).unwrap();
    let expected = vec![
        (mm(15, 20), mm(24, 20)),
        (mm(24, 20), mm(30, 26)),
        (mm(30, 26), mm(30, 30)),
    ];
    assert_eq!(ends(&bench, "D"), expected);
}

#[test]
fn a_track_that_is_dragged_too_far_becomes_a_corner() {
    let objects = vec![
        track("D", mm(15, 25), mm(20, 30)),
        track("D", mm(20, 30), mm(24, 30)),
        track("D", mm(24, 30), mm(29, 25)),
        via("D", mm(15, 25)),
        via("D", mm(29, 25)),
    ];
    let mut bench = holding(objects, 101);
    drag(&mut bench, mm(0, 5)).unwrap();
    assert!(is_led(&bench, "D", mm(15, 25), mm(29, 25)));
    assert!(bench.of("D").iter().all(|track| is_neat(track)));
}

#[test]
fn a_track_that_ends_on_a_dragged_one_goes_along() {
    let objects = vec![
        via("D", mm(15, 30)),
        via("D", mm(45, 30)),
        track("D", mm(15, 30), mm(45, 30)),
        track("D", mm(25, 38), mm(25, 30)),
    ];
    let mut bench = holding(objects, 102);
    drag(&mut bench, mm(0, 2)).unwrap();
    let ends = ends(&bench, "D");
    assert!(ends.contains(&(mm(25, 32), mm(25, 38))), "{ends:?}");
}

#[test]
fn a_track_that_nothing_is_connected_to_moves_as_a_whole() {
    let mut bench = holding(vec![track("D", mm(15, 30), mm(25, 30))], 100);
    drag(&mut bench, mm(2, 3)).unwrap();
    assert_eq!(ends(&bench, "D"), vec![(mm(17, 33), mm(27, 33))]);
    // Without what goes along, every track does.
    let objects = vec![
        track("D", mm(15, 25), mm(20, 30)),
        track("D", mm(20, 30), mm(40, 30)),
    ];
    let mut bench = holding(objects, 101);
    bench.editor.set_trailing(false);
    drag(&mut bench, mm(0, 2)).unwrap();
    let expected = vec![(mm(15, 25), mm(20, 30)), (mm(20, 32), mm(40, 32))];
    assert_eq!(ends(&bench, "D"), expected);
}

#[test]
fn a_dragged_track_pushes_others_aside() {
    let objects = vec![
        via("D", mm(15, 25)),
        via("D", mm(45, 25)),
        track("D", mm(15, 25), mm(45, 25)),
        track("E", mm(3, 27), mm(57, 27)),
        track("F", mm(3, 28), mm(57, 28)),
    ];
    let mut bench = holding(objects, 102);
    bench.editor.set_mode(RouteMode::Push);
    drag(&mut bench, mm(0, 3)).unwrap();
    bench.check();
    assert!(is_led(&bench, "D", mm(15, 25), mm(45, 25)));
    assert!(is_led(&bench, "E", mm(3, 27), mm(57, 27)));
    assert!(is_led(&bench, "F", mm(3, 28), mm(57, 28)));
    assert!(bench.of("D").iter().any(|track| track.from.y == 28 * MM));
}

#[test]
fn a_track_that_is_free_pushes_others_aside_too() {
    let mut bench = holding(
        vec![
            track("D", mm(15, 25), mm(45, 25)),
            track("E", mm(3, 27), mm(57, 27)),
        ],
        100,
    );
    bench.editor.set_mode(RouteMode::Push);
    drag(&mut bench, mm(0, 2)).unwrap();
    bench.check();
    assert_eq!(ends(&bench, "D"), vec![(mm(15, 27), mm(45, 27))]);
    assert!(is_led(&bench, "E", mm(3, 27), mm(57, 27)));
    // The pads of `R2` stay.
    assert!(drag(&mut bench, mm(0, -7)).is_err());
}

#[test]
fn what_is_shown_of_a_drag_goes_by_what_is_set() {
    let mut bench = holding(
        vec![
            track("D", mm(15, 25), mm(45, 25)),
            track("E", mm(3, 27), mm(57, 27)),
        ],
        100,
    );
    let shown = |bench: &Bench| bench.editor.dragged(&bench.project, mm(0, 2));
    let alone = shown(&bench);
    assert_eq!(alone.tracks.len(), 1);
    assert_eq!(shown(&bench), alone);
    bench.editor.set_mode(RouteMode::Push);
    assert!(shown(&bench).has(id(101)));
    bench.editor.select([BoardItem::Object(id(101))]);
    assert_eq!(shown(&bench).tracks[&id(101)][0].from.y, 29 * MM);
}

#[test]
fn a_dragged_track_does_not_push_parts() {
    // `R2` has pads at 28, 20 and 32, 20.
    let objects = vec![
        via("D", mm(15, 17)),
        via("D", mm(45, 17)),
        track("D", mm(15, 17), mm(45, 17)),
    ];
    let mut bench = holding(objects, 102);
    bench.editor.set_mode(RouteMode::Push);
    let error = drag(&mut bench, mm(0, 3)).unwrap_err();
    assert!(error.contains("R2"), "{error}");
    // Where others do not make room it is for the user to say.
    bench.editor.set_mode(RouteMode::Around);
    assert!(drag(&mut bench, mm(0, 3)).unwrap().is_some());
}

#[test]
fn a_dragged_via_pushes_others_aside() {
    let objects = vec![
        via("D", mm(20, 25)),
        track("D", mm(20, 25), mm(15, 25)),
        track("E", mm(3, 27), mm(57, 27)),
        via("F", mm(20, 29)),
    ];
    let mut bench = holding(objects, 100);
    bench.editor.set_mode(RouteMode::Push);
    drag(&mut bench, mm(0, 3)).unwrap();
    bench.check();
    let place =
        |bench: &Bench, number: u128| -> Via { bench.project.board.vias[&id(number)].clone() };
    assert_eq!(place(&bench, 100).at, mm(20, 28));
    assert_ne!(place(&bench, 103).at, mm(20, 29));
    assert!(is_led(&bench, "D", mm(15, 25), mm(20, 28)));
    assert!(is_led(&bench, "E", mm(3, 27), mm(57, 27)));
}

#[test]
fn whatever_is_dragged_stays_connected() {
    let mut seed = 11;
    let (mut done, mut refused) = (0, 0);
    for _ in 0..60 {
        let corner = |seed: &mut u64| Point {
            x: 15 * MM + random(seed, 30) * MM,
            y: 24 * MM + random(seed, 12) * MM,
        };
        let (from, to) = (mm(14, 23), corner(&mut seed));
        let mut bench = Bench::around(vec![
            via("D", from),
            track("E", mm(3, 30), mm(57, 30)),
            track("F", mm(3, 32), mm(57, 32)),
        ]);
        bench.route();
        bench.click(from).unwrap();
        bench.editor.set_mode(RouteMode::Push);
        for at in [corner(&mut seed), to] {
            bench.click(at).ok();
        }
        let Some(end) = bench.editor.route().map(|route| route.end()) else {
            continue;
        };
        let Some(step) = bench.editor.finish(&bench.project) else {
            continue;
        };
        bench.take(step);
        for _ in 0..4 {
            let own = bench.project.board.tracks.iter();
            let own = own.filter(|(_, track)| track.net.as_deref() == Some("D"));
            let mut own: Vec<_> = own.map(|(id, track)| (*id, track.clone())).collect();
            // New ones have other numbers each time.
            own.sort_by_key(|(_, track)| [track.from, track.to].map(|at| (at.x, at.y)));
            if own.is_empty() {
                break;
            }
            let (id, held) = &own[random(&mut seed, own.len() as i64) as usize];
            // What ends on it goes along, so that only the others are looked at.
            if Blob::line(held.from, held.to, held.width).distance(end) <= 0.0 {
                continue;
            }
            bench.editor.select([BoardItem::Object(*id)]);
            let by = Point {
                x: random(&mut seed, 7) * MM - 3 * MM,
                y: random(&mut seed, 7) * MM - 3 * MM,
            };
            match drag(&mut bench, by) {
                Ok(_) => done += 1,
                Err(_) => refused += 1,
            }
            bench.check();
            // It can also meet itself on its way.
            assert_eq!(bench.open("D"), 0, "{:?}", bench.of("D"));
            let is_at_end = |track: &&Track| [track.from, track.to].contains(&end);
            assert!(bench.of("D").iter().any(is_at_end));
            assert!(is_led(&bench, "E", mm(3, 30), mm(57, 30)));
            assert!(is_led(&bench, "F", mm(3, 32), mm(57, 32)));
        }
    }
    assert!(done > 40, "{done} and {refused}");
}
