//! Drawings of CAD programs in the format DXF.
//!
//! A file is a list of pairs: a number that tells what follows, and a text.
//! `0` starts something new.

use std::collections::{HashMap, HashSet};
use std::f64::consts::TAU;

use super::areas::Rule;
use super::lines::{Leg, Line, Matrix, Turn};
use super::{Figure, Paint, Sketched};
use crate::import::curves::Spot;

/// How deep blocks can be in blocks.
const DEEPEST: usize = 16;

/// A line, a circle or the like, with everything that is said about it.
#[derive(Debug, Clone, PartialEq)]
struct Entity<'t> {
    kind: &'t str,
    pairs: Vec<(i32, &'t str)>,
}

impl<'t> Entity<'t> {
    /// How much it is to read it, next to looking at one thing.
    fn effort(&self) -> usize {
        let sizes = self.pairs.iter().map(|(_, text)| 1 + text.len());
        1 + sizes.sum::<usize>() / 16
    }

    fn text(&self, code: i32) -> Option<&'t str> {
        let mut pairs = self.pairs.iter();
        pairs.find(|(other, _)| *other == code).map(|pair| pair.1)
    }

    fn numbers(&self, code: i32) -> impl Iterator<Item = f64> {
        let pairs = self.pairs.iter().filter(move |pair| pair.0 == code);
        pairs.map(|(_, text)| text.parse().unwrap_or(f64::NAN))
    }

    fn number(&self, code: i32) -> Option<f64> {
        self.numbers(code).next()
    }

    fn whole(&self, code: i32) -> i64 {
        self.number(code).unwrap_or(0.0) as i64
    }

    /// The spot whose first number has the code.
    fn spot(&self, code: i32) -> Spot {
        let number = |code| self.number(code).unwrap_or(0.0);
        (number(code), number(code + 10))
    }

    fn spots(&self, code: i32) -> Vec<Spot> {
        self.numbers(code).zip(self.numbers(code + 10)).collect()
    }

    /// Whether it is drawn as seen from the back.
    fn is_from_behind(&self) -> bool {
        self.number(230).is_some_and(|z| z < 0.0)
    }
}

/// A drawing that is used in others.
#[derive(Debug, Default)]
struct Block<'t> {
    base: Spot,
    entities: Vec<Entity<'t>>,
}

/// The parts of a file.
#[derive(Debug, Default)]
struct File<'t> {
    /// The numbers of the unit of the drawing and of its kind of measures.
    unit: Option<i64>,
    /// The layers that are not shown.
    hidden: HashSet<&'t str>,
    blocks: HashMap<&'t str, Block<'t>>,
    entities: Vec<Entity<'t>>,
}

pub(super) fn read(bytes: &[u8]) -> Result<Sketched, String> {
    if bytes.starts_with(b"AutoCAD Binary DXF") {
        return Err("it is a binary DXF file; save it as text (ASCII)".into());
    }
    // Only names have other letters, in the code of the computer it is from.
    let text = String::from_utf8_lossy(bytes);
    let file = sections(&text)?;
    let mut drawing = Sketched::default();
    let unit = match file.unit.and_then(millimeters) {
        Some(unit) => unit,
        None => {
            let note = "the file does not say what its unit is; millimeters are taken";
            drawing.notes.say(note);
            1.0
        }
    };
    // In these files `y` grows upward.
    let place = Matrix::scaled(unit, -unit);
    let mut reader = Reader {
        file: &file,
        drawing,
    };
    reader.add_all(&file.entities, &place, None, 0)?;
    Ok(reader.drawing)
}

/// How many millimeters a unit is, by its number.
fn millimeters(unit: i64) -> Option<f64> {
    Some(match unit {
        1 => 25.4,
        2 => 304.8,
        4 => 1.0,
        5 => 10.0,
        6 => 1_000.0,
        8 => 25.4e-6,
        9 => 25.4e-3,
        10 => 914.4,
        11 => 1e-7,
        12 => 1e-6,
        13 => 1e-3,
        14 => 100.0,
        _ => return None,
    })
}

