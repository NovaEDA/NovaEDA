//! The letters that are printed on a board, which are lines of a round pen.
//!
//! They are as wide as those of [`nova_core::text_width`], so that a text takes
//! the same place on the board as on the screen.

use nova_core::{Align, Area, Point, Side, Text, beside, text_width};

use crate::Blob;
use crate::draw::FULL_TURN;

/// How many steps the height of a capital letter has.
const HEIGHT: i64 = 12;

/// The most that is left free on each side of a letter, in thousandths of the
/// size of the font, and the most that is for a narrow one, in hundredths of
/// its width.
const SIDE: i64 = 100;
const NARROW_SIDE: i64 = 22;

/// The lines of the letters from `!` to `~`. A place is a letter for how many
/// steps it is to the right, and one for how many it is below the top of the
/// capital letters.
const LETTERS: [&str; 94] = [
    "AaAi AlAm",                                           // !
    "AaAd EaEd",                                           // "
    "DaBm HaFm AeIe AiIi",                                 // #
    "IcHbFaDaBbAcAeBfDgFgHhIiIkHlFmDmBlAk EaEm",           // $
    "IaAm BaCaDbDdCeBeAdAbBa GiHiIjIlHmGmFlFjGi",          // %
    "ImCeBcBbCaEaFbFcEdBgAiAkBlCmEmGkIh",                  // &
    "AaAd",                                                // '
    "DaBcAeAiBkDm",                                        // (
    "AaCcDeDiCkAm",                                        // )
    "DbDh AcGg GcAg",                                      // *
    "EcEk AgIg",                                           // +
    "BlBnAo",                                              // ,
    "AgEg",                                                // -
    "AlAm",                                                // .
    "GaAm",                                                // /
    "DaFaHbIdIjHlFmDmBlAjAdBbDa",                          // 0
    "AcCaCm AmEm",                                         // 1
    "AcBbDaFaHbIcIeHgAmIm",                                // 2
    "AbBaGaHbIcIdHfGgDg GgHhIiIkHlGmBmAl",                 // 3
    "GmGaAiIi",                                            // 4
    "HaBaAfCeFeHfIhIjHlFmCmBlAk",                          // 5
    "HbFaDaBbAdAjBlDmFmHlIjIiHgFfDfBgAi",                  // 6
    "AaIaDm",                                              // 7
    "DaFaHbIcIdHfFgDgBfAdAcBbDa DgBhAiAkBlDmFmHlIkIiHhFg", // 8
    "BlDmFmHlIjIdHbFaDaBbAdAeBgDhFhHgIe",                  // 9
    "AeAf AlAm",                                           // :
    "BeBf BlBnAo",                                         // ;
    "HcAgHk",                                              // <
    "AeIe AiIi",                                           // =
    "AcHgAk",                                              // >
    "AcBbCaEaFbGcGeFfDhDi DlDm",                           // ?
    "GiEiDhDfEeGeGhHiIhIdHbFaDaBbAdAjBlDmGm",              // @
    "AmEaIm BjHj",                                         // A
    "AaFaHbIcIdHfFgAg FgHhIiIkHlFmAmAa",                   // B
    "IcHbFaDaBbAdAjBlDmFmHlIk",                            // C
    "AaEaGbIdIjGlEmAmAa",                                  // D
    "HaAaAmHm AgFg",                                       // E
    "HaAaAm AgFg",                                         // F
    "IcHbFaDaBbAdAjBlDmFmHlIjIgFg",                        // G
    "AaAm IaIm AgIg",                                      // H
    "AaAm",                                                // I
    "GaGjFlDmCmBlAj",                                      // J
    "AaAm IaAh DeIm",                                      // K
    "AaAmHm",                                              // L
    "AmAaEiIaIm",                                          // M
    "AmAaImIa",                                            // N
    "DaFaHbIdIjHlFmDmBlAjAdBbDa",                          // O
    "AmAaFaHbIcIeHgFhAh",                                  // P
    "DaFaHbIdIjHlFmDmBlAjAdBbDa FjIm",                     // Q
    "AmAaFaHbIcIeHgFhAh EhIm",                             // R
    "IcHbFaDaBbAcAeBfDgFgHhIiIkHlFmDmBlAk",                // S
    "AaIa EaEm",                                           // T
    "AaAjBlDmFmHlIjIa",                                    // U
    "AaEmIa",                                              // V
    "AaCmEeGmIa",                                          // W
    "AaIm IaAm",                                           // X
    "AaEgIa EgEm",                                         // Y
    "AaIaAmIm",                                            // Z
    "DaAaAmDm",                                            // [
    "AaGm",                                                // \
    "AaDaDmAm",                                            // ]
    "AeDaGe",                                              // ^
    "AoIo",                                                // _
    "AaCc",                                                // `
    "HeHm HgGfEeCeBfAgAkBlCmEmGlHk",                       // a
    "AaAm AgBfDeFeGfHhHjGlFmDmBlAk",                       // b
    "GgFeCeBfAhAjBlCmFmGk",                                // c
    "HaHm HgGfEeCeBfAhAjBlCmEmGlHk",                       // d
    "AiHiHgGfFeCeBfAhAjBlCmFmGl",                          // e
    "EaDaCbCm AeEe",                                       // f
    "HeHnGpEqCqBp HgGfEeCeBfAhAjBlCmEmGlHk",               // g
    "AaAm AgBfDeFeGfHhHm",                                 // h
    "AeAm AaAb",                                           // i
    "CeCoBqAq CaCb",                                       // j
    "AaAm GeAj CiGm",                                      // k
    "AaAm",                                                // l
    "AeAm AgBfCeDeEfFgFm FgGfHeIeJfKgKm",                  // m
    "AeAm AgBfDeFeGfHhHm",                                 // n
    "CeFeGfHhHjGlFmCmBlAjAhBfCe",                          // o
    "AeAq AgBfDeFeGfHhHjGlFmDmBlAk",                       // p
    "HeHq HgGfEeCeBfAhAjBlCmEmGlHk",                       // q
    "AeAm AhBfDeEe",                                       // r
    "GfEeCeAfAgBhFiGjGkFlEmCmAl",                          // s
    "CbCkDmEm AeEe",                                       // t
    "AeAjBlCmEmGlHk HeHm",                                 // u
    "AeDmGe",                                              // v
    "AeCmEgGmIe",                                          // w
    "AeGm GeAm",                                           // x
    "AeDm GeDmCoBqAq",                                     // y
    "AeGeAmGm",                                            // z
    "EaDaCbCeBfAgBhCiClDmEm",                              // {
    "AaAq",                                                // |
    "AaBaCbCeDfEgDhCiClBmAm",                              // }
    "AhBfDfFhHhIf",                                        // ~
];

