//! Reading `.brd` boards.

use std::collections::{BTreeSet, HashMap};

use nova_core::{
    Barred, Board, Caption, Dimension, Drawing, Hatch, Id, Ink, InkShape, Joint, Keepout, Layer,
    Measure, Part, Plane, Point, Side, Text, Track, Via, Zone,
};

use super::library::{Libraries, hole};
use super::rules::{self, DesignRules};
use super::{
    Wrong, Xml, children, curve, is_filled, members, number, optional, placed_text, rotation, spot,
    text, without_bars,
};
use crate::import::build::board::{Footprints, add_tracks, caption, cut};
use crate::import::build::schematic::upward_point;
use crate::import::build::{
    ARROW, EMPTY_ZONE, FRAME, Ids, MASK_DRAWING, NOT_FITTED, Notes, clean, clean_number, length,
};
use crate::import::curves::Curve;

pub(super) fn read(
    node: Xml,
    board: &mut Board,
    footprints: &mut Footprints,
    notes: &mut Notes,
    is_alone: bool,
) -> Result<(), Wrong> {
    let design = DesignRules::new(node);
    rules::read(node, &design, &mut board.rules)?;

    // The layers inside have gaps between their numbers.
    let of_signals = members(node, "signals", "signal").flat_map(|signal| signal.children());
    let used = of_signals.filter_map(|node| node.attribute("layer")?.parse().ok());
    let used = used.filter(|number| (1..=16).contains(number));
    let mut layers: BTreeSet<u8> = design.layers().into_iter().chain(used).collect();
    layers.extend([1, 16]);
    board.layers = layers.len() as u8;

    let mut reader = Reader {
        libraries: Libraries::new(node),
        design,
        layers: Layers(layers.into_iter().collect()),
        board,
        footprints,
        notes,
        ids: Ids::default(),
        parts: HashMap::new(),
        is_alone,
    };
    let mut edges: Vec<Curve> = Vec::new();
    for node in children(node, "plain").flat_map(|plain| plain.children()) {
        reader.plain(node, &mut edges)?;
    }
    cut(reader.board, &mut reader.ids, &edges, reader.notes);
    for node in members(node, "elements", "element") {
        reader.part(node)?;
    }
    for signal in members(node, "signals", "signal") {
        reader.signal(signal)?;
    }
    Ok(())
}

struct Reader<'a, 'b> {
    libraries: Libraries<'a>,
    design: DesignRules<'a>,
    layers: Layers,
    board: &'b mut Board,
    footprints: &'b mut Footprints,
    notes: &'b mut Notes,
    ids: Ids,
    /// The parts by the names of their elements.
    parts: HashMap<&'a str, Id>,
    /// Whether there is no schematic.
    is_alone: bool,
}

/// The numbers of the layers of copper from the front to the back.
struct Layers(Vec<u8>);

impl Layers {
    /// The layer of copper with this number, if it is one.
    fn find(&self, number: &str) -> Option<Layer> {
        match number.trim().parse().ok()? {
            1 => Some(Layer::Top),
            16 => Some(Layer::Bottom),
            number => {
                let index = self.0.iter().position(|known| *known == number)?;
                Some(Layer::Inner(index as u8))
            }
        }
    }
}

