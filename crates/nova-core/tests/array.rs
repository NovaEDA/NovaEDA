//! Things that are repeated.

use nova_core::{Array, Point, Shift};

const HERE: Point = Point { x: 1000, y: 0 };

fn places(array: Array, at: Point) -> Vec<(i64, i64, u32)> {
    let shifts = array.shifts(at);
    let places = shifts.map(|shift| (shift.point(at), shift.turn()));
    places.map(|(at, turn)| (at.x, at.y, turn)).collect()
}

fn circle(count: usize, step: Option<u32>, turns: bool) -> Array {
    Array::Circle {
        center: Point::default(),
        count,
        step,
        turns,
    }
}

#[test]
fn a_grid_is_filled_row_by_row() {
    let array = Array::Grid {
        columns: 2,
        rows: 2,
        pitch: Point { x: 10, y: -5 },
    };
    let expected = [(1000, 0, 0), (1010, 0, 0), (1000, -5, 0), (1010, -5, 0)];
    assert_eq!(places(array, HERE), expected);
    assert_eq!(array.count(), 4);
}

#[test]
fn a_circle_goes_counter_clockwise() {
    let around = [(1000, 0), (0, -1000), (-1000, 0), (0, 1000)];
    let turned: Vec<_> = (around.iter().zip([0, 90_000, 180_000, 270_000]))
        .map(|((x, y), turn)| (*x, *y, turn))
        .collect();
    assert_eq!(places(circle(4, None, true), HERE), turned);
    let moved = around.map(|(x, y)| (x, y, 0));
    assert_eq!(places(circle(4, None, false), HERE), moved);
    let quarter = places(circle(2, Some(90_000), true), HERE);
    assert_eq!(quarter, turned[..2]);
    // The other way round, and over more than one turn.
    let back = places(circle(6, Some(270_000), false), HERE);
    assert_eq!(back[1], (0, 1000, 0));
    assert_eq!(back[5], back[1]);
}

#[test]
fn angles_that_do_not_come_out_even_do_not_add_up() {
    let shifts: Vec<Shift> = circle(7, None, true).shifts(HERE).collect();
    let turns: Vec<u32> = shifts.iter().map(|shift| shift.turn()).collect();
    assert_eq!(
        turns,
        [0, 51_429, 102_857, 154_286, 205_714, 257_143, 308_571]
    );
}

#[test]
fn nothing_and_extreme_places_do_no_harm() {
    let far = Point {
        x: i64::MAX,
        y: i64::MIN,
    };
    let grid = |columns, rows| Array::Grid {
        columns,
        rows,
        pitch: far,
    };
    assert_eq!(grid(0, 5).shifts(far).count(), 0);
    assert_eq!(grid(3, 0).shifts(far).count(), 0);
    assert_eq!(grid(usize::MAX, 2).count(), usize::MAX);
    assert_eq!(circle(0, None, true).shifts(far).count(), 0);
    assert_eq!(places(grid(3, 3), far).len(), 9);
    assert_eq!(places(circle(5, Some(u32::MAX), false), far).len(), 5);
    let last = grid(usize::MAX, 1).shifts(HERE).nth(1);
    assert_eq!(last, Some(Shift::Move(Point { x: far.x, y: 0 })));
}
