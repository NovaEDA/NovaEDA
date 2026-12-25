//! Writing pictures in the Gerber format, with the attributes of its second
//! extension that say what everything is.

use std::collections::HashMap;
use std::fmt::Write;

use nova_core::{Arc, Contour, Layer, Point, Side};

use super::{Fabrication, Form, Picture, Role, Sheet, decimal, layer_number, one_line, side_name};
use crate::Blob;

/// The most corners that a pad can have.
const MOST_CORNERS: usize = 4_000;

/// What the name of a file ends with. The last part is the one that is used
/// for that layer since Protel.
pub(super) fn file_end(sheet: Sheet, layers: usize) -> String {
    let of = |what: &str, side: Side, top: &str, bottom: &str| {
        let end = match side {
            Side::Top => top,
            Side::Bottom => bottom,
        };
        format!("{what}-{}.{end}", side_name(side))
    };
    match sheet {
        Sheet::Copper(Layer::Top) => of("copper", Side::Top, "gtl", ""),
        Sheet::Copper(Layer::Bottom) => of("copper", Side::Bottom, "", "gbl"),
        Sheet::Copper(layer) => {
            let number = layer_number(layer, layers);
            format!("copper-inner{number}.g{number}")
        }
        Sheet::Mask(side) => of("mask", side, "gts", "gbs"),
        Sheet::Paste(side) => of("paste", side, "gtp", "gbp"),
        Sheet::Ink(side) => of("print", side, "gto", "gbo"),
        Sheet::Edge => "outline.gko".to_string(),
    }
}

/// What a picture is of, in the words of the format, and whether what is drawn
/// is there or missing on the board.
fn file_function(sheet: Sheet, layers: usize) -> (String, &'static str) {
    let side_word = |side: Side| match side {
        Side::Top => "Top",
        Side::Bottom => "Bot",
    };
    match sheet {
        Sheet::Copper(layer) => {
            let place = layer.side().map_or("Inr", side_word);
            let number = layer_number(layer, layers) + 1;
            (format!("Copper,L{number},{place}"), "Positive")
        }
        Sheet::Mask(side) => (format!("Soldermask,{}", side_word(side)), "Negative"),
        Sheet::Paste(side) => (format!("Paste,{}", side_word(side)), "Positive"),
        Sheet::Ink(side) => (format!("Legend,{}", side_word(side)), "Positive"),
        Sheet::Edge => ("Profile,NP".to_string(), "Positive"),
    }
}

fn aperture_function(sheet: Sheet, role: Role) -> &'static str {
    match (sheet, role) {
        (Sheet::Edge, _) => "Profile",
        (Sheet::Copper(_), Role::Zone | Role::Track) => "Conductor",
        (Sheet::Copper(_), Role::Drawing) => "NonConductor",
        (Sheet::Copper(_), Role::Via) => "ViaPad",
        (Sheet::Copper(_), Role::ThruPad) => "ComponentPad",
        (Sheet::Copper(_), Role::SmdPad) => "SMDPad,CuDef",
        _ => "Material",
    }
}

pub(super) fn gerber(fab: &Fabrication, picture: &Picture) -> String {
    let mut writer = Writer::default();
    let is_copper = matches!(picture.sheet, Sheet::Copper(_));
    for piece in &picture.pieces {
        if piece.is_clear != writer.is_clear {
            writer.is_clear = piece.is_clear;
            let word = if piece.is_clear { "C" } else { "D" };
            _ = writeln!(writer.body, "%LP{word}*%");
        }
        if is_copper {
            let land = piece.owner.and_then(|owner| fab.land(owner));
            let net = match piece.net {
                Some(net) => escaped(&fab.nets[net as usize]),
                None if land.is_some() => "N/C".to_string(),
                None => String::new(),
            };
            let pad = land.map(|(part, number)| (escaped(part), escaped(number)));
            writer.about(net, pad);
        }
        let function = aperture_function(picture.sheet, piece.role);
        writer.form(&piece.form, function);
    }

    let (function, polarity) = file_function(picture.sheet, fab.layers);
    let version = env!("CARGO_PKG_VERSION");
    let Writer { tools, body, .. } = writer;
    format!(
        "%TF.GenerationSoftware,Nova,Nova Layout,{version}*%\n\
         %TF.SameCoordinates,Original*%\n\
         %TF.Part,Single*%\n\
         %TF.FileFunction,{function}*%\n\
         %TF.FilePolarity,{polarity}*%\n\
         %FSLAX46Y46*%\n%MOMM*%\n%LPD*%\nG01*\nG75*\n\
         {tools}%TD*%\n{body}M02*\n"
    )
}