/// Takes a file apart.
fn sections(text: &str) -> Result<File<'_>, String> {
    let mut file = File::default();
    let mut section = "";
    let mut block: Option<(&str, Block)> = None;
    let mut is_in_dxf = false;
    for entity in entities(text)? {
        match (entity.kind, section) {
            ("SECTION", _) => {
                is_in_dxf = true;
                section = entity.text(2).unwrap_or_default();
                if section == "HEADER" {
                    file.unit = unit_of(&entity);
                }
            }
            ("ENDSEC" | "EOF", _) => section = "",
            ("LAYER", "TABLES") => {
                let is_off = entity.whole(62) < 0 || entity.whole(70) & 1 != 0;
                file.hidden.extend(entity.text(2).filter(|_| is_off));
            }
            ("BLOCK", "BLOCKS") => {
                let base = entity.spot(10);
                let entities = Vec::new();
                block = (entity.text(2)).map(|name| (name, Block { base, entities }));
            }
            ("ENDBLK", "BLOCKS") => file.blocks.extend(block.take()),
            (_, "BLOCKS") => {
                if let Some((_, block)) = &mut block {
                    block.entities.push(entity);
                }
            }
            (_, "ENTITIES") => file.entities.push(entity),
            _ => {}
        }
    }
    match is_in_dxf {
        true => Ok(file),
        false => Err("this is not a DXF file".into()),
    }
}

/// The unit that is given among the settings of a file, which all stand in
/// one row after the start of their section.
fn unit_of(header: &Entity) -> Option<i64> {
    let after = |name: &str| {
        let at = header.pairs.iter().position(|pair| *pair == (9, name))?;
        let (_, text) = header.pairs.get(at + 1)?;
        text.parse::<i64>().ok()
    };
    after("$INSUNITS").filter(|unit| *unit != 0)
}

fn entities(text: &str) -> Result<Vec<Entity<'_>>, String> {
    let mut lines = text.lines();
    let mut entities: Vec<Entity> = Vec::new();
    let mut number = 0;
    while let Some(code) = lines.next() {
        number += 2;
        let Some(value) = lines.next() else {
            // Some programs end the file with an empty line.
            if code.trim().is_empty() {
                break;
            }
            return Err(format!("line {}: the file ends too early", number - 1));
        };
        let code = code.trim_start_matches('\u{feff}').trim();
        let Ok(code) = code.parse::<i32>() else {
            let wrong = format!("line {}: a number is missing", number - 1);
            return Err(match entities.is_empty() {
                true => "this is not a DXF file".into(),
                false => wrong,
            });
        };
        let value = value.trim();
        match (code, entities.last_mut()) {
            (0, _) => entities.push(Entity {
                kind: value,
                pairs: Vec::new(),
            }),
            // Remarks.
            (999, _) => {}
            (_, Some(entity)) => entity.pairs.push((code, value)),
            (_, None) => return Err("this is not a DXF file".into()),
        }
    }
    Ok(entities)
}

struct Reader<'f, 't> {
    file: &'f File<'t>,
    drawing: Sketched,
}

