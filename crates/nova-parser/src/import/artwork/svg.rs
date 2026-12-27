//! Drawings in the format SVG.

use std::collections::{BTreeSet, HashMap};
use std::f64::consts::{PI, TAU};
use std::rc::Rc;

use roxmltree::{Document, Node};

use super::areas::Rule;
use super::lines::{Leg, Line, Matrix, Turn};
use super::{Figure, Paint, Sketched};
use crate::import::curves::Spot;
use crate::import::xml;

type Xml<'a> = Node<'a, 'a>;

/// How deep groups can be in groups.
const DEEPEST: usize = 64;

/// The size of a pixel in millimeters.
const PIXEL: f64 = 25.4 / 96.0;

/// The namespace in which Inkscape tells what its layers are.
const INKSCAPE: &str = "http://www.inkscape.org/namespaces/inkscape";
const XLINK: &str = "http://www.w3.org/1999/xlink";

pub(super) fn read(bytes: &[u8]) -> Result<Sketched, String> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        return Err("it is a packed SVG file; save it as a plain one".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "it is not written in UTF-8")?;
    let text = text.trim_start_matches('\u{feff}');
    let document = xml::parse(text)?;
    let root = document.root_element();
    if root.tag_name().name() != "svg" {
        return Err("this is not an SVG file".into());
    }
    let nodes = document.descendants();
    let named = nodes.filter_map(|node| Some((node.attribute("id")?, node)));
    let mut reader = Reader {
        named: named.collect(),
        sheet: StyleSheet::of(&document),
        drawing: Sketched::default(),
    };
    let place = page(root, &mut reader.drawing);
    reader.add_children(root, &place, &Look::default(), 0)?;
    Ok(reader.drawing)
}

/// Where the drawing is on its page, in millimeters.
fn page(root: Xml, drawing: &mut Sketched) -> Matrix {
    let size = |name| root.attribute(name).and_then(length);
    let view: Vec<f64> = numbers(root.attribute("viewBox").unwrap_or_default());
    let [x, y, width, height] = view[..] else {
        return Matrix::scaled(PIXEL, PIXEL);
    };
    if width <= 0.0 || height <= 0.0 {
        return Matrix::scaled(PIXEL, PIXEL);
    }
    let (across, down) = (size("width"), size("height"));
    if across.is_none() && down.is_none() {
        let note = "the file does not say how large it is; 96 of its steps are taken as an inch";
        drawing.notes.say(note);
    }
    let across = across.map(|size| size / width);
    let down = down.map(|size| size / height);
    let is_stretched = root.attribute("preserveAspectRatio").map(str::trim) == Some("none");
    let (across, down) = match (across, down) {
        (Some(across), Some(down)) if is_stretched => (across, down),
        (Some(across), Some(down)) => (across.min(down), across.min(down)),
        (Some(one), None) | (None, Some(one)) => (one, one),
        (None, None) => (PIXEL, PIXEL),
    };
    Matrix::scaled(across, down).after(&Matrix::moved(-x, -y))
}

/// A length in millimeters. One that is a part of something else is none.
fn length(text: &str) -> Option<f64> {
    let text = text.trim();
    let end = text.trim_end_matches(|letter: char| letter.is_ascii_alphabetic() || letter == '%');
    let number: f64 = end.trim().parse().ok()?;
    let unit = match text[end.len()..].to_ascii_lowercase().as_str() {
        "" | "px" => PIXEL,
        "mm" => 1.0,
        "cm" => 10.0,
        "in" => 25.4,
        "pt" => 25.4 / 72.0,
        "pc" => 25.4 / 6.0,
        "q" => 0.25,
        _ => return None,
    };
    (number > 0.0).then_some(number * unit)
}

/// The number of an attribute, in the steps of the drawing.
fn number(node: Xml, name: &str) -> f64 {
    node.attribute(name).and_then(steps).unwrap_or(0.0)
}

/// A length in the steps of the drawing.
fn steps(text: &str) -> Option<f64> {
    let text = text.trim();
    match text.trim_end_matches("px").parse::<f64>() {
        Ok(number) => Some(number),
        Err(_) => length(text).map(|size| size / PIXEL),
    }
}

/// The numbers of a list, as far as it can be read.
fn numbers(text: &str) -> Vec<f64> {
    let mut scan = Scan(text.as_bytes());
    std::iter::from_fn(|| scan.number()).collect()
}