/// A name without the characters that mean something in the file.
fn escaped(name: &str) -> String {
    let mut text = String::with_capacity(name.len());
    let mut units = [0; 2];
    for letter in name.chars() {
        match letter {
            '%' | '*' | ',' | '\\' => _ = write!(text, "\\u{:04X}", u32::from(letter)),
            ' '..='~' => text.push(letter),
            _ => {
                for unit in letter.encode_utf16(&mut units) {
                    _ = write!(text, "\\u{unit:04X}");
                }
            }
        }
    }
    text
}

#[derive(Default)]
struct Writer {
    /// The numbers of the apertures by their form around their middle.
    known: HashMap<(Blob, &'static str), usize>,
    /// Their definitions, and the function that the last one of them has.
    tools: String,
    function: Option<&'static str>,
    /// What is drawn.
    body: String,
    tool: Option<usize>,
    is_clear: bool,
    net: Option<String>,
    pad: Option<(String, String)>,
    /// The function of areas.
    area: Option<&'static str>,
}

impl Writer {
    /// Says what the next pieces are of.
    fn about(&mut self, net: String, pad: Option<(String, String)>) {
        let body = &mut self.body;
        if self.pad != pad {
            _ = match &pad {
                Some((part, number)) => {
                    writeln!(body, "%TO.C,{part}*%\n%TO.P,{part},{number}*%")
                }
                None => writeln!(body, "%TD.C*%\n%TD.P*%"),
            };
            self.pad = pad;
        }
        if self.net.as_ref() != Some(&net) {
            _ = writeln!(body, "%TO.N,{net}*%");
            self.net = Some(net);
        }
    }

    fn form(&mut self, form: &Form, function: &'static str) {
        match form {
            Form::Flash(blob) if blob.core.len() > MOST_CORNERS => {
                self.outline(&blob.core, function);
            }
            Form::Flash(blob) => {
                if blob.radius <= 0 && blob.core.len() < 3 {
                    return;
                }
                let at = blob.middle();
                self.take(blob, at, function);
                _ = writeln!(self.body, "{}D03*", place(at));
            }
            Form::Line { points, width } => {
                self.pen(*width, function);
                let Some((first, rest)) = points.split_first() else {
                    return;
                };
                if rest.is_empty() {
                    _ = writeln!(self.body, "{}D03*", place(*first));
                    return;
                }
                _ = writeln!(self.body, "{}D02*", place(*first));
                for point in rest {
                    _ = writeln!(self.body, "{}D01*", place(*point));
                }
            }
            Form::Area(island) => self.outline(&one_line(island), function),
            Form::Around { contour, width } => {
                self.pen(*width, function);
                self.around(contour);
            }
        }
    }

    /// A filled area.
    fn outline(&mut self, line: &[Point], function: &'static str) {
        let Some((first, rest)) = line.split_first() else {
            return;
        };
        if self.area != Some(function) {
            _ = writeln!(self.body, "%TA.AperFunction,{function}*%");
            self.area = Some(function);
        }
        _ = writeln!(self.body, "G36*\n{}D02*", place(*first));
        for point in rest.iter().chain([first]) {
            _ = writeln!(self.body, "{}D01*", place(*point));
        }
        self.body += "G37*\n";
    }

