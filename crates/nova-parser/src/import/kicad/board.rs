//! Reading `.kicad_pcb` boards.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::RangeInclusive;

use nova_core::{
    Barred, Board, Drawing, FIRST_SHEET, Hatch, Id, Ink, InkShape, Joint, Keepout, Layer, Part,
    Plane, Side, Teardrops, Track, Via, Zone,
};

use super::dimensions::{self, Measured};
use super::footprints::{Seen, angle, footprint, layer, pen, short_name};
use super::groups::Found;
use super::names::board_net_name;
use super::texts::{self, effects, text_box};
use super::{children, curve, find, is_filled, is_yes, list, number, pair, rules, word};
use crate::import::build::board::{Footprints, add_tracks, caption, cut};
use crate::import::build::{
    EMPTY_ZONE, Ids, MASK_DRAWING, Notes, PICTURE, clean, clean_number, length, millidegrees, point,
};
use crate::import::curves::{self, Curve};
use crate::parser::sexpr::{self, FileError, Node, ParseError, Value};

/// Reads a board, whose rules are those of its project so far. Returns its
/// parts with the paths of the symbols they stand for, such as
/// `/<sheet>/<symbol>`.
pub(super) fn read(
    text: &str,
    board: &mut Board,
    footprints: &mut Footprints,
    notes: &mut Notes,
) -> Result<HashMap<nova_core::Id, String>, FileError> {
    let root = sexpr::parse(text)?;
    let Some(("kicad_pcb", items)) = list(&root) else {
        return Err(root.error("this is not a KiCad board").into());
    };
    let nets = children(items, "net").filter_map(|(_, rest)| match rest {
        [number, name, ..] => Some((word(number)?, word(name)?)),
        _ => None,
    });
    let mut reader = Reader {
        nets: nets.collect(),
        board,
        footprints,
        notes,
        ids: Ids::default(),
        edges: Vec::new(),
        paths: HashMap::new(),
    };
    reader.set_up(items)?;
    reader.take_teardrops(items);
    let mut groups = Found::default();
    for node in items {
        if let Some((name, items)) = list(node) {
            if name == "group" {
                groups.read(items);
                continue;
            }
            let before = reader.ids.given().len();
            reader.add(node, name, items)?;
            groups.note(items, &reader.ids.given()[before..]);
        }
    }
    cut(reader.board, &mut reader.ids, &reader.edges, reader.notes);
    let board = reader.board;
    let sheet = |id| board.has(id).then_some(FIRST_SHEET);
    board.groups = groups.finish(&mut reader.ids, sheet);
    Ok(reader.paths)
}

/// The ID of a thing, which had another name before KiCad 8.
pub(super) fn id_of<'b>(items: &'b [Node]) -> Option<&'b str> {
    find(items, "uuid")
        .or_else(|| find(items, "tstamp"))
        .and_then(|rest| word(rest.first()?))
}

/// A layer of copper, such as `In1.Cu`.
fn copper(name: &str) -> Option<Layer> {
    match name {
        "F.Cu" => Some(Layer::Top),
        "B.Cu" => Some(Layer::Bottom),
        _ => {
            let number = name.strip_prefix("In")?.strip_suffix(".Cu")?;
            let number = number.parse().ok()?;
            (1..Board::MOST_LAYERS - 1)
                .contains(&number)
                .then_some(Layer::Inner(number))
        }
    }
}

/// Where a thing on this layer is drawn on a Nova board, if it has a place.
fn plane(name: &str) -> Option<Plane> {
    match name {
        "F.SilkS" | "F.Silkscreen" => Some(Plane::Ink(Side::Top)),
        "B.SilkS" | "B.Silkscreen" => Some(Plane::Ink(Side::Bottom)),
        "F.Mask" | "B.Mask" | "F.Paste" | "B.Paste" | "F.Adhes" | "B.Adhes" => None,
        _ => Some(copper(name).map_or(Plane::Note, Plane::Copper)),
    }
}

/// Reads `(mode hatch) (hatch_thickness 1) (hatch_gap 1.5) (hatch_orientation
/// 45)`.
fn hatch(fill: &[Node]) -> Result<Option<Hatch>, ParseError> {
    let first = |name: &'static str| find(fill, name).and_then(<[Node]>::first);
    if first("mode").and_then(word) != Some("hatch") {
        return Ok(None);
    }
    let turn = first("hatch_orientation").map(number).transpose()?;
    let hatch = Hatch {
        width: measure(fill, "hatch_thickness")?.unwrap_or_default(),
        gap: measure(fill, "hatch_gap")?.unwrap_or_default(),
        turn: millidegrees(turn.unwrap_or_default()),
    };
    Ok(Some(hatch).filter(|hatch| hatch.width > 0 && hatch.gap > 0))
}