impl<'t> Reader<'_, 't> {
    /// Adds what is drawn. `layer` is that of the block that it is in.
    fn add_all(
        &mut self,
        entities: &[Entity<'t>],
        place: &Matrix,
        layer: Option<&'t str>,
        depth: usize,
    ) -> Result<(), String> {
        let mut entities = entities.iter();
        while let Some(entity) = entities.next() {
            self.drawing.visit(entity.effort())?;
            // The corners of these follow as things of their own.
            let mut corners = Vec::new();
            if entity.kind == "POLYLINE" {
                let rest = entities.as_slice();
                let own = rest.iter().take_while(|next| next.kind == "VERTEX");
                corners.extend(own);
                let efforts = corners.iter().map(|corner| corner.effort());
                self.drawing.visit(efforts.sum())?;
                entities = rest[corners.len()..].iter();
            }
            let own = entity.text(8).unwrap_or("0");
            // What is on layer 0 of a block is on the layer that it is put on.
            let own = layer.filter(|_| own == "0").unwrap_or(own);
            self.drawing.visit(own.len() / 16)?;
            let is_on_paper = entity.whole(67) == 1;
            let is_seen = entity.whole(60) == 0 && !own.eq_ignore_ascii_case("defpoints");
            if is_on_paper || !is_seen {
                continue;
            }
            if self.file.hidden.contains(own) {
                let why = "they are on layers that are switched off";
                self.drawing.notes.left_out(("line or area", why));
                continue;
            }
            let mirror = Matrix::scaled(-1.0, 1.0);
            let flipped = match entity.is_from_behind() {
                true => place.after(&mirror),
                false => *place,
            };
            if entity.kind == "INSERT" {
                self.insert(entity, &flipped, own, depth)?;
                continue;
            }
            let (lines, place, is_filled) = match entity.kind {
                "LINE" => (line(entity), place, false),
                "SPLINE" => (spline(entity), place, false),
                "ELLIPSE" => (Some(ellipse(entity)), place, false),
                "CIRCLE" => (Some(circle(entity)), &flipped, false),
                "ARC" => (Some(arc(entity)), &flipped, false),
                "LWPOLYLINE" => (light_line(entity), &flipped, false),
                "POLYLINE" => (heavy_line(entity, &corners), &flipped, false),
                "SOLID" | "TRACE" => (solid(entity), &flipped, true),
                kind => {
                    self.leave_out(kind);
                    continue;
                }
            };
            let Some(line) = lines else {
                continue;
            };
            let layer = self.drawing.layer(own);
            // Numbers for widths are in hundredths of a millimeter.
            let thin = entity.number(370).map(|width| width / 100.0);
            let wide = entity.number(43).map(|width| width * place.growth());
            let width = wide.into_iter().chain(thin).find(|width| *width > 0.0);
            self.drawing.add(Figure {
                lines: vec![line.placed(place)],
                pen: (!is_filled).then_some((Paint::Ink, width)),
                fill: is_filled.then_some((Paint::Ink, Rule::EvenOdd)),
                layer: Some(layer),
            })?;
        }
        Ok(())
    }

    /// Adds a block where it is used, once or in rows.
    fn insert(
        &mut self,
        entity: &Entity<'t>,
        place: &Matrix,
        layer: &'t str,
        depth: usize,
    ) -> Result<(), String> {
        let file = self.file;
        let Some(block) = entity.text(2).and_then(|name| file.blocks.get(name)) else {
            return Ok(());
        };
        if depth >= DEEPEST {
            return Err("its blocks are too deep in each other".into());
        }
        let factor = |code| entity.number(code).unwrap_or(1.0);
        let count = |code| entity.number(code).unwrap_or(1.0).clamp(1.0, 1e4) as usize;
        let (columns, rows) = (count(70), count(71));
        let apart = (
            entity.number(44).unwrap_or(0.0),
            entity.number(45).unwrap_or(0.0),
        );
        let (x, y) = entity.spot(10);
        let turned = Matrix::moved(x, y).after(&Matrix::turned(entity.number(50).unwrap_or(0.0)));
        let own = Matrix::scaled(factor(41), factor(42))
            .after(&Matrix::moved(-block.base.0, -block.base.1));
        for number in 0..columns.saturating_mul(rows) {
            self.drawing.visit(1)?;
            let (row, column) = (number / columns, number % columns);
            let beside = Matrix::moved(column as f64 * apart.0, row as f64 * apart.1);
            let place = place.after(&turned).after(&beside).after(&own);
            self.add_all(&block.entities, &place, Some(layer), depth + 1)?;
        }
        Ok(())
    }

    fn leave_out(&mut self, kind: &str) {
        let as_lines = "convert it to lines in the program that the file is from";
        let loss = match kind {
            "TEXT" | "MTEXT" | "ATTRIB" => ("text", as_lines),
            "DIMENSION" | "LEADER" | "MULTILEADER" => ("dimension", "it is no part of the drawing"),
            "HATCH" => ("filled area", "only the lines around it are taken"),
            "IMAGE" | "OLE2FRAME" => ("picture", "only lines can be taken over"),
            "3DFACE" | "3DSOLID" | "BODY" | "REGION" | "MESH" | "SURFACE" => {
                ("solid", "only a flat drawing can be taken over")
            }
            "MLINE" | "HELIX" => ("line of a special kind", as_lines),
            // Ends of lists, single points, and windows on the drawing.
            _ => return,
        };
        self.drawing.notes.left_out(loss);
    }
}

fn line(entity: &Entity) -> Option<Line> {
    Line::through([entity.spot(10), entity.spot(11)], false)
}

fn circle(entity: &Entity) -> Line {
    let radius = entity.number(40).unwrap_or(0.0);
    Line::round(Turn::circle(entity.spot(10), radius, 0.0, TAU))
}