/// How something is painted, as far as it matters here.
#[derive(Debug, Clone, PartialEq)]
struct Look {
    fill: Option<Paint>,
    pen: Option<Paint>,
    /// Whether these can be seen through altogether.
    is_fill_clear: bool,
    is_pen_clear: bool,
    /// In the steps of the drawing.
    width: f64,
    rule: Rule,
    is_hidden: bool,
    layer: Option<usize>,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            fill: Some(Paint::Ink),
            pen: None,
            is_fill_clear: false,
            is_pen_clear: false,
            width: 1.0,
            rule: Rule::NonZero,
            is_hidden: false,
            layer: None,
        }
    }
}

impl Look {
    fn set(&mut self, name: &str, value: &str) {
        let value = value.trim().trim_end_matches("!important").trim_end();
        match name {
            _ if value == "inherit" => {}
            "fill" => self.fill = paint(value),
            "stroke" => self.pen = paint(value),
            "stroke-width" => self.width = steps(value).unwrap_or(self.width),
            "fill-rule" => {
                self.rule = match value {
                    "evenodd" => Rule::EvenOdd,
                    _ => Rule::NonZero,
                }
            }
            "visibility" => self.is_hidden = value != "visible",
            "fill-opacity" => self.is_fill_clear = is_clear(value),
            "stroke-opacity" => self.is_pen_clear = is_clear(value),
            _ => {}
        }
    }
}

/// Whether nothing is seen with an opacity, such as `0.5` or `50%`.
fn is_clear(opacity: &str) -> bool {
    let number = opacity.trim().trim_end_matches('%').parse::<f64>();
    number.is_ok_and(|number| number <= 0.0)
}

/// How a color is seen on white.
fn paint(color: &str) -> Option<Paint> {
    let color = color.to_ascii_lowercase();
    if color == "none" || color == "transparent" {
        return None;
    }
    let is_white = match color.strip_prefix('#') {
        Some(digits) => {
            matches!(digits.len(), 3 | 4 | 6 | 8) && digits.bytes().all(|digit| digit == b'f')
        }
        None => {
            let plain: String = color.split_whitespace().collect();
            let whites = ["white", "rgb(255,255,255)", "rgb(100%,100%,100%)"];
            whites.contains(&plain.as_str())
        }
    };
    Some(if is_white { Paint::White } else { Paint::Ink })
}

/// How much it is to read a text, next to looking at one thing.
fn effort(text: &str) -> usize {
    1 + text.len() / 16
}

/// The settings of a style: names and values.
fn settings(style: &str) -> impl Iterator<Item = (&str, &str)> {
    let settings = style
        .split(';')
        .filter_map(|setting| setting.split_once(':'));
    settings.map(|(name, value)| (name.trim(), value.trim()))
}

/// The settings for many things at once.
#[derive(Debug, Default)]
struct StyleSheet {
    /// In the order in which they count.
    rules: Vec<Rc<str>>,
    /// Which ones are for `.class`, `#name`, the kind of a thing or `*`.
    named: HashMap<String, Vec<usize>>,
}

impl StyleSheet {
    fn of(document: &Document) -> StyleSheet {
        let mut rules: Vec<(String, Rc<str>)> = Vec::new();
        let nodes = document.descendants();
        let sheets = nodes.filter(|node| node.tag_name().name() == "style");
        for sheet in sheets {
            let texts = sheet.children().filter_map(|node| node.text());
            let text = without_remarks(&texts.collect::<String>());
            for rule in text.split('}') {
                let Some((names, settings)) = rule.split_once('{') else {
                    continue;
                };
                let settings: Rc<str> = settings.into();
                let names = names.split(',').map(|name| name.trim().to_string());
                rules.extend(names.map(|name| (name, Rc::clone(&settings))));
            }
        }
        // Later ones win, and so do those that are for fewer things.
        let weight = |name: &str| match name.as_bytes().first() {
            Some(b'#') => 2,
            Some(b'.') => 1,
            _ => 0,
        };
        rules.sort_by_key(|(name, _)| weight(name));
        let mut sheet = StyleSheet::default();
        for (name, settings) in rules {
            sheet.named.entry(name).or_default().push(sheet.rules.len());
            sheet.rules.push(settings);
        }
        sheet
    }

