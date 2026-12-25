//! Reading the files that a board is made from, also those of other programs.

mod drill;
mod gerber;
mod macros;

use std::sync::atomic::{AtomicUsize, Ordering};

use nova_core::{Layer, Point, Side};
use thiserror::Error;

use super::{Form, Sheet};
use crate::Island;
use crate::shape::Clip;

/// How much may be made of files that are opened together, counted in points.
/// A few lines of a file can ask for any number of them.
#[derive(Debug)]
pub struct Allowance(AtomicUsize);

impl Default for Allowance {
    /// More than any real board needs.
    fn default() -> Self {
        Allowance::new(20_000_000)
    }
}

impl Allowance {
    /// This many points, or steps of work.
    pub fn new(most: usize) -> Self {
        Allowance(AtomicUsize::new(most))
    }

    /// Takes some of it. Returns whether there was that much; if not, nothing
    /// is left.
    pub fn spend(&self, much: usize) -> bool {
        let rest = |left: usize| Some(left.saturating_sub(much));
        let before = (self.0).try_update(Ordering::Relaxed, Ordering::Relaxed, rest);
        before.is_ok_and(|before| before >= much && before > 0)
    }

    /// Whether nothing is left.
    fn is_spent(&self) -> bool {
        self.0.load(Ordering::Relaxed) == 0
    }
}

/// What is said if there are more.
const TOO_MUCH: &str = "there is too much in it";

/// How many nanometers an inch and a millimeter have.
const INCH: f64 = 25_400_000.0;
const MM: f64 = 1_000_000.0;

/// Why a file cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("line {line}: {what}")]
pub struct ReadError {
    /// The line, counted from one.
    pub line: usize,
    /// What is wrong there.
    pub what: String,
}

/// What a file is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlotKind {
    /// A picture of the board.
    Sheet(Sheet),
    /// Holes.
    Drill {
        /// Whether they get copper inside, if that is known.
        is_plated: Option<bool>,
        /// The first and the last layer that they go through, counted from
        /// one, if that is known.
        span: Option<(usize, usize)>,
    },
    /// Something that the file does not say.
    Other,
}

/// A piece of what a file draws.
#[derive(Debug, Clone, PartialEq)]
pub struct Plotted {
    /// Its form.
    pub form: Form,
    /// Whether it is taken away from what is there before it.
    pub is_clear: bool,
}

/// What a file draws. As everywhere `y` grows downward, other than in the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Plot {
    /// What it is for.
    pub kind: PlotKind,
    /// The pieces, of which later ones are on top of others.
    pub pieces: Vec<Plotted>,
    /// What was left out or is not known.
    pub notes: Vec<String>,
}

impl Plot {
    /// The areas that all pieces together cover, unless there is so much that
    /// this would take very long.
    pub fn islands(&self) -> Option<Vec<Island>> {
        self.islands_within(&Allowance::default())
    }

    /// The same for one of several files, which share what is allowed.
    pub fn islands_within(&self, allowance: &Allowance) -> Option<Vec<Island>> {
        let pieces = self.pieces.iter();
        together(
            pieces.map(|piece| (!piece.is_clear, piece.form.lines(1_000.0))),
            allowance,
        )
    }
}

/// Puts together pieces, given by the lines around each, of which some are
/// taken away from those before them. Gives up if more points have to be looked
/// at for that than are allowed.
fn together<L: IntoIterator<Item = Vec<Point>>>(
    pieces: impl Iterator<Item = (bool, L)>,
    allowance: &Allowance,
) -> Option<Vec<Island>> {
    let mut pieces = pieces.peekable();
    let mut islands: Vec<Island> = Vec::new();
    let count = |line: &Vec<Point>| allowance.spend(line.len()).then_some(());
    while let Some(&(is_there, _)) = pieces.peek() {
        // What is there so far, and then all that is alike.
        let mut clip = Clip::default();
        for line in islands.iter().flat_map(Island::lines) {
            count(line)?;
            clip.add(0, line);
        }
        while let Some((_, lines)) = pieces.next_if(|(next, _)| *next == is_there) {
            for line in lines {
                count(&line)?;
                clip.add_around(1, &line);
            }
        }
        islands = clip.islands_while(
            |counts| match is_there {
                true => counts[0] != 0 || counts[1] != 0,
                false => counts[0] != 0 && counts[1] == 0,
            },
            |much| allowance.spend(much),
        )?;
    }
    Some(islands)
}

