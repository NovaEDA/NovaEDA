//! Reading Gerber files, also those with what is no longer to be used.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use nova_core::{Point, arc_points, beside};

use super::macros::{Macro, Pieces, Stamp, regular, stamp};
use super::{
    Digits, INCH, MM, Plot, PlotKind, Plotted, ReadError, TOO_MUCH, hull, kind_by_name, kind_of,
    length, near, weight, words,
};
use crate::fab::Form;
use crate::{Blob, Island};

/// Commands that change the whole picture and are not followed.
const OLD: [&str; 6] = ["OF", "SF", "MI", "AS", "IR", "KO"];

/// What is drawn with.
enum Tool {
    Stamp(Stamp),
    /// A part of the file.
    Block(Vec<Plotted>),
}

/// How the pen goes on.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Straight,
    /// Clockwise or not.
    Round(bool),
}

/// What the last command with a place did.
#[derive(Clone, Copy, PartialEq)]
enum Deed {
    Draw,
    Move,
    Flash,
}

/// What is collected until it is complete.
enum Until {
    /// The end of the file.
    End,
    /// It is put again and again, in columns and rows.
    Repeated {
        count: (usize, usize),
        by: (i64, i64),
    },
    /// It is a tool of its own.
    Tool(u32),
}

/// How what is flashed is changed.
#[derive(Clone, Copy)]
struct Change {
    mirror: (bool, bool),
    turn: u32,
    scale: f64,
}

struct Reader {
    unit: f64,
    digits: Option<(Digits, Digits)>,
    is_relative: bool,
    macros: HashMap<String, Rc<Macro>>,
    tools: HashMap<u32, Rc<Tool>>,
    tool: Option<Rc<Tool>>,
    at: Point,
    way: Way,
    /// Whether an arc can be longer than a quarter.
    is_long: bool,
    deed: Deed,
    is_clear: bool,
    change: Change,
    /// The line that is drawn, and of an area whether there is one.
    line: Vec<Point>,
    is_area: bool,
    /// What is collected, the innermost last.
    open: Vec<(Until, Vec<Plotted>)>,
    /// How much was made so far, also of what is not in the picture.
    made: usize,
    /// How much there may be.
    most: usize,
    kind: Option<PlotKind>,
    notes: BTreeSet<String>,
}

pub(super) fn read(name: &str, text: &str, most: usize) -> Result<Plot, ReadError> {
    let mut reader = Reader {
        unit: MM,
        digits: None,
        is_relative: false,
        macros: HashMap::new(),
        tools: HashMap::new(),
        tool: None,
        at: Point::default(),
        way: Way::Straight,
        is_long: true,
        deed: Deed::Move,
        is_clear: false,
        change: Change {
            mirror: (false, false),
            turn: 0,
            scale: 1.0,
        },
        line: Vec::new(),
        is_area: false,
        open: vec![(Until::End, Vec::new())],
        made: 0,
        most,
        kind: None,
        notes: BTreeSet::new(),
    };
    let mut line = 1;
    let mut statement = String::new();
    // The statements between two `%`.
    let mut group: Option<Vec<String>> = None;
    let mut is_done = false;
    for letter in text.chars() {
        let wrong = |what: String| ReadError { line, what };
        match letter {
            '\n' => line += 1,
            '%' => match group.take() {
                None => {
                    statement.clear();
                    group = Some(Vec::new());
                }
                Some(statements) => {
                    statement.clear();
                    reader.extended(&statements).map_err(wrong)?;
                }
            },
            '*' => {
                let whole = std::mem::take(&mut statement);
                match &mut group {
                    Some(statements) => statements.push(whole),
                    None => is_done = reader.command(&whole).map_err(wrong)?,
                }
                if is_done {
                    break;
                }
            }
            _ if letter.is_control() => {}
            _ => statement.push(letter),
        }
    }
    let wrong = |what: String| ReadError { line, what };
    reader.end_line().map_err(wrong)?;
    if !is_done {
        reader
            .notes
            .insert("the end of the file is missing".to_string());
    }
    while reader.open.len() > 1 {
        reader.close().map_err(wrong)?;
    }
    let (_, pieces) = reader.open.pop().unwrap_or((Until::End, Vec::new()));
    Ok(Plot {
        kind: reader.kind.unwrap_or_else(|| kind_by_name(name)),
        pieces,
        notes: reader.notes.into_iter().collect(),
    })
}

