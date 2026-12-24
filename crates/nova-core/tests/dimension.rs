//! Tests for the sizes that are written on a board.

use nova_core::{Dimension, InkShape, Measure, Plane, Point, Text};

const MM: i64 = 1_000_000;

fn at(x: i64, y: i64) -> Point {
    Point {
        x: x * MM,
        y: y * MM,
    }
}

fn dimension(measure: Measure, from: Point, to: Point, away: i64) -> Dimension {
    Dimension {
        plane: Plane::Note,
        measure,
        from,
        to,
        away: away * MM,
        size: MM,
        width: MM / 10,
    }
}

fn text(dimension: &Dimension) -> Text {
    let mut texts = dimension
        .inks()
        .into_iter()
        .filter_map(|ink| match ink.shape {
            InkShape::Text(text) => Some(text),
            _ => None,
        });
    let text = texts.next().expect("it says something");
    assert!(texts.next().is_none());
    text
}

fn has_line(dimension: &Dimension, a: Point, b: Point) -> bool {
    dimension.inks().iter().any(|ink| match ink.shape {
        InkShape::Line { from, to } => (from, to) == (a, b) || (from, to) == (b, a),
        _ => false,
    })
}

#[test]
fn each_kind_measures_in_its_own_way() {
    let (from, to) = (at(1, 1), at(4, 5));
    for (measure, says) in [
        (Measure::Level, "3"),
        (Measure::Upright, "4"),
        (Measure::Direct, "5"),
        (Measure::Radius, "R5"),
        (Measure::Diameter, "\u{2300}10"),
    ] {
        assert_eq!(dimension(measure, from, to, 2).text(), says);
    }
    // More than a thousandth of a millimeter is not said.
    let mut uneven = dimension(Measure::Level, from, to, 2);
    uneven.to.x += 123_456;
    assert_eq!(uneven.text(), "3.123");
}

#[test]
fn the_line_is_beside_what_is_measured() {
    let level = dimension(Measure::Level, at(0, 0), at(10, 3), 5);
    assert!(has_line(&level, at(0, 5), at(10, 5)));
    let says = text(&level);
    assert_eq!((says.at.x, says.turn), (5 * MM, 0));
    // It stands on the line.
    assert!(says.at.y < 5 * MM && says.at.y > 3 * MM);

    let upright = dimension(Measure::Upright, at(0, 0), at(3, 10), -5);
    assert!(has_line(&upright, at(-5, 0), at(-5, 10)));
    let says = text(&upright);
    assert_eq!((says.at.y, says.turn), (5 * MM, 90_000));
    assert!(says.at.x < -5 * MM);

    // Three to four, moved by five at a right angle.
    let direct = dimension(Measure::Direct, at(0, 0), at(12, 16), 5);
    assert!(has_line(&direct, at(-4, 3), at(8, 19)));
    // It can be read, whichever end comes first.
    let turned = dimension(Measure::Direct, at(12, 16), at(0, 0), -5);
    assert!(has_line(&turned, at(-4, 3), at(8, 19)));
    assert_eq!(text(&direct).turn, text(&turned).turn);
    assert!(text(&direct).turn > 270_000);
}

#[test]
fn round_ones_go_through_the_circle_and_on() {
    let radius = dimension(Measure::Radius, at(0, 0), at(5, 0), 3);
    assert!(has_line(&radius, at(0, 0), at(8, 0)));
    let diameter = dimension(Measure::Diameter, at(0, 0), at(5, 0), 3);
    assert!(has_line(&diameter, at(-5, 0), at(8, 0)));
    assert!(text(&diameter).at.x > 5 * MM);
}

#[test]
fn a_dimension_of_nothing_is_still_drawn() {
    for measure in Measure::ALL {
        let none = dimension(measure, at(1, 1), at(1, 1), 0);
        assert!(!none.inks().is_empty());
        let huge = Point {
            x: i64::MAX,
            y: i64::MIN,
        };
        let far = dimension(
            measure,
            Point {
                x: i64::MIN,
                y: i64::MAX,
            },
            huge,
            9,
        );
        assert!(!far.inks().is_empty() && !far.text().is_empty());
    }
}

#[test]
fn turning_and_mirroring_it_keeps_what_it_says() {
    let measure = dimension(Measure::Level, at(0, 0), at(10, 3), 5);
    let turned = measure.turned(at(0, 0), 90_000);
    assert_eq!(turned.measure, Measure::Upright);
    assert_eq!(turned.text(), "10");
    // What was below is now to the right.
    assert!(has_line(&turned, at(5, 0), at(5, -10)));
    let back = (0..3).fold(turned, |turned, _| turned.turned(at(0, 0), 90_000));
    assert_eq!(back, measure);

    for kind in Measure::ALL {
        let measure = dimension(kind, at(0, 0), at(10, 3), 5);
        let flipped = measure.mirrored(0);
        assert_eq!(flipped.text(), measure.text());
        assert_eq!(flipped.mirrored(0), measure);
        // Its lines are those of the first one, mirrored.
        for ink in measure.inks() {
            if let InkShape::Line { from, to } = ink.shape {
                let [from, to] = [from, to].map(|point| Point {
                    x: -point.x,
                    ..point
                });
                assert!(has_line(&flipped, from, to), "{kind:?}: {from:?} {to:?}");
            }
        }
    }
}
