//! Reading Excellon files with places to drill and to mill.

use std::collections::{BTreeSet, HashMap};

use nova_core::Point;

use super::{
    Allowance, Digits, INCH, MM, Plot, PlotKind, Plotted, ReadError, TOO_MUCH, kind_of, length,
    weight, words,
};
use crate::Blob;
use crate::fab::Form;

struct Reader<'a> {
    unit: f64,
    digits: Digits,
    is_relative: bool,
    /// The widths of the tools.
    tools: HashMap<u32, i64>,
    /// The one that is taken, and how wide it is.
    tool: Option<i64>,
    /// Where it is, with `y` growing upward.
    at: (f64, f64),
    is_head: bool,
    /// Whether what follows is milled and not drilled.
    is_route: bool,
    /// What is milled, while the tool is down.
    line: Option<Vec<Point>>,
    pieces: Vec<Plotted>,
    /// How much may still be made.
    allowance: &'a Allowance,
    is_plated: Option<bool>,
    kind: Option<PlotKind>,
    notes: BTreeSet<String>,
}

pub(super) fn read(text: &str, allowance: &Allowance) -> Result<Plot, ReadError> {
    let mut reader = Reader {
        unit: MM,
        digits: Digits {
            whole: 3,
            part: 3,
            is_open: false,
        },
        is_relative: false,
        tools: HashMap::new(),
        tool: None,
        at: (0.0, 0.0),
        is_head: true,
        is_route: false,
        line: None,
        pieces: Vec::new(),
        allowance,
        is_plated: None,
        kind: None,
        notes: BTreeSet::new(),
    };
    for (number, line) in text.lines().enumerate() {
        let is_end = reader.line(line.trim()).map_err(|what| ReadError {
            line: number + 1,
            what,
        })?;
        if is_end {
            break;
        }
    }
    reader.lift().map_err(|what| ReadError {
        line: text.lines().count(),
        what,
    })?;
    let kind = PlotKind::Drill {
        is_plated: reader.is_plated,
        span: None,
    };
    Ok(Plot {
        kind: reader.kind.unwrap_or(kind),
        pieces: reader.pieces,
        notes: reader.notes.into_iter().collect(),
    })
}