fn arc(entity: &Entity) -> Line {
    let angle = |code| entity.number(code).unwrap_or(0.0).to_radians();
    let radius = entity.number(40).unwrap_or(0.0);
    let start = angle(50);
    let sweep = sweep(start, angle(51));
    Line::round(Turn::circle(entity.spot(10), radius, start, sweep))
}

/// The way from one angle to another, counter-clockwise. It is a full turn if
/// they are the same.
fn sweep(start: f64, end: f64) -> f64 {
    let sweep = (end - start).rem_euclid(TAU);
    if sweep < 1e-9 { TAU } else { sweep }
}

fn ellipse(entity: &Entity) -> Line {
    let ratio = entity.number(40).unwrap_or(1.0);
    let u = entity.spot(11);
    // Seen from behind it goes around the other way.
    let side = if entity.is_from_behind() { -1.0 } else { 1.0 };
    let v = (-u.1 * ratio * side, u.0 * ratio * side);
    let start = entity.number(41).unwrap_or(0.0);
    let end = entity.number(42).unwrap_or(TAU);
    Line::round(Turn {
        center: entity.spot(10),
        u,
        v,
        start,
        sweep: sweep(start, end),
    })
}

/// The filled area between four corners, of which the last two are the other
/// way around.
fn solid(entity: &Entity) -> Option<Line> {
    let [a, b, c, d] = [10, 11, 12, 13].map(|code| entity.spot(code));
    let last = entity.number(13).map(|_| d);
    Line::through([a, b].into_iter().chain(last).chain([c]), true)
}

fn light_line(entity: &Entity) -> Option<Line> {
    // The bend after a corner is told only if there is one.
    let mut corners: Vec<(Spot, f64)> = Vec::new();
    for (code, text) in &entity.pairs {
        let number = || text.parse().unwrap_or(f64::NAN);
        match (code, corners.last_mut()) {
            (10, _) => corners.push(((number(), 0.0), 0.0)),
            (20, Some((spot, _))) => spot.1 = number(),
            (42, Some((_, bend))) => *bend = number(),
            _ => {}
        }
    }
    bent(&corners, entity.whole(70) & 1 != 0)
}

fn heavy_line(entity: &Entity, corners: &[&Entity]) -> Option<Line> {
    let kind = entity.whole(70);
    // Nets of lines in space.
    if kind & (16 | 64) != 0 {
        return None;
    }
    // Those that only pull at a smoothed line are not on it.
    let corners = corners.iter().filter(|corner| corner.whole(70) & 16 == 0);
    let corners = corners.map(|corner| (corner.spot(10), corner.number(42).unwrap_or(0.0)));
    bent(&corners.collect::<Vec<_>>(), kind & 1 != 0)
}

/// A line through corners. After each one follows how much the way to the
/// next is bent: the tangent of a quarter of its angle, counter-clockwise.
fn bent(corners: &[(Spot, f64)], is_closed: bool) -> Option<Line> {
    let mut line = Line::from(corners.first()?.0);
    line.is_closed = is_closed;
    let nexts = corners.iter().skip(1);
    let nexts = nexts.chain(corners.first().filter(|_| is_closed));
    for ((from, bend), (to, _)) in corners.iter().zip(nexts) {
        line.legs.push(bow(*from, *to, *bend));
    }
    Some(line)
}

fn bow(from: Spot, to: Spot, bend: f64) -> Leg {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    if bend.abs() < 1e-9 || (dx == 0.0 && dy == 0.0) {
        return Leg::Straight(to);
    }
    // How far the middle is to the left of the straight way, in its halves.
    let away = (1.0 - bend * bend) / (2.0 * bend);
    let center = (
        (from.0 + to.0) / 2.0 - dy / 2.0 * away,
        (from.1 + to.1) / 2.0 + dx / 2.0 * away,
    );
    let (x, y) = (from.0 - center.0, from.1 - center.1);
    let sweep = 4.0 * bend.atan();
    Leg::Round(Turn::circle(center, x.hypot(y), y.atan2(x), sweep))
}