/// The length that follows `name`, if there is one.
fn measure(items: &[Node], name: &'static str) -> Result<Option<i64>, ParseError> {
    let first = find(items, name).and_then(<[Node]>::first);
    Ok(first.map(number).transpose()?.map(length))
}

struct Reader<'a> {
    /// The names of the nets by their numbers.
    nets: HashMap<&'a str, &'a str>,
    board: &'a mut Board,
    footprints: &'a mut Footprints,
    notes: &'a mut Notes,
    ids: Ids,
    /// The lines at the edge of the board.
    edges: Vec<Curve>,
    paths: HashMap<nova_core::Id, String>,
}

impl Reader<'_> {
    /// Reads what the board says about itself.
    fn set_up(&mut self, items: &[Node]) -> Result<(), ParseError> {
        let layers = find(items, "layers").unwrap_or_default().iter();
        let names = layers.filter_map(|node| word(list(node)?.1.first()?));
        let count = names.filter(|name| copper(name).is_some()).count();
        self.board.layers = u8::try_from(count)
            .unwrap_or(Board::MOST_LAYERS)
            .clamp(Board::LEAST_LAYERS, Board::MOST_LAYERS);
        if let Some(setup) = find(items, "setup") {
            let mask = measure(setup, "pad_to_mask_clearance")?;
            self.board.rules.limits.mask = mask.unwrap_or_default().max(0);
            let paste = measure(setup, "pad_to_paste_clearance")?;
            let making = &mut self.board.rules.making;
            making.paste = paste.map_or(0, |wider| wider.saturating_neg().max(0));
            making.open_vias = leaves_vias_open(setup);
        }
        if let Some(general) = find(items, "general") {
            let thickness = measure(general, "thickness")?;
            let making = &mut self.board.rules.making;
            making.thickness = thickness.filter(|own| *own > 0).unwrap_or(making.thickness);
        }
        let classes = children(items, "net_class");
        rules::add_classes(classes.map(|(_, items)| items), &mut self.board.rules)
    }

    /// Reads where tracks get wider, which KiCad knows of each pad and via.
    fn take_teardrops(&mut self, items: &[Node]) {
        let is_drop = |zone: &[Node]| {
            find(zone, "attr").is_some_and(|attributes| find(attributes, "teardrop").is_some())
        };
        let parts = || children(items, "footprint").chain(children(items, "module"));
        let pads = parts().flat_map(|(_, part)| children(part, "pad"));
        let mut how = Teardrops::default();
        let mut is_mixed = false;
        let mut look = |things: &mut dyn Iterator<Item = &[Node]>| {
            let (mut on, mut off) = (false, false);
            for thing in things {
                let own = find(thing, "teardrops").filter(|own| is_yes(own, "enabled"));
                let Some(own) = own else {
                    off = true;
                    continue;
                };
                let percent = |name, usual, known: RangeInclusive<u32>| {
                    let part = find(own, name).and_then(<[Node]>::first);
                    let part = part.and_then(|part| number(part).ok());
                    let percent = part.map_or(usual, |part| (part * 100.0).round() as u32);
                    percent.clamp(*known.start(), *known.end())
                };
                if !on {
                    how.length = percent("best_length_ratio", how.length, Teardrops::LENGTHS);
                    how.width = percent("best_width_ratio", how.width, Teardrops::WIDTHS);
                }
                on = true;
            }
            is_mixed |= on && off;
            on
        };
        let on_pads = look(&mut pads.map(|(_, pad)| pad));
        let on_vias = look(&mut children(items, "via").map(|(_, via)| via));
        (how.pads, how.vias) = (on_pads, on_vias);
        if !on_pads && !on_vias && children(items, "zone").any(|(_, zone)| is_drop(zone)) {
            (how.pads, how.vias) = (true, true);
        }
        if is_mixed {
            let note = "only some pads or vias had teardrops; now all of them have";
            self.notes.say(note);
        }
        self.board.rules.making.teardrops = how;
    }

    fn add(&mut self, node: &Node, name: &str, items: &[Node]) -> Result<(), ParseError> {
        match name {
            "footprint" | "module" => self.part(node, items),
            "segment" => {
                let ends = vec![pair(node, items, "start")?, pair(node, items, "end")?];
                self.track(node, items, &Curve::Open(ends))
            }
            "arc" => match curve(node, name, items)? {
                Some(arc) => self.track(node, items, &arc),
                None => Ok(()),
            },
            "via" => self.via(node, items),
            "zone" => self.zone(node, items, false),
            "gr_text_box" => {
                let Some(plane) = self.plane(items) else {
                    return Ok(());
                };
                self.draw(node, items, plane, text_box(node, items, false)?)
            }
            "table" => {
                let Some(plane) = self.plane(items) else {
                    return Ok(());
                };
                let cells = find(items, "cells").unwrap_or_default();
                for (node, items) in children(cells, "table_cell") {
                    self.draw(node, items, plane, text_box(node, items, false)?)?;
                }
                Ok(())
            }
            "dimension" => {
                let Some(plane) = self.plane(items) else {
                    return Ok(());
                };
                match dimensions::read(node, items, plane)? {
                    Measured::Dimension(dimension) => {
                        let id = self.ids.take(id_of(items));
                        self.board.dimensions.insert(id, dimension);
                        Ok(())
                    }
                    Measured::Drawn(inks) => self.draw(node, items, plane, inks),
                }
            }
            "image" => {
                self.notes.left_out(PICTURE);
                Ok(())
            }
            _ => match name.strip_prefix("gr_") {
                Some(kind) => self.drawing(node, kind, items),
                None => Ok(()),
            },
        }
    }

    /// The net that `(net 1)`, `(net 1 "GND")` or `(net "GND")` stands for.
    fn net(&mut self, node: &Node, items: &[Node]) -> Result<Option<String>, ParseError> {
        let name = match find(items, "net").unwrap_or_default() {
            [_, name, ..] => word(name),
            [one] => match &one.value {
                Value::Str(name) => Some(&**name),
                Value::Atom(number) => self.nets.get(&**number).copied(),
                Value::List(_) => None,
            },
            [] => None,
        };
        // A pin that is not connected has a net for itself in KiCad.
        let is_net = |name: &&str| !name.is_empty() && !name.starts_with("unconnected-(");
        let Some(name) = name.filter(is_net) else {
            return Ok(None);
        };
        (self.footprints.room.take_texts([name])).map_err(|why| node.error(why))?;
        Ok(Some(board_net_name(name)))
    }

    /// The layers of copper that a thing is on.
    fn layers(&mut self, items: &[Node]) -> BTreeSet<Layer> {
        let names = find(items, "layers").or_else(|| find(items, "layer"));
        let mut layers = BTreeSet::new();
        for name in names.unwrap_or_default().iter().filter_map(word) {
            match name {
                "*.Cu" => layers.extend(self.board.copper()),
                "F&B.Cu" => layers.extend([Layer::Top, Layer::Bottom]),
                _ => layers.extend(copper(name)),
            }
        }
        // A file that does not list its layers still has those it uses.
        for layer in &layers {
            if let Layer::Inner(number) = layer {
                self.board.layers = self.board.layers.max(number + 2);
            }
        }
        layers
    }

    fn track(&mut self, node: &Node, items: &[Node], curve: &Curve) -> Result<(), ParseError> {
        let Some(layer) = self.layers(items).pop_first() else {
            return Err(node.error("a track needs a layer of copper"));
        };
        let Some(width) = measure(items, "width")? else {
            return Err(node.error("a track needs `width`"));
        };
        if width <= 0 {
            return Err(node.error("a track must have a width"));
        }
        let net = self.net(node, items)?;
        // An arc becomes many tracks.
        let copies = curve.points().len();
        let size = size_of::<Track>() + net.as_ref().map_or(0, String::len);
        (self.footprints.room.take(copies, size)).map_err(|why| node.error(why))?;
        let track = Track {
            width,
            layer,
            net,
            ..Track::default()
        };
        add_tracks(self.board, &mut self.ids, curve, &track, id_of(items));
        Ok(())
    }

    fn via(&mut self, node: &Node, items: &[Node]) -> Result<(), ParseError> {
        let net = self.net(node, items)?;
        let usual = self.board.rules.sizes_of(net.as_deref());
        let size = |name, usual| {
            let size = measure(items, name)?;
            Ok::<_, ParseError>(size.filter(|size| *size > 0).unwrap_or(usual))
        };
        let (size, drill) = (size("size", usual.via)?, size("drill", usual.drill)?);
        let layers = self.layers(items);
        let (from, to) = match (layers.first(), layers.last()) {
            (Some(from), Some(to)) if from != to => (*from, *to),
            _ => (Layer::Top, Layer::Bottom),
        };
        let via = Via {
            at: point(pair(node, items, "at")?),
            size,
            drill,
            from,
            to,
            net,
        };
        self.board.vias.insert(self.ids.take(id_of(items)), via);
        Ok(())
    }

    /// Reads a zone, which can be one of a part.
    fn zone(&mut self, node: &Node, items: &[Node], of_part: bool) -> Result<(), ParseError> {
        let attributes = find(items, "attr").unwrap_or_default();
        if find(attributes, "teardrop").is_some() {
            // They are made anew.
            return Ok(());
        }
        let layers = self.layers(items);
        let mut contours = Vec::new();
        for (node, items) in children(items, "polygon") {
            let contour = curve(node, "poly", items)?.and_then(|curve| curve.contour());
            contours.extend(contour);
        }
        // The others are holes in the first one.
        let mut contours = contours.into_iter().filter(|_| !layers.is_empty());
        let Some(mut contour) = contours.next() else {
            self.notes.left_out(EMPTY_ZONE);
            return Ok(());
        };
        contours.for_each(|hole| contour.cut_out(&hole));
        let id = id_of(items);
        if let Some(keepout) = find(items, "keepout") {
            let barred = [
                ("tracks", Barred::Tracks),
                ("vias", Barred::Vias),
                ("pads", Barred::Lands),
                ("copperpour", Barred::Fill),
                ("footprints", Barred::Parts),
            ];
            let is_barred = |name| {
                let rule = find(keepout, name).and_then(<[Node]>::first);
                rule.and_then(word) == Some("not_allowed")
            };
            // That of a part bars all others, but would bar the part as well.
            let barred = (barred.into_iter())
                .filter(|(name, barred)| is_barred(name) && !(of_part && *barred == Barred::Parts));
            let name = find(items, "name").and_then(|rest| word(rest.first()?));
            let keepout = Keepout {
                name: clean(name.unwrap_or_default()),
                contour,
                layers,
                barred: barred.map(|(_, barred)| barred).collect(),
            };
            // One that bars nothing marks a place for rules, by its name.
            if !keepout.barred.is_empty() || !keepout.name.is_empty() {
                self.board.keepouts.insert(self.ids.take(id), keepout);
            }
            return Ok(());
        }

        let connect = find(items, "connect_pads").unwrap_or_default();
        let fill = find(items, "fill").unwrap_or_default();
        let gap = measure(fill, "thermal_gap")?.unwrap_or(500_000);
        let spoke = measure(fill, "thermal_bridge_width")?.unwrap_or(500_000);
        let joint = match connect.first().and_then(word) {
            Some("yes") => Joint::Solid,
            Some("no") => Joint::Apart,
            _ if gap <= 0 => Joint::Solid,
            _ if spoke <= 0 => Joint::Apart,
            _ => Joint::Thermal { gap, spoke },
        };
        let rank = find(items, "priority").and_then(|rest| word(rest.first()?)?.parse().ok());
        let zone = Zone {
            net: self.net(node, items)?,
            layers,
            contour,
            clearance: measure(connect, "clearance")?.unwrap_or_default().max(0),
            width: measure(items, "min_thickness")?.unwrap_or(250_000).max(1),
            joint,
            rank: rank.unwrap_or_default(),
            hatch: hatch(fill)?,
        };
        self.board.zones.insert(self.ids.take(id), zone);
        Ok(())
    }

    /// Reads a `gr_…` thing: a line at the edge of the board, or a drawing.
    fn drawing(&mut self, node: &Node, kind: &str, items: &[Node]) -> Result<(), ParseError> {
        if layer(items) == Some("Edge.Cuts") {
            self.edges.extend(curve(node, kind, items)?);
            return Ok(());
        }
        let Some(plane) = self.plane(items) else {
            return Ok(());
        };
        let mut inks: Vec<Ink> = Vec::new();
        if kind == "text" {
            let effects = effects(items)?;
            let text = texts::text(node, items, angle(items)?)?;
            // Seen from the front it leads the other way.
            let text = text.map(|text| match effects.is_mirrored {
                true => text.turned(180_000, false),
                false => text,
            });
            inks.extend(text.map(|text| Ink {
                shape: InkShape::Text(text),
                width: length(effects.pen).max(1),
            }));
        } else if let Some(curve) = curve(node, kind, items)? {
            curve.add_ink(pen(items)?, is_filled(kind, items), &mut inks);
        }
        self.draw(node, items, plane, inks)
    }

    /// The plane that something drawn is on, unless Nova has none like it.
    fn plane(&mut self, items: &[Node]) -> Option<Plane> {
        let plane = plane(layer(items).unwrap_or_default());
        if plane.is_none() {
            self.notes.left_out(MASK_DRAWING);
        }
        plane
    }

    /// Puts what is drawn with a pen on the board.
    fn draw(
        &mut self,
        node: &Node,
        items: &[Node],
        plane: Plane,
        inks: Vec<Ink>,
    ) -> Result<(), ParseError> {
        let net = match plane {
            Plane::Copper(_) => {
                self.layers(items);
                self.net(node, items)?
            }
            _ => None,
        };
        let mut wanted = id_of(items);
        let size = size_of::<Id>() + net.as_ref().map_or(0, String::len);
        (self.footprints.room.take_inks(&inks, size)).map_err(|why| node.error(why))?;
        for ink in inks {
            let net = net.clone();
            let drawing = Drawing { plane, net, ink };
            (self.board.drawings).insert(self.ids.take(wanted.take()), drawing);
        }
        Ok(())
    }

    /// Reads a footprint that is on the board, and the path of its symbol.
    fn part(&mut self, node: &Node, items: &[Node]) -> Result<(), ParseError> {
        let full_name = items.first().and_then(word).unwrap_or_default();
        let side = match layer(items) {
            Some("B.Cu") => Side::Bottom,
            _ => Side::Top,
        };
        let (at, angle) = (pair(node, items, "at")?, angle(items)?);
        let seen = Seen { side, angle };
        let name = short_name(full_name);
        let room = &mut self.footprints.room;
        let footprint = footprint(name, items, seen, room, self.notes)?;

        let (sin, cos) = (f64::from(angle) / 1000.0).to_radians().sin_cos();
        let mut nets = BTreeMap::new();
        let mut reference = None;
        for node in items {
            let Some((name, items)) = list(node) else {
                continue;
            };
            match name {
                "pad" => {
                    let number = clean_number(items.first().and_then(word).unwrap_or_default());
                    if let Some(net) = self.net(node, items)?
                        && !number.is_empty()
                    {
                        nets.entry(number).or_insert(net);
                    }
                }
                // Its corners are where they are on the board.
                "zone" => self.zone(node, items, true)?,
                // Before KiCad 8 the reference was a text of the drawing.
                "property" | "fp_text" => {
                    let is_reference = items.first().and_then(word);
                    let is_reference =
                        is_reference.is_some_and(|name| name.eq_ignore_ascii_case("reference"));
                    if is_reference && reference.is_none() {
                        reference = Some((node, items));
                    }
                }
                _ => {
                    let kind = name.strip_prefix("fp_");
                    if let Some(kind) = kind.filter(|_| layer(items) == Some("Edge.Cuts")) {
                        let curve = curve(node, kind, items)?;
                        self.edges.extend(curve.map(|curve| {
                            curve.map(|(x, y)| (at.0 + x * cos + y * sin, at.1 - x * sin + y * cos))
                        }));
                    }
                }
            }
        }

        let mut part = Part {
            footprint: Some(self.footprints.add(full_name, footprint)),
            at: point(at),
            // On the back KiCad mirrors top to bottom and Nova left to right,
            // which is half a turn apart.
            turn: match side {
                Side::Top => angle,
                Side::Bottom => (angle + 180_000) % 360_000,
            },
            side,
            nets,
            // A word by itself before KiCad 8.
            locked: is_yes(items, "locked")
                || items.iter().any(|item| word(item) == Some("locked")),
            ..Part::default()
        };
        if let Some((node, items)) = reference {
            part.reference = clean(items.get(1).and_then(word).unwrap_or_default());
            let effects = effects(items)?;
            let is_printed = layer(items).and_then(plane) == Some(Plane::Ink(side));
            if is_printed && !effects.is_hidden {
                let at = seen.spot(pair(node, items, "at")?);
                let turn = seen.turn_of_text(items)?;
                let text = curves::text(&part.reference, at, effects.align, effects.size, turn);
                part.caption = text.as_ref().map(caption);
            }
        }
        let id = self.ids.take(id_of(items));
        let path = find(items, "path").and_then(|rest| word(rest.first()?));
        self.paths.extend(path.map(|path| (id, path.to_string())));
        self.board.parts.insert(id, part);
        Ok(())
    }
}

/// Whether the solder mask leaves out the vias on both sides. Newer files say
/// which sides cover them, and older ones how they are plotted.
fn leaves_vias_open(setup: &[Node]) -> bool {
    if let Some(sides) = find(setup, "tenting") {
        return !["front", "back"]
            .iter()
            .any(|side| sides.iter().any(|node| word(node) == Some(side)) || is_yes(sides, side));
    }
    let plot = find(setup, "pcbplotparams").and_then(|plot| find(plot, "viasonmask"));
    let is_open = plot.and_then(|plot| word(plot.first()?));
    matches!(is_open, Some("yes" | "true"))
}
