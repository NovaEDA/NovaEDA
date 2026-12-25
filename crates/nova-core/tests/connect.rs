//! Finding what is joined, against the plain way of trying every pair.

use nova_core::reference::{FreeReferences, next_reference};
use nova_core::{Groups, Id, Point, PointIndex, Wire};

/// Numbers that look random and are the same in every run.
fn numbers(mut seed: u64) -> impl FnMut(i64) -> i64 {
    move |below| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((seed >> 33) % below as u64) as i64
    }
}

#[test]
fn finds_the_points_on_a_wire_like_trying_all_of_them() {
    let mut next = numbers(1);
    let mut point = || Point {
        x: next(12) - 6,
        y: next(12) - 6,
    };
    let points: Vec<Point> = (0..200).map(|_| point()).collect();
    let index = PointIndex::new(points.iter().copied().enumerate().map(|(i, at)| (at, i)));
    for _ in 0..500 {
        // Level, upright, slanted and without a length.
        let (from, mut to) = (point(), point());
        if to.x % 2 == 0 {
            to.x = from.x;
        } else if to.y % 2 == 0 {
            to.y = from.y;
        }
        let wire = Wire {
            sheet: Id::nil(),
            from,
            to,
        };
        let mut found: Vec<usize> = index
            .on(&wire)
            .map(|(at, i)| {
                assert_eq!(points[i], at);
                i
            })
            .collect();
        found.sort_unstable();
        let wanted: Vec<usize> = (0..points.len())
            .filter(|&i| wire.contains(points[i]))
            .collect();
        assert_eq!(found, wanted, "{wire:?}");
    }
}

#[test]
fn groups_hold_what_was_joined_directly_or_not() {
    let mut groups = Groups::new(6);
    groups.join(0, 1);
    groups.join(4, 3);
    groups.join(1, 4);
    let together = |groups: &mut Groups, a, b| groups.of(a) == groups.of(b);
    assert!(together(&mut groups, 0, 3));
    assert!(!together(&mut groups, 0, 2));
    assert!(!together(&mut groups, 5, 2));
}

#[test]
fn what_touches_is_joined_like_trying_all_pairs() {
    let mut next = numbers(2);
    for _ in 0..50 {
        let mut point = || Point {
            x: next(15),
            y: next(15),
        };
        let mut wires: Vec<Wire> = Vec::new();
        for number in 0..20 {
            let from = point();
            let mut to = point();
            match number % 3 {
                0 => to.x = from.x,
                1 => to.y = from.y,
                _ => {}
            }
            wires.push(Wire {
                sheet: Id::nil(),
                from,
                to,
            });
        }
        let points: Vec<Point> = (0..20).map(|_| point()).collect();

        let mut groups = Groups::new(40);
        let numbered: Vec<(usize, Wire)> = wires.iter().copied().enumerate().collect();
        groups.join_touching(&numbered, points.iter().copied().zip(20..));

        // A point is a wire without a length.
        let all: Vec<Wire> = (wires.iter().copied())
            .chain(points.iter().map(|&at| Wire {
                sheet: Id::nil(),
                from: at,
                to: at,
            }))
            .collect();
        let mut wanted = Groups::new(40);
        for (a, wire) in all.iter().enumerate() {
            for (b, other) in all.iter().enumerate() {
                if wire.contains(other.from) || wire.contains(other.to) {
                    wanted.join(a, b);
                }
            }
        }
        for a in 0..40 {
            for b in 0..40 {
                let is_joined = groups.of(a) == groups.of(b);
                assert_eq!(is_joined, wanted.of(a) == wanted.of(b), "{a} {b}");
            }
        }
    }
}

#[test]
fn free_references_are_those_that_searching_gives() {
    let mut used: Vec<String> = ["R1", "R2", "R4", "R007", "C1", "R?", "RV1", "R0", "X"]
        .map(String::from)
        .to_vec();
    let mut free = FreeReferences::new(used.iter().map(String::as_str));
    for prefix in ["R", "C", "R", "D", "R", "R", "RV", "X", "R"] {
        let wanted = next_reference(prefix, used.iter().map(String::as_str));
        assert_eq!(free.take(prefix), wanted);
        used.push(wanted);
    }
    assert!(free.add("D2"));
    assert!(!free.add("D2"));
    assert_eq!(free.take("D"), "D3");
}

#[test]
fn a_prefix_that_ends_in_a_digit_gives_no_reference_twice() {
    let mut free = FreeReferences::new(["U31", "?"]);
    assert_eq!(free.take("U3"), "U32");
    assert_eq!(free.take("U3"), "U33");
    assert_eq!(free.take(""), "1");
    assert_eq!(free.take(""), "2");
}