/// A smooth curve through or near some spots.
fn spline(entity: &Entity) -> Option<Line> {
    let is_closed = entity.whole(70) & 1 != 0;
    let spots = entity.spots(10);
    if spots.is_empty() {
        return smoothed(&entity.spots(11), is_closed);
    }
    let degree = entity.whole(71).clamp(1, 10) as usize;
    let knots: Vec<f64> = entity.numbers(40).collect();
    let mut weights: Vec<f64> = entity.numbers(41).collect();
    let is_known = knots.len() == spots.len() + degree + 1
        && knots.is_sorted_by(|a, b| a <= b)
        && spots.len() > degree;
    if !is_known {
        return Line::through(spots, is_closed);
    }
    let is_plain = weights.windows(2).all(|two| two[0] == two[1]);
    weights.resize(spots.len(), 1.0);
    // Up to the third degree each part is a curve with two control points.
    let steps = if degree <= 3 && is_plain { 1 } else { 8 };
    let at = |span: usize, t: f64| spline_at(degree, &knots, &spots, &weights, span, t);

    let mut line: Option<Line> = None;
    for span in degree..spots.len() {
        let (from, to) = (knots[span], knots[span + 1]);
        if to <= from {
            continue;
        }
        for step in 0..steps {
            let part = |third: i32| {
                let part = (f64::from(step) + f64::from(third) / 3.0) / f64::from(steps);
                at(span, from + (to - from) * part)
            };
            let [a, b, c, d] = [0, 1, 2, 3].map(part);
            let line = line.get_or_insert_with(|| Line::from(a));
            line.legs.push(Leg::Bent(through_thirds([a, b, c, d])));
        }
    }
    line.map(|line| Line { is_closed, ..line })
}

/// The control points and the end of the curve that is at these spots at its
/// start, after a third, after two and at its end.
fn through_thirds([a, b, c, d]: [Spot; 4]) -> [Spot; 3] {
    let first = |a: f64, b: f64, c: f64, d: f64| (-5.0 * a + 18.0 * b - 9.0 * c + 2.0 * d) / 6.0;
    let second = |a: f64, b: f64, c: f64, d: f64| (2.0 * a - 9.0 * b + 18.0 * c - 5.0 * d) / 6.0;
    [
        (first(a.0, b.0, c.0, d.0), first(a.1, b.1, c.1, d.1)),
        (second(a.0, b.0, c.0, d.0), second(a.1, b.1, c.1, d.1)),
        d,
    ]
}

/// The spot of a spline at `t`, which is between the knots `span` and the next.
fn spline_at(
    degree: usize,
    knots: &[f64],
    spots: &[Spot],
    weights: &[f64],
    span: usize,
    t: f64,
) -> Spot {
    // Each spot with its weight, and in the end the one that is looked for.
    let mut near: Vec<[f64; 3]> = (0..=degree)
        .map(|index| {
            let at = span - degree + index;
            let weight = weights[at];
            [spots[at].0 * weight, spots[at].1 * weight, weight]
        })
        .collect();
    for round in 1..=degree {
        for index in (round..=degree).rev() {
            let low = knots[span - degree + index];
            let high = knots[span + 1 + index - round];
            let part = if high > low {
                (t - low) / (high - low)
            } else {
                0.0
            };
            for axis in 0..3 {
                near[index][axis] = near[index - 1][axis] * (1.0 - part) + near[index][axis] * part;
            }
        }
    }
    let [x, y, weight] = near[degree];
    (x / weight, y / weight)
}

/// A smooth curve through all of the spots.
fn smoothed(spots: &[Spot], is_closed: bool) -> Option<Line> {
    let count = spots.len();
    let mut line = Line::from(*spots.first()?);
    line.is_closed = is_closed;
    // The spot before the first and the one after the last.
    let near = |index: usize, back: bool| match (index, back) {
        (0, true) if is_closed => spots[count - 1],
        (0, true) => spots[0],
        (index, true) => spots[index - 1],
        (index, false) if index + 1 < count => spots[index + 1],
        _ if is_closed => spots[0],
        _ => spots[count - 1],
    };
    let pull = |index: usize, side: f64| {
        let (before, after) = (near(index, true), near(index, false));
        let (x, y) = spots[index];
        (
            x + side * (after.0 - before.0) / 6.0,
            y + side * (after.1 - before.1) / 6.0,
        )
    };
    let pieces = if is_closed { count } else { count - 1 };
    for from in 0..pieces {
        let to = (from + 1) % count;
        let leg = Leg::Bent([pull(from, 1.0), pull(to, -1.0), spots[to]]);
        line.legs.push(leg);
    }
    Some(line)
}