impl Reader {
    /// What stands between two `%`.
    fn extended(&mut self, statements: &[String]) -> Result<(), String> {
        if let Some((first, rest)) = statements.split_first()
            && let Some(name) = first.strip_prefix("AM")
        {
            let statements = rest.iter().map(|own| own.trim().to_string());
            self.macros
                .insert(name.to_string(), Rc::new(statements.collect()));
            return Ok(());
        }
        for statement in statements {
            let statement = statement.trim();
            let (code, rest) = statement.split_at_checked(2).unwrap_or((statement, ""));
            let wrong = || format!("{statement} makes no sense");
            match code {
                "TF" => self.attribute(rest),
                "FS" => self.digits = Some(self.format(rest).ok_or_else(wrong)?),
                "MO" => {
                    self.unit = match rest {
                        "IN" => INCH,
                        "MM" => MM,
                        _ => return Err(wrong()),
                    }
                }
                "AD" => self.define(rest)?,
                "LP" => {
                    self.end_line()?;
                    self.is_clear = match rest {
                        "C" => true,
                        "D" => false,
                        _ => return Err(wrong()),
                    };
                }
                "LM" => {
                    self.change.mirror = match rest {
                        "N" => (false, false),
                        "X" => (true, false),
                        "Y" => (false, true),
                        "XY" => (true, true),
                        _ => return Err(wrong()),
                    }
                }
                "LR" => {
                    let turn: f64 = rest.parse().map_err(|_| wrong())?;
                    self.change.turn = (turn.rem_euclid(360.0) * 1000.0).round() as u32;
                }
                "LS" => {
                    let scale = rest.parse().ok().filter(|scale| *scale > 0.0);
                    self.change.scale = scale.ok_or_else(wrong)?;
                }
                "SR" => {
                    self.end_line()?;
                    if matches!(self.open.last(), Some((Until::Repeated { .. }, _))) {
                        self.close()?;
                    }
                    if !rest.is_empty() {
                        let until = self.repeated(rest).ok_or_else(wrong)?;
                        self.open.push((until, Vec::new()));
                    }
                }
                "AB" => {
                    self.end_line()?;
                    match rest.strip_prefix('D') {
                        Some(number) => {
                            let number = number.parse().map_err(|_| wrong())?;
                            if self.open.len() > 50 {
                                return Err(TOO_MUCH.to_string());
                            }
                            self.open.push((Until::Tool(number), Vec::new()));
                        }
                        None if self.open.len() > 1 => self.close()?,
                        None => return Err(wrong()),
                    }
                }
                "IP" if rest == "NEG" => {
                    self.notes
                        .insert("the picture is meant to be reversed".into());
                }
                _ if OLD.contains(&code) => {
                    // Most files only say that nothing is changed.
                    let is_change = words(rest).any(|(_, number)| {
                        let number: Option<f64> = number.parse().ok();
                        number.is_some_and(|value| value != 0.0 && !(code == "SF" && value == 1.0))
                    });
                    if is_change {
                        self.notes.insert(format!("{statement} is not followed"));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn attribute(&mut self, text: &str) {
        if let Some(function) = text.strip_prefix(".FileFunction,") {
            self.kind = kind_of(function).or(Some(PlotKind::Other));
        }
    }

    /// Reads what follows `FS`, such as `LAX24Y24`.
    fn format(&mut self, text: &str) -> Option<(Digits, Digits)> {
        let (kind, numbers) = text.split_at_checked(text.find('X')?)?;
        self.is_relative = kind.contains('I');
        let is_open = kind.contains('T');
        let (x, y) = numbers.strip_prefix('X')?.split_once('Y')?;
        let digits = |text: &str| {
            let mut digits = text.chars().map(|letter| letter.to_digit(10));
            let (whole, part) = (digits.next()??, digits.next()??);
            Some(Digits {
                whole: whole as usize,
                part: part as usize,
                is_open,
            })
        };
        Some((digits(x)?, digits(y)?))
    }

    /// Reads what follows `SR`, such as `X3Y2I1.5J0`.
    fn repeated(&self, text: &str) -> Option<Until> {
        let (mut count, mut by) = ((1, 1), (0, 0));
        for (letter, number) in words(text) {
            let away = || length(number.parse::<f64>().ok()? * self.unit);
            match letter {
                'X' => count.0 = number.parse().ok()?,
                'Y' => count.1 = number.parse().ok()?,
                'I' => by.0 = away()?,
                'J' => by.1 = -away()?,
                _ => return None,
            }
        }
        if count.0 == 0 || count.1 == 0 {
            return None;
        }
        Some(Until::Repeated { count, by })
    }

    /// Reads what follows `AD`, such as `D10C,0.5`.
    fn define(&mut self, text: &str) -> Result<(), String> {
        let wrong = || format!("AD{text} makes no sense");
        let rest = text.strip_prefix('D').ok_or_else(wrong)?;
        let end = rest.find(|c: char| !c.is_ascii_digit()).ok_or_else(wrong)?;
        let number: u32 = rest[..end].parse().map_err(|_| wrong())?;
        let (name, sizes) = rest[end..].split_once(',').unwrap_or((&rest[end..], ""));
        let sizes: Option<Vec<f64>> = (sizes.split(['X', 'x']))
            .filter(|size| !size.trim().is_empty())
            .map(|size| {
                size.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|size| size.is_finite())
            })
            .collect();
        let sizes = sizes.ok_or_else(wrong)?;
        let pieces = match name.trim() {
            "C" | "R" | "O" | "P" => standard(name.trim(), &sizes, self.unit).ok_or_else(wrong)?,
            name => {
                let own = self.macros.get(name);
                let own = Rc::clone(own.ok_or_else(|| format!("there is no aperture {name}"))?);
                // Also what comes to nothing has to be worked out.
                self.made(own.iter().map(|statement| 50 + statement.len()).sum())?;
                stamp(&own, &sizes, self.unit)
                    .map_err(|what| format!("the aperture {name}: {what}"))?
            }
        };
        // Each change between adding and taking away works on all of it, with
        // many points for what is round.
        let points: usize = pieces.iter().map(|(_, blob)| 1 + blob.core.len()).sum();
        let changes = pieces.windows(2).filter(|two| two[0].0 != two[1].0).count();
        self.made(points.saturating_mul(1 + 50 * changes))?;
        let stamp = Tool::Stamp(Stamp::new(pieces));
        self.tools.insert(number, Rc::new(stamp));
        Ok(())
    }

    /// A command outside of `%`. Returns whether it is the end of the file.
    fn command(&mut self, text: &str) -> Result<bool, String> {
        let text = text.trim();
        if let Some(comment) = text
            .strip_prefix("G04")
            .or_else(|| text.strip_prefix("G4 "))
        {
            // Older files have their attributes in comments.
            if let Some(attribute) = comment.trim().strip_prefix("#@! TF") {
                self.attribute(attribute);
            }
            return Ok(false);
        }
        let wrong = || format!("{text} makes no sense");
        let (mut to, mut middle) = ((None, None), (0.0, 0.0));
        let mut deed = None;
        for (letter, number) in words(text) {
            let place = |of_y: bool| {
                let digits = self.digits;
                let digits = digits.ok_or("the file does not say how its numbers are written")?;
                let digits = if of_y { digits.1 } else { digits.0 };
                let value = digits.read(number).ok_or_else(wrong)?;
                length(value * self.unit).ok_or_else(wrong)
            };
            match letter {
                'X' => to.0 = Some(place(false)?),
                'Y' => to.1 = Some(place(true)?.saturating_neg()),
                'I' => middle.0 = place(false)? as f64,
                'J' => middle.1 = -place(true)? as f64,
                'G' => self.mode(number.parse().map_err(|_| wrong())?)?,
                'D' => match number.parse().map_err(|_| wrong())? {
                    1 => deed = Some(Deed::Draw),
                    2 => deed = Some(Deed::Move),
                    3 => deed = Some(Deed::Flash),
                    number => {
                        self.end_line()?;
                        let tool = self.tools.get(&number).cloned();
                        let missing = || format!("the tool D{number} is not defined");
                        self.tool = Some(tool.ok_or_else(missing)?);
                    }
                },
                'M' => {
                    if matches!(number.parse(), Ok(0 | 2)) {
                        return Ok(true);
                    }
                }
                'N' => {}
                _ if letter.is_whitespace() => {}
                _ => return Err(wrong()),
            }
        }
        if deed.is_none() && to == (None, None) {
            return Ok(false);
        }
        self.deed = deed.unwrap_or(self.deed);
        let from = self.at;
        let to = match self.is_relative {
            true => Point {
                x: from.x.saturating_add(to.0.unwrap_or(0)),
                y: from.y.saturating_add(to.1.unwrap_or(0)),
            },
            false => Point {
                x: to.0.unwrap_or(from.x),
                y: to.1.unwrap_or(from.y),
            },
        };
        self.at = near(to).ok_or(TOO_FAR)?;
        match self.deed {
            Deed::Move => self.end_line()?,
            Deed::Draw => self.draw(from, to, middle)?,
            Deed::Flash => {
                self.end_line()?;
                self.flash(to)?;
            }
        }
        Ok(false)
    }

    fn mode(&mut self, number: u32) -> Result<(), String> {
        match number {
            1 => self.way = Way::Straight,
            2 => self.way = Way::Round(true),
            3 => self.way = Way::Round(false),
            36 | 37 => {
                self.end_line()?;
                self.is_area = number == 36;
            }
            70 => self.unit = INCH,
            71 => self.unit = MM,
            74 => self.is_long = false,
            75 => self.is_long = true,
            90 => self.is_relative = false,
            91 => self.is_relative = true,
            _ => {}
        }
        Ok(())
    }

    /// Counts what is made, and stops if it is too much.
    fn made(&mut self, much: usize) -> Result<(), String> {
        self.made = self.made.saturating_add(much);
        match self.made > self.most {
            true => Err(TOO_MUCH.to_string()),
            false => Ok(()),
        }
    }

    /// Adds pieces to what is collected.
    fn add(&mut self, forms: impl IntoIterator<Item = Form>) -> Result<(), String> {
        let is_clear = self.is_clear;
        for form in forms {
            self.made(weight(&form))?;
            if let Some((_, open)) = self.open.last_mut() {
                open.push(Plotted { form, is_clear });
            }
        }
        Ok(())
    }

    /// Ends what is collected last, and puts it where it belongs.
    fn close(&mut self) -> Result<(), String> {
        let Some((until, pieces)) = self.open.pop() else {
            return Ok(());
        };
        match until {
            Until::End => self.open.push((until, pieces)),
            Until::Tool(number) => {
                self.tools.insert(number, Rc::new(Tool::Block(pieces)));
            }
            Until::Repeated { count, by } => {
                if pieces.is_empty() {
                    return Ok(());
                }
                let once: usize = pieces.iter().map(|piece| weight(&piece.form)).sum();
                let times = count.0.saturating_mul(count.1);
                self.made(times.saturating_mul(once))?;
                let Some((_, open)) = self.open.last_mut() else {
                    return Ok(());
                };
                for column in 0..count.0 as i64 {
                    for row in 0..count.1 as i64 {
                        let by = Point {
                            x: column.saturating_mul(by.0),
                            y: row.saturating_mul(by.1),
                        };
                        for piece in &pieces {
                            open.push(Plotted {
                                form: changed(&piece.form, Change::NONE, by)?,
                                is_clear: piece.is_clear,
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn flash(&mut self, at: Point) -> Result<(), String> {
        let tool = self.tool.clone().ok_or("nothing to draw with was chosen")?;
        let change = self.change;
        match &*tool {
            Tool::Stamp(stamp) => {
                let blobs = stamp.blobs.iter().cloned().map(Form::Flash);
                let islands = stamp.islands.iter().cloned().map(Form::Area);
                for form in blobs.chain(islands) {
                    self.add([changed(&form, change, at)?])?;
                }
                Ok(())
            }
            Tool::Block(pieces) => {
                let is_clear = self.is_clear;
                for piece in pieces {
                    // What is clear takes away where else it would add.
                    self.is_clear = piece.is_clear != is_clear;
                    self.add([changed(&piece.form, change, at)?])?;
                }
                self.is_clear = is_clear;
                Ok(())
            }
        }
    }

    fn draw(&mut self, from: Point, to: Point, middle: (f64, f64)) -> Result<(), String> {
        let points = match self.way {
            Way::Straight => vec![from, to],
            Way::Round(is_right) => self.arc(from, to, middle, is_right),
        };
        // A tool of many corners has them at each of the points.
        let corners = match self.tool.as_deref() {
            Some(Tool::Stamp(stamp)) if !self.is_area => {
                stamp.blobs.iter().map(|blob| blob.core.len()).sum()
            }
            _ => 0,
        };
        self.made(points.len().saturating_mul(1 + corners))?;
        if self.is_area {
            let is_first = self.line.is_empty();
            self.line.extend(&points[usize::from(!is_first)..]);
            return Ok(());
        }
        let tool = self.tool.clone().ok_or("nothing to draw with was chosen")?;
        let scale = self.change.scale;
        match &*tool {
            Tool::Stamp(Stamp { blobs, islands }) if islands.is_empty() => match &blobs[..] {
                [Blob { core, .. }] if core.len() < 2 => {
                    let is_first = self.line.is_empty();
                    self.line.extend(&points[usize::from(!is_first)..]);
                    Ok(())
                }
                // One of another form is drawn along the line.
                [blob] if blob.is_convex() => {
                    let form = Form::Flash(blob.clone());
                    for ends in points.windows(2) {
                        let mut core = Vec::new();
                        let mut wide = 0;
                        for at in ends {
                            let form = changed(&form, self.change, *at)?;
                            if let Form::Flash(blob) = form {
                                core.extend(blob.core);
                                wide = blob.radius;
                            }
                        }
                        let (core, radius) = (hull(core), wide);
                        self.add([Form::Flash(Blob { core, radius })])?;
                    }
                    Ok(())
                }
                blobs => {
                    let narrow = blobs.iter().map(|blob| {
                        let area = blob.area();
                        (area.to.x - area.from.x).min(area.to.y - area.from.y)
                    });
                    let width = (narrow.max().unwrap_or(0) as f64 * scale) as i64;
                    self.odd_line(points, width)
                }
            },
            _ => self.odd_line(points, 0),
        }
    }

    /// A line of something that no line is to be drawn with.
    fn odd_line(&mut self, points: Vec<Point>, width: i64) -> Result<(), String> {
        let note = "lines are drawn with something of an odd form; they are shown narrow";
        self.notes.insert(note.to_string());
        self.add([Form::Line { points, width }])
    }

    /// The line or the area that was drawn is complete.
    fn end_line(&mut self) -> Result<(), String> {
        let mut points = std::mem::take(&mut self.line);
        if points.is_empty() {
            return Ok(());
        }
        let form = if self.is_area {
            if points.first() == points.last() {
                points.pop();
            }
            if points.len() < 3 {
                return Ok(());
            }
            Form::Area(Island {
                outline: points,
                holes: Vec::new(),
            })
        } else {
            let Some(Tool::Stamp(stamp)) = self.tool.as_deref() else {
                return Ok(());
            };
            let radius = stamp.blobs.first().map_or(0, |blob| blob.radius);
            let width = (2.0 * radius as f64 * self.change.scale) as i64;
            Form::Line { points, width }
        };
        self.add([form])
    }

    /// The points of an arc.
    fn arc(&self, from: Point, to: Point, middle: (f64, f64), is_right: bool) -> Vec<Point> {
        let (ax, ay) = (from.x as f64, from.y as f64);
        let (bx, by) = (to.x as f64, to.y as f64);
        let sweep_around = |x: f64, y: f64| {
            let (start, end) = ((ay - y).atan2(ax - x), (by - y).atan2(bx - x));
            // `y` grows downward, so that a turn to the right is a plus.
            let turn = if is_right { end - start } else { start - end };
            let mut sweep = turn.rem_euclid(std::f64::consts::TAU);
            if from == to {
                sweep = if self.is_long {
                    std::f64::consts::TAU
                } else {
                    0.0
                };
            }
            (start, sweep)
        };
        let (mut x, mut y) = (ax + middle.0, ay + middle.1);
        if !self.is_long {
            // The signs are not given: the middle is that one of four which is
            // as far from both ends, for no more than a quarter.
            let mut best = f64::INFINITY;
            for (sx, sy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                let own = (ax + sx * middle.0.abs(), ay + sy * middle.1.abs());
                let far = (bx - own.0).hypot(by - own.1) - (ax - own.0).hypot(ay - own.1);
                let (_, sweep) = sweep_around(own.0, own.1);
                let much = if sweep > 1.6 { 1e12 } else { 0.0 };
                if far.abs() + much < best {
                    best = far.abs() + much;
                    (x, y) = own;
                }
            }
        }
        let radius = (ax - x).hypot(ay - y);
        let (start, sweep) = sweep_around(x, y);
        if radius < 1.0 || sweep == 0.0 {
            return vec![from, to];
        }
        let half = if is_right { sweep / 2.0 } else { -sweep / 2.0 };
        let (sin, cos) = (start + half).sin_cos();
        let over = Point {
            x: (x + radius * cos).round() as i64,
            y: (y + radius * sin).round() as i64,
        };
        arc_points(from, over, to)
    }
}

impl Change {
    const NONE: Change = Change {
        mirror: (false, false),
        turn: 0,
        scale: 1.0,
    };
}

/// What is said of a place that no board can have.
const TOO_FAR: &str = "something is too far away";

/// A form around the origin after a change, put at a place, unless that is too
/// far away.
fn changed(form: &Form, change: Change, at: Point) -> Result<Form, String> {
    try_changed(form, change, at).ok_or_else(|| TOO_FAR.to_string())
}

fn try_changed(form: &Form, change: Change, at: Point) -> Option<Form> {
    let Change {
        mirror,
        turn,
        scale,
    } = change;
    let sized = |size: i64| match scale {
        1.0 => Some(size),
        _ => length(size as f64 * scale),
    };
    let at = near(at)?;
    let moved = |point: &Point| {
        let x = if mirror.0 { -point.x } else { point.x };
        let y = if mirror.1 { -point.y } else { point.y };
        near(beside(at, turn, sized(x)?, sized(y)?))
    };
    let all = |points: &Vec<Point>| points.iter().map(moved).collect::<Option<Vec<_>>>();
    Some(match form {
        Form::Flash(blob) => Form::Flash(Blob {
            core: all(&blob.core)?,
            radius: sized(blob.radius)?,
        }),
        Form::Line { points, width } => Form::Line {
            points: all(points)?,
            width: sized(*width)?,
        },
        Form::Area(island) => Form::Area(Island {
            outline: all(&island.outline)?,
            holes: island.holes.iter().map(all).collect::<Option<_>>()?,
        }),
        // Nothing that is read has this form.
        Form::Around { .. } => return None,
    })
}

/// The forms that every file has: circles, rectangles, ovals and polygons.
fn standard(name: &str, sizes: &[f64], unit: f64) -> Option<Pieces> {
    let of = |at: usize| sizes.get(at).copied().filter(|size| *size >= 0.0);
    let nm = |value: f64| length(value * unit);
    let first = of(0)?;
    let (blob, hole) = match name {
        "C" => (Blob::dot(Point::default(), nm(first / 2.0)?), 1),
        "R" | "O" => {
            let (width, height) = (nm(first)?, nm(of(1)?)?);
            let radius = if name == "O" {
                width.min(height) / 2
            } else {
                0
            };
            let (x, y) = (width / 2 - radius, height / 2 - radius);
            let corners = [(-x, -y), (x, -y), (x, y), (-x, y)];
            let mut core = corners.map(|(x, y)| Point { x, y }).to_vec();
            if name == "O" {
                core = hull(core);
            }
            (Blob { core, radius }, 2)
        }
        _ => {
            let count = of(1)? as usize;
            if !(3..=12).contains(&count) {
                return None;
            }
            let turn = sizes.get(2).copied().unwrap_or(0.0);
            let corners = regular(count, 0.0, 0.0, first, turn).into_iter();
            let corners = corners.map(|(x, y)| {
                Some(Point {
                    x: nm(x)?,
                    y: nm(-y)?,
                })
            });
            (Blob::polygon(corners.collect::<Option<_>>()?), 3)
        }
    };
    let mut pieces = vec![(true, blob)];
    if let Some(width) = of(hole).filter(|width| *width > 0.0) {
        pieces.push((false, Blob::dot(Point::default(), nm(width / 2.0)?)));
    }
    Some(pieces)
}