impl Reader<'_> {
    /// Reads a line. Returns whether it is the end.
    fn line(&mut self, line: &str) -> Result<bool, String> {
        if let Some(comment) = line.strip_prefix(';') {
            self.comment(comment.trim());
            return Ok(false);
        }
        let wrong = || format!("{line} makes no sense");
        match line {
            "" | "M48" => return Ok(false),
            "%" | "M95" => {
                self.is_head = false;
                return Ok(false);
            }
            "M30" | "M00" => return Ok(true),
            _ => {}
        }
        if line.starts_with("INCH") || line.starts_with("METRIC") {
            self.units(line);
            return Ok(false);
        }
        if line.starts_with('T') {
            self.tool(line).ok_or_else(wrong)??;
            return Ok(false);
        }
        if self.is_head {
            match line {
                "M71" => self.unit = MM,
                "M72" => self.unit = INCH,
                _ => {}
            }
            return Ok(false);
        }
        // `X1Y1G85X2Y2` is a slot from the one to the other.
        if let Some((from, to)) = line.split_once("G85") {
            let from = self.go(from)?;
            let to = self.go(to)?;
            let width = self.width()?;
            let points = vec![from, to];
            self.add(Form::Line { points, width })?;
            return Ok(false);
        }
        if let Some(rest) = line.strip_prefix('R') {
            return self.again(rest).map(|()| false);
        }
        let mut has_place = false;
        for (letter, number) in words(line) {
            match (letter, number.parse::<u32>().unwrap_or(u32::MAX)) {
                ('G', 0) => {
                    self.lift()?;
                    self.is_route = true;
                }
                ('G', 1) => {}
                ('G', 2 | 3) => {
                    let note = "rounded slots are shown straight";
                    self.notes.insert(note.to_string());
                }
                ('G', 5 | 81) => {
                    self.lift()?;
                    self.is_route = false;
                }
                ('G', 90) => self.is_relative = false,
                ('G', 91) => self.is_relative = true,
                ('M', 15) => self.line = Some(vec![self.point()?]),
                ('M', 16 | 17) => self.lift()?,
                ('M', 71) => self.unit = MM,
                ('M', 72) => self.unit = INCH,
                ('X' | 'Y', _) => has_place = true,
                // What belongs to those that are known, or to the machine.
                ('G' | 'M' | 'A' | 'I' | 'J' | 'F' | 'S' | 'N', _) => {}
                _ => return Err(wrong()),
            }
        }
        if has_place {
            let at = self.go(line)?;
            match &mut self.line {
                Some(line) => line.push(at),
                None if self.is_route => {}
                None => self.drill(at)?,
            }
        }
        Ok(false)
    }

    fn comment(&mut self, text: &str) {
        if let Some(function) = text.strip_prefix("#@! TF.FileFunction,") {
            self.kind = kind_of(function);
        } else if let Some(format) = text.strip_prefix("FILE_FORMAT=") {
            let numbers = format.split_once(':');
            let numbers = numbers.and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
            if let Some((whole, part)) = numbers.filter(|(a, b)| a + b < 15) {
                (self.digits.whole, self.digits.part) = (whole, part);
            }
        } else if let Some(kind) = text.strip_prefix("TYPE=") {
            self.is_plated = match kind {
                "PLATED" => Some(true),
                "NON_PLATED" => Some(false),
                _ => None,
            };
        }
    }

    /// `METRIC,LZ,000.000`
    fn units(&mut self, line: &str) {
        let is_metric = line.starts_with("METRIC");
        let (unit, whole, part) = if is_metric { (MM, 3, 3) } else { (INCH, 2, 4) };
        self.unit = unit;
        (self.digits.whole, self.digits.part) = (whole, part);
        for word in line.split(',').skip(1) {
            match word.trim() {
                // Which zeros are there, and not which are left out.
                "LZ" => self.digits.is_open = true,
                "TZ" => self.digits.is_open = false,
                word if word.bytes().all(|b| matches!(b, b'0' | b'.')) => {
                    if let Some((whole, part)) = word.split_once('.') {
                        (self.digits.whole, self.digits.part) = (whole.len(), part.len());
                    }
                }
                _ => {}
            }
        }
    }

    /// Defines a tool with `T1C0.8`, or takes it with `T1`.
    fn tool(&mut self, line: &str) -> Option<Result<(), String>> {
        let mut parts = words(line);
        let number: u32 = parts.next()?.1.parse().ok()?;
        let width = parts.find(|(letter, _)| *letter == 'C');
        if let Some((_, width)) = width {
            let width = length(width.parse::<f64>().ok()? * self.unit)?;
            self.tools.insert(number, width);
        }
        if self.is_head {
            return Some(Ok(()));
        }
        if let Err(error) = self.lift() {
            return Some(Err(error));
        }
        self.tool = self.tools.get(&number).copied();
        // `T0` puts the last one away.
        Some(match number == 0 || self.tool.is_some() {
            true => Ok(()),
            false => Err(format!("the tool T{number} is not defined")),
        })
    }

    fn width(&self) -> Result<i64, String> {
        (self.tool).ok_or_else(|| "no tool was taken".to_string())
    }

    /// Goes to the place that a line says.
    fn go(&mut self, line: &str) -> Result<Point, String> {
        for (letter, number) in words(line) {
            let at = match letter {
                'X' => &mut self.at.0,
                'Y' => &mut self.at.1,
                _ => continue,
            };
            let value = self.digits.read(number);
            let value = value.ok_or_else(|| format!("{line} makes no sense"))? * self.unit;
            *at = if self.is_relative { *at + value } else { value };
        }
        self.point()
    }

    fn point(&self) -> Result<Point, String> {
        let point = length(self.at.0).zip(length(-self.at.1));
        let (x, y) = point.ok_or("this place is too far away")?;
        Ok(Point { x, y })
    }

    fn drill(&mut self, at: Point) -> Result<(), String> {
        let width = self.width()?;
        self.add(Form::Flash(Blob::dot(at, width / 2)))
    }

    /// `R5X1.0`: so many more, each so far from the last one.
    fn again(&mut self, text: &str) -> Result<(), String> {
        let wrong = || format!("R{text} makes no sense");
        let end = text.find(['X', 'Y']).ok_or_else(wrong)?;
        let count: usize = text[..end].parse().map_err(|_| wrong())?;
        let is_relative = std::mem::replace(&mut self.is_relative, true);
        for _ in 0..count {
            let at = self.go(&text[end..])?;
            self.drill(at)?;
        }
        self.is_relative = is_relative;
        Ok(())
    }

    /// Lifts the tool. What was milled is complete then.
    fn lift(&mut self) -> Result<(), String> {
        if let Some(points) = self.line.take()
            && let Some(width) = self.tool
        {
            self.add(Form::Line { points, width })?;
        }
        Ok(())
    }

    fn add(&mut self, form: Form) -> Result<(), String> {
        let is_clear = false;
        if !self.allowance.spend(weight(&form)) {
            return Err(TOO_MUCH.to_string());
        }
        self.pieces.push(Plotted { form, is_clear });
        Ok(())
    }
}