/// What there is beyond those.
const MORE: [(char, &str); 14] = [
    ('\u{b0}', "BaDaEbEdDeBeAdAbBa"),                // degree
    ('\u{b1}', "EbEi AfIf AmIm"),                    // plus or minus
    ('\u{b2}', "AbBaCaDbDcAfDf"),                    // squared
    ('\u{b5}', "AeAq AjBlCmEmGlHk HeHm"),            // micro
    ('\u{b7}', "AgAh"),                              // dot in the middle
    ('\u{d7}', "AdGj GdAj"),                         // times
    ('\u{f7}', "AgIg EcEd EjEk"),                    // divided by
    ('\u{3a9}', "AmCmCkAhAdBbDaFaHbIdIhGkGmIm"),     // Omega
    ('\u{3bc}', "AeAq AjBlCmEmGlHk HeHm"),           // mu
    ('\u{2300}', "DaFaHbIdIjHlFmDmBlAjAdBbDa AmIa"), // diameter
    ('\u{2013}', "AgIg"),                            // dashes
    ('\u{2014}', "AgIg"),
    ('\u{2126}', "AmCmCkAhAdBbDaFaHbIdIhGkGmIm"), // ohm
    ('\u{2212}', "AgIg"),                         // minus
];

/// What is printed for a letter that there is not.
const BOX: &str = "AaIaImAmAa";

