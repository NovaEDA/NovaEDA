//! Lining things up and spreading them evenly.

use nova_core::{Area, Arrangement, Point, arrange};

/// A rectangle by where it begins and how large it is.
fn area(x: i64, y: i64, width: i64, height: i64) -> Area {
    Area {
        from: Point { x, y },
        to: Point {
            x: x + width,
            y: y + height,
        },
    }
}

/// Where the things are after they were arranged, by their corners.
fn arranged(areas: &[Area], how: Arrangement) -> Vec<(i64, i64)> {
    let moves = arrange(areas, how);
    assert_eq!(moves.len(), areas.len());
    let moved = areas.iter().zip(moves);
    moved
        .map(|(area, by)| (area.from.x + by.x, area.from.y + by.y))
        .collect()
}

#[test]
fn things_are_lined_up_at_each_end_and_in_the_middle() {
    let areas = [area(0, 0, 10, 10), area(5, 20, 20, 40), area(-4, 70, 4, 6)];
    for (how, expected) in [
        (Arrangement::Left, [(-4, 0), (-4, 20), (-4, 70)]),
        (Arrangement::Right, [(15, 0), (5, 20), (21, 70)]),
        (Arrangement::Center, [(5, 0), (0, 20), (8, 70)]),
        (Arrangement::Top, [(0, 0), (5, 0), (-4, 0)]),
        (Arrangement::Bottom, [(0, 66), (5, 36), (-4, 70)]),
        (Arrangement::Middle, [(0, 33), (5, 18), (-4, 35)]),
    ] {
        assert_eq!(arranged(&areas, how), expected, "{how:?}");
    }
}

#[test]
fn the_gaps_between_things_become_the_same() {
    // The order in which they are given does not matter.
    let areas = [
        area(100, 0, 10, 10),
        area(0, 5, 20, 10),
        area(30, 9, 30, 10),
    ];
    let spread = arranged(&areas, Arrangement::Across);
    assert_eq!(spread, [(100, 0), (0, 5), (45, 9)]);
    let areas = [
        area(0, 0, 1, 10),
        area(0, 11, 1, 10),
        area(0, 22, 1, 10),
        area(0, 90, 1, 10),
    ];
    let spread = arranged(&areas, Arrangement::Down);
    assert_eq!(spread, [(0, 0), (0, 30), (0, 60), (0, 90)]);
}

#[test]
fn too_few_things_stay_where_they_are() {
    let areas = [area(0, 0, 10, 10), area(50, 20, 20, 40)];
    assert_eq!(arranged(&areas, Arrangement::Across), [(0, 0), (50, 20)]);
    assert_eq!(arranged(&areas[1..], Arrangement::Left), [(50, 20)]);
    assert!(arrange(&[], Arrangement::Down).is_empty());
}

#[test]
fn things_at_the_ends_of_all_places_do_no_harm() {
    let end = |at| Area {
        from: Point { x: at, y: at },
        to: Point { x: at, y: at },
    };
    let areas = [end(i64::MIN), end(0), end(i64::MAX)];
    for how in Arrangement::ALL {
        assert_eq!(arrange(&areas, how).len(), 3);
    }
}