    fn around(&mut self, contour: &Contour) {
        let corners = &contour.corners;
        let Some(first) = corners.first() else {
            return;
        };
        _ = writeln!(self.body, "{}D02*", place(first.at));
        let mut way = "G01";
        for (index, corner) in corners.iter().enumerate() {
            let next = corners[(index + 1) % corners.len()].at;
            let arc = corner
                .over
                .and_then(|over| Arc::through(corner.at, over, next));
            // The angles of an arc grow clockwise.
            let own = match &arc {
                None => "G01",
                Some(arc) if arc.sweep > 0.0 => "G02",
                Some(_) => "G03",
            };
            if way != own {
                _ = writeln!(self.body, "{own}*");
                way = own;
            }
            let middle = arc.map(|arc| {
                let x = arc.center.0 - corner.at.x as f64;
                let y = corner.at.y as f64 - arc.center.1;
                format!("I{}J{}", x.round() as i64, y.round() as i64)
            });
            let middle = middle.unwrap_or_default();
            _ = writeln!(self.body, "{}{middle}D01*", place(next));
        }
        if way != "G01" {
            self.body += "G01*\n";
        }
    }

    /// Takes a round pen.
    fn pen(&mut self, width: i64, function: &'static str) {
        let dot = Blob::dot(Point::default(), width / 2);
        self.take(&dot, Point::default(), function);
    }

    /// Takes the aperture that has this form if its middle is at `at`.
    fn take(&mut self, blob: &Blob, at: Point, function: &'static str) {
        let around = Blob {
            core: (blob.core.iter())
                .map(|point| Point {
                    x: point.x - at.x,
                    y: point.y - at.y,
                })
                .collect(),
            radius: blob.radius,
        };
        let next = self.known.len() + 10;
        let number = *(self.known.entry((around.clone(), function))).or_insert(next);
        if number == next {
            if self.function != Some(function) {
                _ = writeln!(self.tools, "%TA.AperFunction,{function}*%");
                self.function = Some(function);
            }
            define(&mut self.tools, &around, number);
        }
        if self.tool != Some(number) {
            _ = writeln!(self.body, "D{number}*");
            self.tool = Some(number);
        }
    }
}

/// `X1000000Y-2000000`. The format has `y` grow upward.
fn place(point: Point) -> String {
    format!("X{}Y{}", point.x, point.y.saturating_neg())
}

/// Writes the definition of an aperture.
fn define(tools: &mut String, blob: &Blob, number: usize) {
    let mm = |length: i64| decimal(length, 0);
    let wide = 2 * blob.radius;
    match blob.core[..] {
        [_] => {
            _ = writeln!(tools, "%ADD{number}C,{}*%", mm(wide));
            return;
        }
        [a, b] if a.x == b.x || a.y == b.y => {
            let (width, height) = ((a.x - b.x).abs() + wide, (a.y - b.y).abs() + wide);
            _ = writeln!(tools, "%ADD{number}O,{}X{}*%", mm(width), mm(height));
            return;
        }
        [a, b, c, d] if blob.radius == 0 => {
            let lies = a.y == b.y && b.x == c.x && c.y == d.y && d.x == a.x;
            let stands = a.x == b.x && b.y == c.y && c.x == d.x && d.y == a.y;
            if lies || stands {
                let (width, height) = ((a.x - c.x).abs(), (a.y - c.y).abs());
                _ = writeln!(tools, "%ADD{number}R,{}X{}*%", mm(width), mm(height));
                return;
            }
        }
        _ => {}
    }
    let point = |point: &Point| format!("{},{}", mm(point.x), mm(point.y.saturating_neg()));
    _ = write!(tools, "%AMForm{number}*");
    if let [first, .., last] = &blob.core[..]
        && blob.core.len() > 2
    {
        let is_closed = first == last;
        let count = blob.core.len() - usize::from(is_closed);
        _ = write!(tools, "\n4,1,{count}");
        for corner in blob.core[..count].iter().chain([first]) {
            _ = write!(tools, ",\n{}", point(corner));
        }
        *tools += ",0*";
    }
    if blob.radius > 0 {
        for (from, to) in blob.sides().filter(|(from, to)| from != to) {
            let (from, to) = (point(&from), point(&to));
            _ = write!(tools, "\n20,1,{},{from},{to},0*", mm(wide));
        }
        for corner in &blob.core {
            _ = write!(tools, "\n1,1,{},{}*", mm(wide), point(corner));
        }
    }
    _ = writeln!(tools, "%\n%ADD{number}Form{number}*%");
}