impl<'a> Reader<'a, '_> {
    /// Reads something that belongs to no part and no signal.
    fn plain(&mut self, node: Xml<'a>, edges: &mut Vec<Curve>) -> Result<(), Wrong> {
        let kind = node.tag_name().name();
        if kind == "hole" {
            self.board.holes.insert(self.ids.take(None), hole(node)?);
            return Ok(());
        }
        let Some(number) = node.attribute("layer") else {
            if !kind.is_empty() {
                self.notes.left_out(FRAME);
            }
            return Ok(());
        };
        let line = curve(node)?.map(Curve::downward);
        let barred: &[Barred] = match number {
            "20" => {
                edges.extend(line);
                return Ok(());
            }
            "39" | "40" => &[Barred::Parts],
            "41" | "42" => &[Barred::Tracks, Barred::Fill],
            "43" => &[Barred::Vias],
            _ => &[],
        };
        if !barred.is_empty() {
            let layers = match number {
                "39" | "41" => [Layer::Top].into(),
                "40" | "42" => [Layer::Bottom].into(),
                _ => self.board.copper().collect(),
            };
            match line.and_then(|line| line.contour()) {
                Some(contour) => {
                    let keepout = Keepout {
                        contour,
                        layers,
                        barred: barred.iter().copied().collect(),
                        ..Keepout::default()
                    };
                    self.board.keepouts.insert(self.ids.take(None), keepout);
                }
                None => self
                    .notes
                    .left_out(("line of a keepout", "in a Nova board these are areas")),
            }
            return Ok(());
        }

        let plane = match number {
            "21" | "25" | "27" => Plane::Ink(Side::Top),
            "22" | "26" | "28" => Plane::Ink(Side::Bottom),
            "29" | "30" | "31" | "32" | "35" | "36" => {
                self.notes.left_out(MASK_DRAWING);
                return Ok(());
            }
            _ => self.layers.find(number).map_or(Plane::Note, Plane::Copper),
        };
        let mut inks: Vec<Ink> = Vec::new();
        if kind == "dimension" {
            match dimension(node, plane)? {
                Some(dimension) if matches!(plane, Plane::Copper(_)) => inks = dimension.inks(),
                Some(dimension) => {
                    let id = self.ids.take(None);
                    self.board.dimensions.insert(id, dimension);
                }
                None => self.notes.left_out(ARROW),
            }
        } else if kind == "text" {
            let says = node.text().unwrap_or_default();
            let ratio = optional(node, "ratio")?.unwrap_or(8.0) / 100.0;
            // Texts such as `>DRAWING_NAME` stand for something else.
            let text = placed_text(node, says)?.filter(|_| !says.starts_with('>'));
            let rotation = rotation(node)?;
            let text = text.map(|text| match rotation.mirror {
                true => {
                    let turn = rotation.turn;
                    Text { turn, ..text }.turned(0, true)
                }
                false => text,
            });
            inks.extend(text.map(|text| Ink {
                width: ((text.size as f64 * ratio) as i64).max(1),
                shape: InkShape::Text(text),
            }));
        } else if let Some(line) = line {
            let width = length(optional(node, "width")?.unwrap_or_default());
            line.add_ink(width, is_filled(node)?, &mut inks);
        } else {
            self.notes.left_out(FRAME);
        }
        for ink in inks {
            let net = None;
            let drawing = Drawing { plane, net, ink };
            self.board.drawings.insert(self.ids.take(None), drawing);
        }
        Ok(())
    }

    fn part(&mut self, node: Xml<'a>) -> Result<(), Wrong> {
        let rotation = rotation(node)?;
        let (package, name) = (text(node, "package")?, text(node, "name")?);
        let mut part = Part {
            footprint: Some(self.libraries.footprint(node, package, self.footprints)?),
            reference: clean(name),
            at: upward_point(spot(node, "x", "y")?),
            turn: rotation.after_mirror(),
            side: match rotation.mirror {
                true => Side::Bottom,
                false => Side::Top,
            },
            locked: node.attribute("locked") == Some("yes"),
            ..Part::default()
        };
        part.caption = if node.attribute("smashed") == Some("yes") {
            let own = children(node, "attribute").find(|node| {
                let is_shown = node.attribute("display") != Some("off");
                is_shown && node.attribute("name") == Some("NAME") && node.has_attribute("x")
            });
            let text = own
                .map(|node| placed_text(node, &part.reference))
                .transpose()?;
            (text.flatten()).map(|text| on_part(&part, caption(&text)))
        } else {
            let text = self.libraries.name_text(node, package)?;
            let text = text
                .map(|node| placed_text(node, &part.reference))
                .transpose()?;
            text.flatten().as_ref().map(caption)
        };
        if self.is_alone && node.attribute("populate") == Some("no") {
            self.notes.say(NOT_FITTED);
        }
        let id = self.ids.take(None);
        self.parts.insert(name, id);
        self.board.parts.insert(id, part);
        Ok(())
    }

    fn signal(&mut self, signal: Xml<'a>) -> Result<(), Wrong> {
        let net = without_bars(text(signal, "name")?);
        for node in signal.children() {
            let mut net = |copies: usize| {
                let size = size_of::<Track>() + net.len();
                (self.footprints.room.take(copies, size)).map_err(|why| Wrong::new(node, why))?;
                Ok::<_, Wrong>(Some(net.clone()))
            };
            match node.tag_name().name() {
                "contactref" => {
                    let id = self.parts.get(text(node, "element")?);
                    let part = id.and_then(|id| self.board.parts.get_mut(id));
                    if let (Some(part), Some(net)) = (part, net(1)?) {
                        part.nets.insert(clean_number(text(node, "pad")?), net);
                    }
                }
                "wire" => {
                    // One on another layer leads to what is not connected yet.
                    let Some(layer) = self.layers.find(text(node, "layer")?) else {
                        continue;
                    };
                    let width = length(number(node, "width")?);
                    if width <= 0 {
                        return Err(Wrong::new(node, "a track must have a width"));
                    }
                    if let Some(curve) = curve(node)?.map(Curve::downward) {
                        let track = Track {
                            width,
                            layer,
                            net: net(curve.points().len())?,
                            ..Track::default()
                        };
                        add_tracks(self.board, &mut self.ids, &curve, &track, None);
                    }
                }
                "via" => {
                    let drill = number(node, "drill")?;
                    let size = optional(node, "diameter")?.filter(|size| *size > 0.0);
                    let size = size.unwrap_or_else(|| drill + 2.0 * self.design.ring(drill));
                    if drill <= 0.0 {
                        return Err(Wrong::new(node, "a via must have a hole"));
                    }
                    let extent = node.attribute("extent").unwrap_or_default();
                    let ends = extent.split_once('-').unwrap_or_default();
                    let (from, to) = match (self.layers.find(ends.0), self.layers.find(ends.1)) {
                        (Some(a), Some(b)) if a != b => (a.min(b), a.max(b)),
                        _ => (Layer::Top, Layer::Bottom),
                    };
                    let via = Via {
                        at: upward_point(spot(node, "x", "y")?),
                        size: length(size).max(1),
                        drill: length(drill).max(1),
                        from,
                        to,
                        net: net(1)?,
                    };
                    self.board.vias.insert(self.ids.take(None), via);
                }
                "polygon" => {
                    let net = net(1)?;
                    self.zone(node, net)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn zone(&mut self, node: Xml, net: Option<String>) -> Result<(), Wrong> {
        /// How far the lines of a hatched area are apart if the file does not say.
        const HATCH_PITCH: f64 = 1.27;
        let contour = curve(node)?
            .map(Curve::downward)
            .and_then(|line| line.contour());
        let layer = self.layers.find(text(node, "layer")?);
        let (Some(contour), Some(layer)) = (contour, layer) else {
            self.notes.left_out(EMPTY_ZONE);
            return Ok(());
        };
        let layers = [layer].into();
        if node.attribute("pour") == Some("cut") {
            let keepout = Keepout {
                contour,
                layers,
                barred: [Barred::Fill].into(),
                ..Keepout::default()
            };
            self.board.keepouts.insert(self.ids.take(None), keepout);
            return Ok(());
        }
        let width = length(number(node, "width")?).max(1);
        // From the middle of one line to that of the next.
        let pitch = optional(node, "spacing")?.unwrap_or(HATCH_PITCH);
        let hatch = Hatch {
            width,
            gap: length(pitch) - width,
            turn: 0,
        };
        let is_hatched = node.attribute("pour") == Some("hatch") && hatch.gap > 0;
        // The lowest number counts most, and there are six.
        let rank = optional(node, "rank")?.unwrap_or(1.0);
        let zone = Zone {
            net,
            layers,
            contour,
            clearance: length(optional(node, "isolate")?.unwrap_or_default()).max(0),
            width,
            joint: match (node.attribute("thermals"), self.design.thermal_gap()) {
                (Some("no"), _) | (_, 0) => Joint::Solid,
                (_, gap) => Joint::Thermal { gap, spoke: width },
            },
            rank: (7.0 - rank).clamp(0.0, 6.0) as u32,
            hatch: is_hatched.then_some(hatch),
        };
        self.board.zones.insert(self.ids.take(None), zone);
        Ok(())
    }
}

/// Reads `<dimension x1="0" y1="0" x2="9" y2="0" x3="4" y3="5" textsize="1.27"
/// layer="47" dtype="horizontal"/>`. The third point is on its line. `None` for
/// one that is only an arrow.
fn dimension(node: Xml, plane: Plane) -> Result<Option<Dimension>, Wrong> {
    /// The width of a line that the file gives none.
    const LINE: f64 = 0.13;
    let measure = match node.attribute("dtype").unwrap_or("parallel") {
        "parallel" => Measure::Direct,
        "horizontal" => Measure::Level,
        "vertical" => Measure::Upright,
        "radius" => Measure::Radius,
        "diameter" => Measure::Diameter,
        _ => return Ok(None),
    };
    let [from, to, line] =
        [("x1", "y1"), ("x2", "y2"), ("x3", "y3")].map(|(x, y)| spot(node, x, y).map(upward_point));
    let (mut from, to) = (from?, to?);
    if measure == Measure::Diameter {
        // Both points are on the edge.
        from = Point {
            x: from.x / 2 + to.x / 2,
            y: from.y / 2 + to.y / 2,
        };
    }
    let mut dimension = Dimension {
        plane,
        measure,
        from,
        to,
        away: 0,
        size: length(number(node, "textsize")?).max(1),
        width: length(optional(node, "width")?.unwrap_or(LINE)).max(1),
    };
    dimension.away = dimension.away_at(line?);
    Ok(Some(dimension))
}

/// The caption as the footprint of the part has it, if it is given as it is on
/// the board.
fn on_part(part: &Part, caption: Caption) -> Caption {
    let (sin, cos) = (f64::from(part.turn) / 1000.0).to_radians().sin_cos();
    let x = (caption.at.x - part.at.x) as f64;
    let y = (caption.at.y - part.at.y) as f64;
    let (x, y) = (x * cos - y * sin, x * sin + y * cos);
    let (x, turn) = match part.side {
        Side::Top => (x, caption.turn + 360_000 - part.turn),
        Side::Bottom => (-x, part.turn + 360_000 - caption.turn),
    };
    Caption {
        at: Point {
            x: x.round() as i64,
            y: y.round() as i64,
        },
        turn: turn % 360_000,
        ..caption
    }
}