fn lines_of(letter: char) -> Option<&'static str> {
    if letter.is_whitespace() {
        return Some("");
    }
    let number = u32::from(letter).wrapping_sub(u32::from('!'));
    let more = || MORE.iter().find(|(known, _)| *known == letter);
    (LETTERS.get(number as usize).copied()).or_else(|| more().map(|(_, lines)| *lines))
}

/// The letters of a text that cannot be printed, for which there is a box.
pub(crate) fn unknown_letters(text: &str) -> impl Iterator<Item = char> {
    let letters = text.chars().filter(|letter| !matches!(letter, '\n' | '\r'));
    letters.filter(|letter| lines_of(*letter).is_none())
}

/// The lines that a text is written with, each from point to point.
pub fn letters(text: &Text) -> Vec<Vec<Point>> {
    let mut found = Vec::new();
    for line in text.lines() {
        write_line(&line, &mut found);
    }
    found
}

/// Adds what a text of one line is written with.
fn write_line(text: &Text, found: &mut Vec<Vec<Point>>) {
    let font = text.line_size();
    let whole = text_width(&text.text, font);
    let mut left = match text.align {
        Align::Left => 0,
        Align::Middle => -whole / 2,
        Align::Right => -whole,
    };
    let mut buffer = [0; 4];
    for letter in text.text.chars() {
        let width = text_width(letter.encode_utf8(&mut buffer), font);
        let lines = lines_of(letter).unwrap_or(BOX).as_bytes();
        let step = |place: u8, zero: u8| i64::from(place - zero);
        let widest = (lines.split(|byte| *byte == b' '))
            .flat_map(|line| line.chunks(2))
            .map(|place| step(place[0], b'A'))
            .max()
            .unwrap_or(0);
        let side = (SIDE.saturating_mul(font) / 1000).min(NARROW_SIDE.saturating_mul(width) / 100);
        let room = width - 2 * side;
        for line in lines
            .split(|byte| *byte == b' ')
            .filter(|line| !line.is_empty())
        {
            let places = line.chunks(2).map(|place| {
                let across = match widest {
                    0 => width / 2,
                    widest => side + room.saturating_mul(step(place[0], b'A')) / widest,
                };
                let below = text.size.saturating_mul(step(place[1], b'a')) / HEIGHT;
                let (x, y) = (left.saturating_add(across), below - text.size / 2);
                beside(text.at, text.turn, x, y)
            });
            found.push(places.collect());
        }
        left = left.saturating_add(width);
    }
}

/// As [`letters`], as they are to be on a side of the board: those on the back
/// are mirrored, so that they can be read from there. They take the same place.
pub fn letters_on(text: &Text, side: Side) -> Vec<Vec<Point>> {
    if side == Side::Top {
        return letters(text);
    }
    let over = |point: Point| Point {
        x: point.x.saturating_neg(),
        y: point.y,
    };
    let mut seen = text.turned(0, true);
    seen.at = over(text.at);
    let mut lines = letters(&seen);
    for point in lines.iter_mut().flatten() {
        *point = over(*point);
    }
    lines
}

/// The rectangle around the letters of a text, along with it.
pub(crate) fn letters_blob(text: &Text, width: i64, side: Side) -> Blob {
    let back = FULL_TURN - text.turn % FULL_TURN;
    let lines = letters_on(text, side);
    let level = lines.iter().flatten().map(|point| {
        let x = point.x.saturating_sub(text.at.x);
        let y = point.y.saturating_sub(text.at.y);
        beside(Point::default(), back, x, y)
    });
    let Area { from, to } = Area::around(level).unwrap_or_default();
    let corners = [
        (from.x, from.y),
        (to.x, from.y),
        (to.x, to.y),
        (from.x, to.y),
    ];
    Blob {
        core: (corners.map(|(x, y)| beside(text.at, text.turn, x, y))).to_vec(),
        radius: width / 2,
    }
}