    /// The rules for one thing.
    fn for_node(&self, node: Xml) -> Vec<&str> {
        if self.rules.is_empty() {
            return Vec::new();
        }
        let classes = node.attribute("class").unwrap_or_default();
        let classes: BTreeSet<&str> = classes.split_whitespace().collect();
        let mut names = vec!["*".to_string(), node.tag_name().name().to_string()];
        names.extend(classes.iter().map(|class| format!(".{class}")));
        names.extend(node.attribute("id").map(|id| format!("#{id}")));
        let rules = names.iter().filter_map(|name| self.named.get(name));
        let mut rules: Vec<usize> = rules.flatten().copied().collect();
        rules.sort_unstable();
        rules.into_iter().map(|rule| &*self.rules[rule]).collect()
    }
}

fn without_remarks(text: &str) -> String {
    let mut rest = text;
    let mut kept = String::new();
    while let Some((before, after)) = rest.split_once("/*") {
        kept.push_str(before);
        rest = after.split_once("*/").map_or("", |(_, after)| after);
    }
    kept + rest
}

struct Reader<'a> {
    named: HashMap<&'a str, Xml<'a>>,
    sheet: StyleSheet,
    drawing: Sketched,
}

impl<'a> Reader<'a> {
    fn add_children(
        &mut self,
        node: Xml<'a>,
        place: &Matrix,
        look: &Look,
        depth: usize,
    ) -> Result<(), String> {
        for child in node.children() {
            self.drawing.visit(1)?;
            if child.is_element() {
                self.add(child, place, look, depth + 1)?;
            }
        }
        Ok(())
    }

    fn add(
        &mut self,
        node: Xml<'a>,
        place: &Matrix,
        look: &Look,
        depth: usize,
    ) -> Result<(), String> {
        if depth > DEEPEST {
            return Err("its groups are too deep in each other".into());
        }
        let texts = node.attributes().map(|one| one.value());
        let texts = texts.chain([node.tag_name().name()]);
        self.drawing.visit(texts.map(effort).sum())?;
        let rules = self.sheet.for_node(node);
        self.drawing
            .visit(rules.iter().copied().map(effort).sum())?;
        let mut look = look.clone();
        let mut is_shown = true;
        let attributes = node.attributes().filter(|one| one.namespace().is_none());
        let attributes = attributes.map(|one| (one.name(), one.value()));
        let rules = rules.into_iter().flat_map(settings);
        let own = settings(node.attribute("style").unwrap_or_default());
        for (name, value) in attributes.chain(rules).chain(own) {
            match name {
                "display" => is_shown &= value.trim() != "none",
                "opacity" => is_shown &= !is_clear(value),
                "clip-path" | "mask" if value.trim() != "none" => {
                    let note = "the file cuts some things off along others; they are taken whole";
                    self.drawing.notes.say(note);
                }
                _ => look.set(name, value),
            }
        }
        if !is_shown {
            return Ok(());
        }
        if node.attribute((INKSCAPE, "groupmode")) == Some("layer") {
            let name = node.attribute((INKSCAPE, "label"));
            let name = name.or(node.attribute("id")).unwrap_or("?");
            look.layer = Some(self.drawing.layer(name));
        }
        let own = node.attribute("transform").map(transform);
        let place = &own.map_or(*place, |own| place.after(&own));
        let at = |x, y| (number(node, x), number(node, y));
        let is_group = match node.tag_name().name() {
            "g" | "a" | "switch" => true,
            "svg" => {
                let (x, y) = at("x", "y");
                let place = place.after(&Matrix::moved(x, y));
                return self.add_children(node, &place, &look, depth);
            }
            "use" => return self.add_used(node, place, &look, depth),
            _ => false,
        };
        if is_group {
            return self.add_children(node, place, &look, depth);
        }
        let lines = match node.tag_name().name() {
            "path" => path(node.attribute("d").unwrap_or_default()),
            "line" => Line::through([at("x1", "y1"), at("x2", "y2")], false)
                .into_iter()
                .collect(),
            "polyline" | "polygon" => {
                let numbers = numbers(node.attribute("points").unwrap_or_default());
                let spots = numbers.as_chunks().0.iter().map(|[x, y]| (*x, *y));
                let is_closed = node.tag_name().name() == "polygon";
                Line::through(spots, is_closed).into_iter().collect()
            }
            "rect" => vec![rectangle(node)],
            "circle" => {
                let radius = number(node, "r");
                vec![Line::round(Turn::circle(at("cx", "cy"), radius, 0.0, TAU))]
            }
            "ellipse" => vec![Line::round(Turn {
                center: at("cx", "cy"),
                u: (number(node, "rx"), 0.0),
                v: (0.0, number(node, "ry")),
                start: 0.0,
                sweep: TAU,
            })],
            kind => {
                self.leave_out(kind);
                return Ok(());
            }
        };
        if look.is_hidden {
            return Ok(());
        }
        let width = look.width * place.growth();
        let lines = lines.iter().map(|line| line.placed(place));
        self.drawing.add(Figure {
            lines: lines.collect(),
            pen: (look.pen.filter(|_| !look.is_pen_clear)).map(|paint| (paint, Some(width))),
            fill: (look.fill.filter(|_| !look.is_fill_clear)).map(|paint| (paint, look.rule)),
            layer: look.layer,
        })
    }