/// Reads a Gerber file or an Excellon file with holes. What it is for is known
/// by its name if it does not say so.
pub fn read_plot(name: &str, text: &str) -> Result<Plot, ReadError> {
    read_plot_within(name, text, &Allowance::default())
}

/// The same for one of several files, which share what is allowed.
pub fn read_plot_within(name: &str, text: &str, allowance: &Allowance) -> Result<Plot, ReadError> {
    let has = |part: &str| text.contains(part);
    if has("%FS") || has("%AD") || has("%MO") {
        return gerber::read(name, text, allowance);
    }
    if text.lines().any(|line| line.trim() == "M48") {
        return drill::read(text, allowance);
    }
    Err(ReadError {
        line: 1,
        what: "this is neither a Gerber file nor one with places to drill".to_string(),
    })
}

/// What a file is for, as its attribute `.FileFunction` says it, such as
/// `Copper,L1,Top`.
fn kind_of(function: &str) -> Option<PlotKind> {
    let words: Vec<&str> = function.split(',').map(str::trim).collect();
    let side = |word: Option<&&str>| match word {
        Some(&"Top") => Some(Side::Top),
        Some(&"Bot") => Some(Side::Bottom),
        _ => None,
    };
    Some(match words[0] {
        "Copper" => {
            let number: u8 = words.get(1)?.strip_prefix('L')?.parse().ok()?;
            let layer = match side(words.get(2)) {
                Some(side) => side.into(),
                None => Layer::Inner(number.checked_sub(1)?),
            };
            PlotKind::Sheet(Sheet::Copper(layer))
        }
        "Soldermask" => PlotKind::Sheet(Sheet::Mask(side(words.get(1))?)),
        "Paste" => PlotKind::Sheet(Sheet::Paste(side(words.get(1))?)),
        "Legend" => PlotKind::Sheet(Sheet::Ink(side(words.get(1))?)),
        "Profile" => PlotKind::Sheet(Sheet::Edge),
        "Plated" | "NonPlated" => {
            let number = |at: usize| words.get(at)?.parse().ok();
            PlotKind::Drill {
                is_plated: Some(words[0] == "Plated"),
                span: number(1).zip(number(2)),
            }
        }
        _ => return None,
    })
}

/// What the name of a file says that it is for.
fn kind_by_name(name: &str) -> PlotKind {
    let name = name.to_lowercase();
    let (_, end) = name.rsplit_once('.').unwrap_or_default();
    let (top, bottom) = (Side::Top, Side::Bottom);
    let inner = |digits: &str| {
        let number: Option<u8> = digits.parse().ok();
        number.filter(|number| *number > 0).map(Layer::Inner)
    };
    let sheet = match end {
        "gtl" => Some(Sheet::Copper(Layer::Top)),
        "gbl" => Some(Sheet::Copper(Layer::Bottom)),
        "gts" => Some(Sheet::Mask(top)),
        "gbs" => Some(Sheet::Mask(bottom)),
        "gtp" => Some(Sheet::Paste(top)),
        "gbp" => Some(Sheet::Paste(bottom)),
        "gto" => Some(Sheet::Ink(top)),
        "gbo" => Some(Sheet::Ink(bottom)),
        "gko" | "gm1" => Some(Sheet::Edge),
        _ => end.strip_prefix('g').and_then(inner).map(Sheet::Copper),
    };
    let known = [
        ("f_cu", Sheet::Copper(Layer::Top)),
        ("b_cu", Sheet::Copper(Layer::Bottom)),
        ("f_mask", Sheet::Mask(top)),
        ("b_mask", Sheet::Mask(bottom)),
        ("f_paste", Sheet::Paste(top)),
        ("b_paste", Sheet::Paste(bottom)),
        ("f_silk", Sheet::Ink(top)),
        ("b_silk", Sheet::Ink(bottom)),
        ("edge_cuts", Sheet::Edge),
    ];
    let named = || known.iter().find(|(part, _)| name.contains(part));
    let sheet = sheet.or_else(|| named().map(|(_, sheet)| *sheet));
    sheet.map_or(PlotKind::Other, PlotKind::Sheet)
}