#[cfg(test)]
mod tests {
    use nova_core::is_inside;

    use super::*;

    fn text(says: &str, align: Align, turn: u32) -> Text {
        Text {
            text: says.into(),
            at: Point {
                x: 3_000_000,
                y: -2_000_000,
            },
            align,
            size: 1_200_000,
            turn,
        }
    }

    #[test]
    fn each_line_is_below_the_one_before() {
        let lowest = |text: &Text| {
            let lines = letters(text);
            lines.iter().flatten().map(|point| point.y).max().unwrap()
        };
        let one = text("Rev A", Align::Middle, 0);
        let two = text("Rev A\nRev B", Align::Middle, 0);
        assert_eq!(letters(&two).len(), 2 * letters(&one).len());
        assert!(lowest(&two) > lowest(&one) + one.size);
        assert_eq!(unknown_letters(&two.text).count(), 0);
        let area = |text: &Text| Area::around(text.corners()).unwrap();
        assert!(area(&two).to.y > lowest(&two));
        assert_eq!(area(&two).from, area(&one).from);
    }

    #[test]
    fn letters_are_where_the_text_is_shown() {
        let says: String = ('!'..='~').chain(MORE.map(|(letter, _)| letter)).collect();
        assert!(says.chars().all(|letter| lines_of(letter).is_some()));
        for align in [Align::Left, Align::Middle, Align::Right] {
            for turn in [0, 37_000, 90_000, 270_000] {
                for letter in says.chars().chain(['\u{4e00}']) {
                    let text = text(&format!("a{letter}"), align, turn);
                    let mut corners = text.corners();
                    // Some letters go a little further down, which is up on the
                    // back if the text is not level.
                    let below = text.size / 10;
                    let above = text.size / 2;
                    corners[0] = beside(corners[0], turn, -9, -above);
                    corners[1] = beside(corners[1], turn, 9, -above);
                    corners[2] = beside(corners[2], turn, 9, below);
                    corners[3] = beside(corners[3], turn, -9, below);
                    for side in [Side::Top, Side::Bottom] {
                        let lines = letters_on(&text, side);
                        assert!(lines.len() > 2 && lines.iter().all(|line| line.len() > 1));
                        let mut points = lines.iter().flatten();
                        assert!(
                            points.all(|point| is_inside(*point, &corners)),
                            "{letter} {align:?} {turn} {side:?}"
                        );
                        let around = letters_blob(&text, 100_000, side);
                        let mut points = lines.iter().flatten();
                        assert!(points.all(|point| around.distance(*point) == 0.0));
                    }
                }
            }
        }
    }

    #[test]
    fn what_is_on_the_back_is_read_from_there() {
        let text = text("L", Align::Left, 0);
        // The foot of an `L` leads to the right, and from behind to the left.
        let foot = |side| {
            let lines = letters_on(&text, side);
            let [.., corner, end] = lines[0][..] else {
                panic!("{lines:?}");
            };
            (end.x - corner.x, end.y - corner.y)
        };
        let ((right, 0), (left, 0)) = (foot(Side::Top), foot(Side::Bottom)) else {
            panic!("it is level");
        };
        assert!(right > 0 && left == -right);
        let area = |side| Area::around(letters_on(&text, side).into_iter().flatten()).unwrap();
        let (front, back) = (area(Side::Top), area(Side::Bottom));
        assert_eq!((front.from.y, front.to.y), (back.from.y, back.to.y));
        assert!((front.from.x - back.from.x).abs() <= 1);
    }
}