    /// Adds something that is somewhere else in the file.
    fn add_used(
        &mut self,
        node: Xml<'a>,
        place: &Matrix,
        look: &Look,
        depth: usize,
    ) -> Result<(), String> {
        let link = node.attribute("href").or(node.attribute((XLINK, "href")));
        let used = link.and_then(|link| self.named.get(link.trim().strip_prefix('#')?));
        let Some(used) = used.copied() else {
            return Ok(());
        };
        let place = place.after(&Matrix::moved(number(node, "x"), number(node, "y")));
        match used.tag_name().name() {
            "symbol" => self.add_children(used, &place, look, depth),
            _ => self.add(used, &place, look, depth + 1),
        }
    }

    fn leave_out(&mut self, kind: &str) {
        let loss = match kind {
            "text" => (
                "text",
                "convert it to paths in the program that the file is from",
            ),
            "image" => ("picture", "only lines and areas can be taken over"),
            "foreignObject" => ("page", "only lines and areas can be taken over"),
            // What only others use, and what is said about the drawing.
            _ => return,
        };
        self.drawing.notes.left_out(loss);
    }
}

fn rectangle(node: Xml) -> Line {
    let (x, y) = (number(node, "x"), number(node, "y"));
    let (width, height) = (number(node, "width"), number(node, "height"));
    let radius = |name| node.attribute(name).and_then(steps);
    // One of them is for both if the other is not given.
    let across = radius("rx").or(radius("ry")).unwrap_or(0.0);
    let down = radius("ry").or(radius("rx")).unwrap_or(0.0);
    let (across, down) = (
        across.clamp(0.0, width.max(0.0) / 2.0),
        down.clamp(0.0, height.max(0.0) / 2.0),
    );
    let (right, bottom) = (x + width, y + height);
    let mut line = Line::from((x + across, y));
    line.is_closed = true;
    if width <= 0.0 || height <= 0.0 {
        return line;
    }
    let mut side = |to: Spot, center: Spot, start: f64| {
        line.legs.push(Leg::Straight(to));
        if across > 0.0 && down > 0.0 {
            line.legs.push(Leg::Round(Turn {
                center,
                u: (across, 0.0),
                v: (0.0, down),
                start,
                sweep: PI / 2.0,
            }));
        }
    };
    let (low, high) = (y + down, bottom - down);
    side((right - across, y), (right - across, low), -PI / 2.0);
    side((right, high), (right - across, high), 0.0);
    side((x + across, bottom), (x + across, high), PI / 2.0);
    side((x, low), (x + across, low), PI);
    line
}