/// How numbers without a point are written.
#[derive(Debug, Clone, Copy)]
struct Digits {
    /// How many there are before and after the point.
    whole: usize,
    part: usize,
    /// Whether zeros at the end are left out, and not those in front.
    is_open: bool,
}

impl Digits {
    /// Reads a number.
    fn read(self, text: &str) -> Option<f64> {
        if text.contains('.') {
            return text.parse().ok();
        }
        let (sign, digits) = match text.as_bytes().first()? {
            b'-' => (-1.0, &text[1..]),
            b'+' => (1.0, &text[1..]),
            _ => (1.0, text),
        };
        if digits.is_empty() || digits.len() > 15 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let value: f64 = digits.parse().ok()?;
        let missing = match self.is_open {
            true => self.whole as i32 - digits.len() as i32,
            false => -(self.part as i32),
        };
        // A power of ten that is a whole number is exact.
        let scale = 10_f64.powi(missing.abs());
        let value = if missing < 0 {
            value / scale
        } else {
            value * scale
        };
        Some(sign * value)
    }
}

/// How much of what a file may ask for a form takes.
fn weight(form: &Form) -> usize {
    let points = match form {
        Form::Flash(blob) => blob.core.len(),
        Form::Line { points, .. } => points.len(),
        Form::Area(island) => {
            let holes = island.holes.iter().map(Vec::len);
            island.outline.len() + holes.sum::<usize>()
        }
        Form::Around { contour, .. } => contour.corners.len(),
    };
    1 + points
}

/// The longest length there is, in nanometers. Sums of some of them stay far
/// below what a number can be.
const LONGEST: f64 = 1e13;

/// A length in nanometers, unless it is far too large.
fn length(value: f64) -> Option<i64> {
    (value.abs() < LONGEST).then(|| value.round() as i64)
}

/// A place that is not too far away.
fn near(point: Point) -> Option<Point> {
    let is_near = |value: i64| (value as f64).abs() < LONGEST;
    (is_near(point.x) && is_near(point.y)).then_some(point)
}

/// The smallest polygon without a notch around points.
fn hull(mut points: Vec<Point>) -> Vec<Point> {
    points.sort_unstable_by_key(|point| (point.x, point.y));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let is_right = |a: Point, b: Point, c: Point| {
        let part = |a: i64, b: i64| i128::from(a) - i128::from(b);
        part(b.x, a.x) * part(c.y, a.y) - part(b.y, a.y) * part(c.x, a.x) > 0
    };
    let half = |points: &mut dyn Iterator<Item = Point>| {
        let mut line: Vec<Point> = Vec::new();
        for point in points {
            while let [.., a, b] = line[..]
                && !is_right(a, b, point)
            {
                line.pop();
            }
            line.push(point);
        }
        line.pop();
        line
    };
    let mut around = half(&mut points.iter().copied());
    around.append(&mut half(&mut points.iter().rev().copied()));
    around
}