/// What is written as `translate(4) rotate(30)`.
fn transform(text: &str) -> Matrix {
    let mut all = Matrix::NONE;
    for part in text.split(')') {
        let Some((name, values)) = part.split_once('(') else {
            continue;
        };
        let values = numbers(values);
        let value = |index: usize| values.get(index).copied();
        let name = name.trim_matches([',', ' ', '\t', '\r', '\n']);
        let one = match (name, value(0)) {
            (_, None) => continue,
            ("translate", Some(x)) => Matrix::moved(x, value(1).unwrap_or(0.0)),
            ("scale", Some(x)) => Matrix::scaled(x, value(1).unwrap_or(x)),
            ("rotate", Some(turn)) => {
                let (x, y) = (value(1).unwrap_or(0.0), value(2).unwrap_or(0.0));
                let back = Matrix::moved(-x, -y);
                Matrix::moved(x, y).after(&Matrix::turned(turn).after(&back))
            }
            ("skewX", Some(turn)) => Matrix([1.0, 0.0, turn.to_radians().tan(), 1.0, 0.0, 0.0]),
            ("skewY", Some(turn)) => Matrix([1.0, turn.to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
            ("matrix", _) => match values[..] {
                [a, b, c, d, e, f] => Matrix([a, b, c, d, e, f]),
                _ => continue,
            },
            _ => continue,
        };
        all = all.after(&one);
    }
    all
}

/// Reads numbers and letters one after another.
struct Scan<'t>(&'t [u8]);

impl Scan<'_> {
    fn skip_space(&mut self) {
        while let [b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | b',', rest @ ..] = self.0 {
            self.0 = rest;
        }
    }

    fn letter(&mut self) -> Option<u8> {
        self.skip_space();
        let (letter, rest) = self.0.split_first()?;
        letter.is_ascii_alphabetic().then(|| {
            self.0 = rest;
            *letter
        })
    }

    /// The next number, which can follow the one before without a space if it
    /// starts with a sign or has a second point.
    fn number(&mut self) -> Option<f64> {
        self.skip_space();
        let text = self.0;
        let digits = |from: usize| {
            let digits = text[from..].iter().take_while(|byte| byte.is_ascii_digit());
            from + digits.count()
        };
        let mut end = usize::from(matches!(text.first(), Some(b'+' | b'-')));
        end = digits(end);
        if text.get(end) == Some(&b'.') {
            end = digits(end + 1);
        }
        if matches!(text.get(end), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(text.get(end + 1), Some(b'+' | b'-')));
            let after = digits(end + 1 + sign);
            if after > end + 1 + sign {
                end = after;
            }
        }
        let number = std::str::from_utf8(&text[..end]).ok()?.parse().ok()?;
        self.0 = &text[end..];
        Some(number)
    }

    /// A yes or no, which is one digit even if another one follows.
    fn flag(&mut self) -> Option<bool> {
        self.skip_space();
        let (digit, rest) = self.0.split_first()?;
        matches!(digit, b'0' | b'1').then(|| {
            self.0 = rest;
            *digit == b'1'
        })
    }

    fn spot(&mut self) -> Option<Spot> {
        Some((self.number()?, self.number()?))
    }
}

/// The lines of a path, up to where something in it cannot be read, which is
/// what programs show of it.
fn path(text: &str) -> Vec<Line> {
    let mut path = Path::default();
    let mut scan = Scan(text.as_bytes());
    let mut letter = None;
    loop {
        // Without a new letter the last one goes on.
        let next = scan.letter();
        letter = match (next, letter) {
            (Some(next), _) => Some(next),
            // More spots after the first one of a line go on with it.
            (None, Some(b'M')) => Some(b'L'),
            (None, Some(b'm')) => Some(b'l'),
            (None, Some(b'z' | b'Z') | None) => break,
            (None, letter) => letter,
        };
        if letter
            .and_then(|letter| path.go(letter, &mut scan))
            .is_none()
        {
            break;
        }
    }
    path.lines.retain(|line| !line.legs.is_empty());
    path.lines
}

/// A path while it is read.
#[derive(Debug, Default)]
struct Path {
    lines: Vec<Line>,
    at: Spot,
    /// The control point before the last spot, for a curve that goes on
    /// smoothly, and whether that curve has two of them.
    pull: Option<(Spot, bool)>,
}

impl Path {
    /// Goes on as a letter says, once. Returns nothing if it cannot be read.
    fn go(&mut self, letter: u8, scan: &mut Scan) -> Option<()> {
        let from = self.at;
        let is_beside = letter.is_ascii_lowercase();
        let moved = |(x, y): Spot| match is_beside {
            true => (from.0 + x, from.1 + y),
            false => (x, y),
        };
        // Where the last curve would go on to.
        let mirrored = |pull: Option<(Spot, bool)>, is_double: bool| match pull {
            Some(((x, y), double)) if double == is_double => (2.0 * from.0 - x, 2.0 * from.1 - y),
            _ => from,
        };
        let mut pull = None;
        match letter.to_ascii_uppercase() {
            b'M' => {
                self.at = moved(scan.spot()?);
                self.lines.push(Line::from(self.at));
            }
            b'Z' => {
                let line = self.lines.last_mut()?;
                line.is_closed = true;
                self.at = line.start;
            }
            b'L' => {
                let to = moved(scan.spot()?);
                self.add(Leg::Straight(to), to);
            }
            b'H' => {
                let x = scan.number()?;
                let to = (if is_beside { from.0 + x } else { x }, from.1);
                self.add(Leg::Straight(to), to);
            }
            b'V' => {
                let y = scan.number()?;
                let to = (from.0, if is_beside { from.1 + y } else { y });
                self.add(Leg::Straight(to), to);
            }
            kind @ (b'C' | b'S') => {
                let first = match kind {
                    b'C' => moved(scan.spot()?),
                    _ => mirrored(self.pull, true),
                };
                let (second, to) = (moved(scan.spot()?), moved(scan.spot()?));
                self.add(Leg::Bent([first, second, to]), to);
                pull = Some((second, true));
            }
            kind @ (b'Q' | b'T') => {
                let middle = match kind {
                    b'Q' => moved(scan.spot()?),
                    _ => mirrored(self.pull, false),
                };
                let to = moved(scan.spot()?);
                // The same curve with two control points.
                let toward = |spot: Spot| {
                    let part = |from: f64, to: f64| from + (to - from) * 2.0 / 3.0;
                    (part(spot.0, middle.0), part(spot.1, middle.1))
                };
                self.add(Leg::Bent([toward(from), toward(to), to]), to);
                pull = Some((middle, false));
            }
            b'A' => {
                let radii = scan.spot()?;
                let turn = scan.number()?;
                let (is_large, is_right) = (scan.flag()?, scan.flag()?);
                let to = moved(scan.spot()?);
                let leg = arc(from, to, radii, turn, is_large, is_right);
                self.add(leg, to);
            }
            _ => return None,
        }
        self.pull = pull;
        Some(())
    }

    fn add(&mut self, leg: Leg, to: Spot) {
        // After its end, a closed line goes on as a new one from its start.
        if self.lines.last().is_none_or(|line| line.is_closed) {
            self.lines.push(Line::from(self.at));
        }
        if let Some(line) = self.lines.last_mut() {
            line.legs.push(leg);
        }
        self.at = to;
    }
}

/// The part of an ellipse between two spots, as the SVG standard finds it.
fn arc(from: Spot, to: Spot, radii: Spot, turn: f64, is_large: bool, is_right: bool) -> Leg {
    let (mut rx, mut ry) = (radii.0.abs(), radii.1.abs());
    if rx == 0.0 || ry == 0.0 || from == to {
        return Leg::Straight(to);
    }
    let (sin, cos) = turn.to_radians().sin_cos();
    let half = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    // Half of the way in the directions of the ellipse.
    let (x, y) = (cos * half.0 + sin * half.1, -sin * half.0 + cos * half.1);
    let need = (x / rx).powi(2) + (y / ry).powi(2);
    if need > 1.0 {
        // Too small to reach both.
        rx *= need.sqrt();
        ry *= need.sqrt();
    }
    let across = (rx * y).powi(2) + (ry * x).powi(2);
    let away = (((rx * ry).powi(2) - across) / across).max(0.0).sqrt();
    let away = if is_large == is_right { -away } else { away };
    let (cx, cy) = (away * rx * y / ry, -away * ry * x / rx);
    let center = (
        cos * cx - sin * cy + (from.0 + to.0) / 2.0,
        sin * cx + cos * cy + (from.1 + to.1) / 2.0,
    );
    let start = ((y - cy) / ry).atan2((x - cx) / rx);
    let end = ((-y - cy) / ry).atan2((-x - cx) / rx);
    let sweep = match is_right {
        true => (end - start).rem_euclid(TAU),
        false => -(start - end).rem_euclid(TAU),
    };
    Leg::Round(Turn {
        center,
        u: (cos * rx, sin * rx),
        v: (-sin * ry, cos * ry),
        start,
        sweep,
    })
}