/// The letters of a command, each with the number behind it.
fn words(command: &str) -> impl Iterator<Item = (char, &str)> {
    let mut rest = command;
    std::iter::from_fn(move || {
        let letter = rest.chars().next()?;
        let behind = &rest[letter.len_utf8()..];
        let is_number = |c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.');
        let end = behind.find(|c| !is_number(c)).unwrap_or(behind.len());
        rest = &behind[end..];
        Some((letter, &behind[..end]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a file that may not have much in it.
    fn read(name: &str, text: &str) -> Result<Plot, ReadError> {
        read_plot_within(name, text, &Allowance::new(100_000))
    }

    #[test]
    fn a_small_file_cannot_ask_for_too_much() {
        let head = "%FSLAX46Y46*%\n%MOMM*%\n%ADD10C,0.1*%\nD10*\n";
        // Nothing, however often it is repeated, is nothing.
        let nothing = "%SRX4000000000Y4000000000I0J0*%\n%SR*%\nM02*\n";
        let plot = read("a.gtl", &format!("{head}{nothing}")).unwrap();
        assert!(plot.pieces.is_empty());

        // Each tool is ten times the one before it.
        let mut text = head.to_string();
        let mut before = 10;
        for tool in 11..40 {
            text += &format!("%ABD{tool}*%\nD{before}*\n");
            text += &"X0Y0D03*\n".repeat(10);
            text += "%AB*%\n";
            before = tool;
        }
        let error = read("a.gtl", &(text + "M02*\n")).unwrap_err();
        assert!(error.what.contains("too much"), "{error}");

        // Many tools that are each below the limit.
        let mut text = format!("{head}%ABD11*%\nD10*\n");
        text += &"X0Y0D03*\n".repeat(1000);
        text += "%AB*%\n%ABD12*%\nD11*\n";
        text += &"X0Y0D03*\n".repeat(1000);
        text += "%AB*%\n";
        for tool in 13..60 {
            text += &format!("%ABD{tool}*%\nD12*\nX0Y0D03*\n%AB*%\n");
        }
        let error = read("a.gtl", &(text + "M02*\n")).unwrap_err();
        assert!(error.what.contains("too much"), "{error}");

        // None of something, but very often.
        for count in ["X4000000000Y0", "X0Y4000000000"] {
            let own = format!("%SR{count}I0J0*%\nX0Y0D03*\n%SR*%\nM02*\n");
            let error = read("a.gtl", &format!("{head}{own}")).unwrap_err();
            assert!(error.what.contains(count), "{error}");
        }

        // A form with holes that is made again and again.
        let mut text = format!("{head}%AMRINGS*");
        for number in 0..400 {
            text += &format!("1,1,1.0,{number},0*1,0,0.5,{number},0*");
        }
        text += "%\n";
        for tool in 11..2000 {
            text += &format!("%ADD{tool}RINGS*%\n");
        }
        let error = read("a.gtl", &(text + "M02*\n")).unwrap_err();
        assert!(error.what.contains("too much"), "{error}");

        // One that comes to nothing, but takes long to find that out.
        let mut text = format!("{head}%AMGONE*{}%\n", "7,0,0,1,0.5,2,0*".repeat(1000));
        for tool in 11..2000 {
            text += &format!("%ADD{tool}GONE*%\n");
        }
        let error = read("a.gtl", &(text + "M02*\n")).unwrap_err();
        assert!(error.what.contains("too much"), "{error}");

        // A tool with many corners that is drawn along an arc.
        let corners: String = (0..3000)
            .map(|at| {
                let turn = f64::from(at) * std::f64::consts::TAU / 3000.0;
                format!("{:.6},{:.6},", turn.cos(), turn.sin())
            })
            .collect();
        let mut text = format!("{head}%AMMANY*4,1,3000,{corners}1,0,0*%\n%ADD11MANY*%\nD11*\n");
        text += "G75*\nG02*\nX0Y0D02*\n";
        text += &"X0Y0I900000000J0D01*\n".repeat(100);
        let error = read("a.gtl", &(text + "M02*\n")).unwrap_err();
        assert!(error.what.contains("too much"), "{error}");

        // One line without an end, of which every way is a whole turn.
        let mut text = format!("{head}G75*\nG02*\nX0Y0D02*\n");
        text += &"X0Y0I900000000J0D01*\n".repeat(200_000);
        let error = read("a.gtl", &(text + "M02*\n")).unwrap_err();
        assert!(error.what.contains("too much"), "{error}");

        for count in ["9223372036854775807", "4611686018427387904", "1e300"] {
            let own = format!("%AMBOX*4,1,{count},0,0,1,0,1,1,0,0,0*%\n%ADD11BOX*%\nM02*\n");
            let error = read("a.gtl", &format!("{head}{own}")).unwrap_err();
            assert!(error.what.contains("BOX"), "{error}");
        }
    }

    const HEAD: &str = "%FSLAX46Y46*%\n%MOMM*%\n%ADD10C,0.1*%\nD10*\n";

    #[test]
    fn what_is_too_far_away_is_refused() {
        // Each tool puts the one before it further away.
        let mut chain = String::new();
        let mut before = 10;
        for tool in 11..1000 {
            chain += &format!("%ABD{tool}*%\nD{before}*\nX999999999999999Y0D03*\n%AB*%\n");
            before = tool;
        }
        for text in [
            "%SRX2Y1I1e300J0*%\nX0Y0D03*\n%SR*%\n",
            "%SRX2Y2I9000000J9000000*%\nX0Y0D03*\n%SRX3Y1I9000000J0*%\nX0Y0D03*\n%SR*%\n",
            "%LS1e300*%\nX0Y0D03*\n",
            &chain,
        ] {
            let error = read("a.gtl", &format!("{HEAD}{text}M02*\n")).unwrap_err();
            assert!(!error.what.is_empty(), "{text}");
        }
    }

    #[test]
    fn what_takes_too_long_to_put_together_is_given_up() {
        let mut text = HEAD.to_string();
        for x in 0..300 {
            text += &format!("%LPD*%\nX{x}000000Y0D03*\n%LPC*%\nX{x}000000Y500000D03*\n");
        }
        let plot = read("a.gtl", &(text + "M02*\n")).unwrap();
        assert!(plot.islands_within(&Allowance::new(10_000)).is_none());
        assert_eq!(plot.islands().unwrap().len(), 300);

        // Lines that all cross each other are cut at very many places.
        let mut text = HEAD.to_string();
        for at in 1..500 {
            text += &format!("X{at}000000Y0D02*\nX{at}000000Y500000000D01*\n");
            text += &format!("X0Y{at}000000D02*\nX500000000Y{at}000000D01*\n");
        }
        let plot = read("a.gtl", &(text + "M02*\n")).unwrap();
        assert!(plot.islands_within(&Allowance::new(200_000)).is_none());

        // What is round has many corners, and more of them the larger it is.
        let large = "%ADD11C,9000000*%\nD11*\nX0Y0D03*\n";
        let plot = read("a.gtl", &format!("{HEAD}{large}M02*\n")).unwrap();
        assert!(plot.islands_within(&Allowance::new(100)).is_none());
    }

    #[test]
    fn rings_count_as_what_they_are_made_of() {
        let rings = "6,0,0,100,0.1,0.1,100,0,0,0*".repeat(100);
        let mut text = format!("{HEAD}%AMRINGS*{rings}%\n");
        for tool in 11..40 {
            text += &format!("%ADD{tool}RINGS*%\n");
        }
        let error = read("a.gtl", &(text + "M02*\n")).unwrap_err();
        assert!(error.what.contains("too much"), "{error}");
    }

    #[test]
    fn files_that_are_opened_together_share_what_is_allowed() {
        let text = format!("{HEAD}{}M02*\n", "X0Y0D03*\n".repeat(100));
        let allowance = Allowance::new(500);
        let count = (0..100).filter(|_| read_plot_within("a.gtl", &text, &allowance).is_ok());
        assert!((1..5).contains(&count.count()));
        let holes = format!("M48\nMETRIC\nT1C1\n%\nT1\n{}M30\n", "X1Y1\n".repeat(400));
        assert!(read_plot_within("a.drl", &holes, &Allowance::new(500)).is_err());
        assert!(read_plot_within("a.drl", &holes, &Allowance::new(5_000)).is_ok());
        // What was milled counts when the tool is lifted, if only at the end.
        let slot = format!(
            "M48\nMETRIC\nT1C1\n%\nT1\nG00X0Y0\nM15\n{}",
            "G01X9Y9\nG01X1Y1\n".repeat(400)
        );
        for end in ["M16\nM30\n", "T1\nM30\n", ""] {
            let slot = format!("{slot}{end}");
            assert!(
                read_plot_within("a.drl", &slot, &Allowance::new(500)).is_err(),
                "{end}"
            );
            assert!(
                read_plot_within("a.drl", &slot, &Allowance::new(50_000)).is_ok(),
                "{end}"
            );
        }
    }
}
