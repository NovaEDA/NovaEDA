//! Reading and saving `.nva_pcb` boards.
//!
//! ```text
//! (board
//!   (format 1)
//!   (layers 4)
//!   (outline :from 5mm 5mm :to 20mm 15mm)
//!   (part "4444…" :symbol "1111…" :footprint "R_0603" :ref "R1" :at 10mm 10mm :turn 0deg :side top :nets 1 "GND" 2 "OUT")
//!   (track "6666…" :from 10.825mm 10mm :to 14.175mm 10mm :width 0.25mm :side top :net "OUT")
//!   (via "7777…" :at 9mm 10mm :size 0.6mm :drill 0.3mm :net "GND"))
//! ```
//!
//! | Entry | What it is |
//! |---|---|
//! | `layers` | How many layers of copper there are, if more than two |
//! | `defaults` | The sizes of tracks and vias, and the clearance around them |
//! | `class` | Other sizes for the nets whose names are in `:nets` |
//! | `rule` | What counts instead for some of the copper: `:width min 0.2mm max 0.5mm` for what is in `:nets`, `:classes`, `:parts`, `:areas` or `:kinds` |
//! | `limits` | What nothing may go below |
//! | `making` | How thick it is, and what the solder mask and the paste leave out |
//! | `teardrops` | Whether tracks get wider at lands and vias, and how much in percent |
//! | `level` | How bad it is to be against a rule: `error`, `warning` or `off` |
//! | `outline` | The line the board is cut along: two corners or `:points` |
//! | `cut` | What is cut out inside of it, or another board beside it |
//! | `part` | A part, with the nets of its lands and the place of its reference |
//! | `track` | Straight copper, `:side top` or on a layer such as `:layer inner1` |
//! | `via` | A hole that connects all layers, or those in `:layers` |
//! | `zone` | An area filled with copper, with `:thermal` bridges to its lands, `:apart` from them or over them |
//! | `keepout` | An area without what follows `:no`, which a `rule` can call by its `:name` |
//! | `hole` | A hole without copper |
//! | `drawing` | A figure or text in ink (`:side`), in copper (`:layer`) or only for people |
//! | `dimension` | A size, in ink or only for people, `:away` from what it measures |
//! | `group` | A name and what goes together: the IDs of things on the board after `:of` |
//! | `exception` | What is against a `:rule` and fine as it is, with a `:note` that says why |
//!
//! Everything from `cut` on has a UUID. A file is saved in the order of the
//! table, and each kind in ID order.
//!
//! [`parse_pcb`] reads a file and [`save_pcb`] writes one. See [`sexpr`] for
//! the text rules.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use nova_core::{
    Barred, Caption, Contour, Dimension, Drawing, Hatch, Hole, Joint, Keepout, Layer, Limits,
    Making, Measure, NetClass, Plane, Rules, Sizes, Teardrops, Via, Zone,
};
use uuid::Uuid;

use crate::parser::custom_rules;
use crate::parser::figures::{
    contour, contour_parts, drill, drill_parts, ink, ink_parts, positive, turn, turn_parts,
};
use crate::parser::remarks;
use crate::parser::sexpr::{
    self, FileError, Form, Keyword, Node, ParseError, check_written, keywords, set_once,
};
use crate::utils::fs::write_replacing;

pub use nova_core::{Board, Part, Side, Track};

keywords! {
    Side {
        Top => "top",
        Bottom => "bottom",
    }
}

keywords! {
    Barred {
        Tracks => "tracks",
        Vias => "vias",
        Lands => "lands",
        Fill => "fill",
        Parts => "parts",
    }
}

keywords! {
    Measure {
        Level => "level",
        Upright => "upright",
        Direct => "direct",
        Radius => "radius",
        Diameter => "diameter",
    }
}

/// What the solder mask does with vias.
#[derive(Debug, Clone, Copy, PartialEq)]
enum OnVias {
    Covered,
    Open,
}

keywords! {
    OnVias {
        Covered => "covered",
        Open => "open",
    }
}

/// Reads a board file.
///
/// # Errors
///
/// Returns [`FileError::Io`] if the file cannot be read, and otherwise the
/// errors of [`parse_pcb_str`].
pub fn parse_pcb(path: impl AsRef<Path>) -> Result<Board, FileError> {
    parse_pcb_str(&std::fs::read_to_string(path)?)
}

/// Reads a board from text.
///
/// # Errors
///
/// - [`FileError::UnsupportedVersion`] if `(format …)` is not 1.
/// - [`FileError::Parse`], with line and column, for broken text, unknown or
///   missing entries, wrong values, a second outline, and an ID used twice.
///
/// # Examples
///
/// ```
/// use nova_parser::parser::pcb_parser::parse_pcb_str;
///
/// let board = parse_pcb_str("(board (format 1))")?;
/// assert!(board.parts.is_empty());
/// # Ok::<(), nova_parser::parser::sexpr::FileError>(())
/// ```
pub fn parse_pcb_str(text: &str) -> Result<Board, FileError> {
    let root = sexpr::parse(text)?;
    let (form, lists) = sexpr::open_file(&root, "board")?;
    form.end()?;

    let mut board = Board::default();
    let (mut layers, mut defaults, mut limits, mut making) = (None, None, None, None);
    let mut teardrops = None;
    let mut ids = Ids::default();
    for node in lists {
        let mut item = Form::new(node)?;
        let form = &mut item;
        match form.name() {
            "layers" => set_once(&mut layers, layer_count(form)?, node)?,
            "defaults" => set_once(&mut defaults, default_sizes(form)?, node)?,
            "limits" => set_once(&mut limits, read_limits(form)?, node)?,
            "making" => set_once(&mut making, read_making(form)?, node)?,
            "teardrops" => set_once(&mut teardrops, read_teardrops(form)?, node)?,
            "class" => board.rules.classes.push(class(form)?),
            "rule" => board.rules.custom.push(custom_rules::read(form)?),
            "level" => remarks::read_level(form, &mut board.rules.levels)?,
            "outline" => set_once(&mut board.outline, contour(form)?, node)?,
            "cut" => {
                board.cuts.insert(ids.take(form)?, contour(form)?);
            }
            "part" => {
                board.parts.insert(ids.take(form)?, part(form)?);
            }
            "track" => {
                board.tracks.insert(ids.take(form)?, track(form)?);
            }
            "via" => {
                board.vias.insert(ids.take(form)?, via(form)?);
            }
            "zone" => {
                board.zones.insert(ids.take(form)?, zone(form)?);
            }
            "keepout" => {
                board.keepouts.insert(ids.take(form)?, keepout(form)?);
            }
            "hole" => {
                board.holes.insert(ids.take(form)?, hole(form)?);
            }
            "drawing" => {
                board.drawings.insert(ids.take(form)?, drawing(form)?);
            }
            "dimension" => {
                board.dimensions.insert(ids.take(form)?, dimension(form)?);
            }
            "group" => {
                board
                    .groups
                    .insert(ids.take(form)?, remarks::read_group(form)?);
            }
            "exception" => {
                let exception = remarks::read_exception;
                board.exceptions.insert(ids.take(form)?, exception(form)?);
            }
            other => return Err(node.error(format!("unknown entry `{other}`")).into()),
        }
        item.end()?;
    }
    board.layers = layers.unwrap_or(board.layers);
    board.rules.defaults = defaults.unwrap_or_default();
    board.rules.limits = limits.unwrap_or_default();
    board.rules.making = making.unwrap_or_default();
    board.rules.making.teardrops = teardrops.unwrap_or_default();
    Ok(board)
}

/// The IDs that were read, each of which is used once.
#[derive(Default)]
struct Ids(HashSet<Uuid>);

impl Ids {
    fn take(&mut self, form: &mut Form) -> Result<Uuid, ParseError> {
        let node = form.value("an ID")?;
        let id = node.as_id()?;
        match self.0.insert(id) {
            true => Ok(id),
            false => Err(node.error(format!("the ID {id} is used twice"))),
        }
    }
}

fn layer_count(form: &mut Form) -> Result<u8, ParseError> {
    let node = form.value("a number")?;
    let count = node.as_atom()?.parse().ok();
    let known = Board::LEAST_LAYERS..=Board::MOST_LAYERS;
    count.filter(|count| known.contains(count)).ok_or_else(|| {
        let (least, most) = known.into_inner();
        node.error(format!("a board has {least} to {most} layers"))
    })
}

/// How a layer inside of the board is called, before its number.
const INNER: &str = "inner";

pub(super) fn layer(node: &Node) -> Result<Layer, ParseError> {
    let word = node.as_atom()?;
    let most = Board::MOST_LAYERS - 2;
    let inner = || {
        let number: u8 = word.strip_prefix(INNER)?.parse().ok()?;
        let layer = Layer::Inner(number);
        // Written in one way only.
        ((1..=most).contains(&number) && layer.to_string() == word).then_some(layer)
    };
    match word {
        "top" => Ok(Layer::Top),
        "bottom" => Ok(Layer::Bottom),
        _ => inner().ok_or_else(|| {
            node.error(format!(
                "a layer is one of top, inner1 to inner{most}, bottom"
            ))
        }),
    }
}

/// Takes `:layers` with one or more of them.
fn layers(form: &mut Form) -> Result<BTreeSet<Layer>, ParseError> {
    match form.values(":layers") {
        Some((_, nodes)) if !nodes.is_empty() => nodes.iter().map(layer).collect(),
        _ => Err(form.error(format!("`{}` needs `:layers`", form.name()))),
    }
}

/// `:layers top inner1`
pub(super) fn layer_parts(layers: &BTreeSet<Layer>) -> Vec<Node<'static>> {
    let names = layers.iter().map(|layer| Node::atom(layer.to_string()));
    [Node::atom(":layers")].into_iter().chain(names).collect()
}

/// Takes a label with a length that may be zero.
fn length(form: &mut Form, label: &str) -> Result<i64, ParseError> {
    let [node] = form.required(label)?;
    from_zero(node)
}

/// A length that may be zero.
pub(super) fn from_zero(node: &Node) -> Result<i64, ParseError> {
    match node.as_length()? {
        length if length < 0 => Err(node.error("this must not be negative")),
        length => Ok(length),
    }
}

fn default_sizes(form: &mut Form) -> Result<Sizes, ParseError> {
    let mut sizes = Sizes::default();
    if form.has(":clearance") {
        sizes.clearance = length(form, ":clearance")?;
    }
    for (label, size) in [
        (":width", &mut sizes.width),
        (":via", &mut sizes.via),
        (":drill", &mut sizes.drill),
    ] {
        if form.has(label) {
            *size = positive(form, label)?;
        }
    }
    pair_sizes(form, &mut sizes)?;
    Ok(sizes)
}

/// Takes what is said about nets that carry a signal together.
fn pair_sizes(form: &mut Form, sizes: &mut Sizes) -> Result<(), ParseError> {
    for (label, size) in [
        (PAIR_WIDTH, &mut sizes.pair_width),
        (PAIR_GAP, &mut sizes.pair_gap),
    ] {
        if form.has(label) {
            *size = Some(positive(form, label)?);
        }
    }
    Ok(())
}

const PAIR_WIDTH: &str = ":pair-width";
const PAIR_GAP: &str = ":pair-gap";

fn size_parts(sizes: &Sizes) -> Vec<Node<'static>> {
    let mut parts = vec![
        Node::atom(":clearance"),
        Node::length(sizes.clearance),
        Node::atom(":width"),
        Node::length(sizes.width),
        Node::atom(":via"),
        Node::length(sizes.via),
        Node::atom(":drill"),
        Node::length(sizes.drill),
    ];
    for (label, size) in [(PAIR_WIDTH, sizes.pair_width), (PAIR_GAP, sizes.pair_gap)] {
        if let Some(size) = size {
            parts.extend([Node::atom(label), Node::length(size)]);
        }
    }
    parts
}

fn class(form: &mut Form) -> Result<NetClass, ParseError> {
    let name = form.value("a name")?.as_string()?;
    let Some((_, nets)) = form.values(":nets") else {
        return Err(form.error("`class` needs `:nets`"));
    };
    let nets = nets.iter().map(Node::as_string).collect::<Result<_, _>>()?;
    let mut sizes = Sizes {
        clearance: length(form, ":clearance")?,
        width: positive(form, ":width")?,
        via: positive(form, ":via")?,
        drill: positive(form, ":drill")?,
        ..Sizes::default()
    };
    pair_sizes(form, &mut sizes)?;
    Ok(NetClass { name, nets, sizes })
}

fn class_node(class: &NetClass) -> Node<'_> {
    let mut parts = vec![Node::string(&class.name), Node::atom(":nets")];
    parts.extend(class.nets.iter().map(Node::string));
    parts.extend(size_parts(&class.sizes));
    Node::list("class", parts)
}

/// The limits with their labels, in the order they are written.
fn labelled(limits: &mut Limits) -> [(&'static str, &mut i64); 9] {
    [
        (":clearance", &mut limits.clearance),
        (":width", &mut limits.width),
        (":via", &mut limits.via),
        (":drill", &mut limits.drill),
        (":ring", &mut limits.ring),
        (":hole-gap", &mut limits.hole_gap),
        (":hole-clearance", &mut limits.hole_clearance),
        (":edge-clearance", &mut limits.edge_clearance),
        (":mask", &mut limits.mask),
    ]
}

fn read_limits(form: &mut Form) -> Result<Limits, ParseError> {
    let mut limits = Limits::default();
    for (label, limit) in labelled(&mut limits) {
        if form.has(label) {
            *limit = length(form, label)?;
        }
    }
    Ok(limits)
}

fn limits_node(mut limits: Limits) -> Node<'static> {
    let limits = labelled(&mut limits);
    let parts = limits.map(|(label, limit)| [Node::atom(label), Node::length(*limit)]);
    Node::list("limits", parts.into_iter().flatten())
}

fn read_making(form: &mut Form) -> Result<Making, ParseError> {
    let mut making = Making::default();
    if form.has(":thickness") {
        making.thickness = positive(form, ":thickness")?;
    }
    if form.has(":paste") {
        making.paste = length(form, ":paste")?;
    }
    if form.has(":vias") {
        making.open_vias = form.word::<OnVias>(":vias")? == OnVias::Open;
    }
    Ok(making)
}

fn making_node(making: &Making) -> Node<'static> {
    let vias = match making.open_vias {
        true => OnVias::Open,
        false => OnVias::Covered,
    };
    let parts = [
        Node::atom(":thickness"),
        Node::length(making.thickness),
        Node::atom(":paste"),
        Node::length(making.paste),
        Node::atom(":vias"),
        Node::atom(vias.as_str()),
    ];
    Node::list("making", parts)
}

fn read_teardrops(form: &mut Form) -> Result<Teardrops, ParseError> {
    let mut teardrops = Teardrops::default();
    let (_, words) = form.values(":on").unzip();
    for node in words.into_iter().flatten() {
        match node.as_atom()? {
            PADS => teardrops.pads = true,
            VIAS => teardrops.vias = true,
            _ => {
                let error = format!("`:on` is followed by some of {PADS}, {VIAS}");
                return Err(node.error(error));
            }
        }
    }
    for (label, value, known) in [
        (":length", &mut teardrops.length, Teardrops::LENGTHS),
        (":width", &mut teardrops.width, Teardrops::WIDTHS),
    ] {
        if let Some([node]) = form.optional::<1>(label)? {
            let percent = node.as_atom()?.parse().ok();
            let percent = percent.filter(|percent| known.contains(percent));
            *value = percent.ok_or_else(|| {
                let (least, most) = known.into_inner();
                node.error(format!("this is a whole number from {least} to {most}"))
            })?;
        }
    }
    Ok(teardrops)
}

const PADS: &str = "pads";
const VIAS: &str = "vias";

fn teardrops_node(teardrops: &Teardrops) -> Node<'static> {
    let on = [(teardrops.pads, PADS), (teardrops.vias, VIAS)].into_iter();
    let mut parts: Vec<Node> = on
        .filter(|(is_on, _)| *is_on)
        .map(|(_, word)| Node::atom(word))
        .collect();
    if !parts.is_empty() {
        parts.insert(0, Node::atom(":on"));
    }
    parts.extend([
        Node::atom(":length"),
        Node::atom(teardrops.length.to_string()),
        Node::atom(":width"),
        Node::atom(teardrops.width.to_string()),
    ]);
    Node::list("teardrops", parts)
}

fn part(form: &mut Form) -> Result<Part, ParseError> {
    let symbol = form.optional::<1>(":symbol")?;
    let caption = match form.optional::<4>(":caption")? {
        None => None,
        Some([x, y, size, turn]) => Some(Caption {
            at: nova_core::Point {
                x: x.as_length()?,
                y: y.as_length()?,
            },
            size: size.as_positive_length()?,
            turn: turn.as_angle()?,
        }),
    };
    let mut nets = BTreeMap::new();
    if let Some((_, values)) = form.values(":nets") {
        for pair in values.chunks(2) {
            let [land, net] = pair else {
                return Err(pair[0].error("a land needs a net after it"));
            };
            let number = land.as_atom()?.to_string();
            if nets.insert(number, net.as_string()?).is_some() {
                return Err(land.error("a land is given twice"));
            }
        }
    }
    Ok(Part {
        symbol: symbol.map(|[node]| node.as_id()).transpose()?,
        footprint: form.optional_string(":footprint")?,
        reference: form.required_string(":ref")?,
        at: form.point(":at")?,
        turn: {
            let [turn] = form.required(":turn")?;
            turn.as_angle()?
        },
        side: form.word(":side")?,
        caption,
        nets,
        locked: form.optional::<0>(":locked")?.is_some(),
    })
}

fn part_parts(part: &Part) -> Vec<Node<'_>> {
    let mut parts = Vec::new();
    if let Some(symbol) = part.symbol {
        parts.extend([Node::atom(":symbol"), Node::string(symbol.to_string())]);
    }
    if let Some(footprint) = &part.footprint {
        parts.extend([Node::atom(":footprint"), Node::string(footprint)]);
    }
    parts.extend([Node::atom(":ref"), Node::string(&part.reference)]);
    parts.extend(Node::point(":at", part.at));
    parts.extend([Node::atom(":turn"), Node::angle(part.turn)]);
    parts.extend(side_parts(part.side));
    if let Some(caption) = part.caption {
        parts.extend(Node::point(":caption", caption.at));
        parts.extend([Node::length(caption.size), Node::angle(caption.turn)]);
    }
    if part.locked {
        parts.push(Node::atom(":locked"));
    }
    if !part.nets.is_empty() {
        parts.push(Node::atom(":nets"));
        let nets = part.nets.iter();
        parts.extend(nets.flat_map(|(land, net)| [Node::atom(land), Node::string(net)]));
    }
    parts
}

/// `:side top`
fn side_parts(side: Side) -> [Node<'static>; 2] {
    [Node::atom(":side"), Node::atom(side.as_str())]
}

/// `:net "GND"`, if there is one.
fn net_parts(net: &Option<String>) -> Vec<Node<'_>> {
    match net {
        Some(net) => vec![Node::atom(":net"), Node::string(net)],
        None => Vec::new(),
    }
}

fn track(form: &mut Form) -> Result<Track, ParseError> {
    Ok(Track {
        from: form.point(":from")?,
        to: form.point(":to")?,
        width: positive(form, ":width")?,
        layer: match form.has(":side") {
            true => form.word::<Side>(":side")?.into(),
            false => {
                let [node] = form.required(":layer")?;
                layer(node)?
            }
        },
        net: form.optional_string(":net")?,
    })
}

fn track_parts(track: &Track) -> Vec<Node<'_>> {
    let mut parts = Node::point(":from", track.from).to_vec();
    parts.extend(Node::point(":to", track.to));
    parts.extend([Node::atom(":width"), Node::length(track.width)]);
    match track.layer.side() {
        Some(side) => parts.extend(side_parts(side)),
        None => parts.extend([Node::atom(":layer"), Node::atom(track.layer.to_string())]),
    }
    parts.extend(net_parts(&track.net));
    parts
}

fn via(form: &mut Form) -> Result<Via, ParseError> {
    let (from, to) = match form.optional::<2>(":layers")? {
        None => (Layer::Top, Layer::Bottom),
        Some([first, last]) => {
            let (from, to) = (layer(first)?, layer(last)?);
            if from >= to {
                return Err(first.error("a via goes from the front to the back"));
            }
            (from, to)
        }
    };
    Ok(Via {
        at: form.point(":at")?,
        size: positive(form, ":size")?,
        drill: positive(form, ":drill")?,
        from,
        to,
        net: form.optional_string(":net")?,
    })
}

fn via_parts(via: &Via) -> Vec<Node<'_>> {
    let mut parts = Node::point(":at", via.at).to_vec();
    parts.extend([Node::atom(":size"), Node::length(via.size)]);
    parts.extend([Node::atom(":drill"), Node::length(via.drill)]);
    if !via.is_through() {
        parts.push(Node::atom(":layers"));
        parts.extend([via.from, via.to].map(|layer| Node::atom(layer.to_string())));
    }
    parts.extend(net_parts(&via.net));
    parts
}

fn zone(form: &mut Form) -> Result<Zone, ParseError> {
    let joint = match form.optional::<2>(":thermal")? {
        Some([gap, spoke]) => Joint::Thermal {
            gap: gap.as_positive_length()?,
            spoke: spoke.as_positive_length()?,
        },
        None if form.optional::<0>(":apart")?.is_some() => Joint::Apart,
        None => Joint::Solid,
    };
    let rank = match form.optional::<1>(":rank")? {
        None => 0,
        Some([node]) => {
            let rank = node.as_atom()?.parse().ok();
            rank.ok_or_else(|| node.error("a rank is a whole number"))?
        }
    };
    let hatch = match form.optional::<3>(":hatch")? {
        None => None,
        Some([width, gap, turn]) => Some(Hatch {
            width: width.as_positive_length()?,
            gap: gap.as_positive_length()?,
            turn: turn.as_angle()?,
        }),
    };
    Ok(Zone {
        net: form.optional_string(":net")?,
        layers: layers(form)?,
        contour: contour(form)?,
        clearance: length(form, ":clearance")?,
        width: positive(form, ":width")?,
        joint,
        rank,
        hatch,
    })
}

fn zone_parts(zone: &Zone) -> Vec<Node<'_>> {
    let mut parts = net_parts(&zone.net);
    parts.extend(layer_parts(&zone.layers));
    parts.extend(contour_parts(&zone.contour));
    parts.extend([Node::atom(":clearance"), Node::length(zone.clearance)]);
    parts.extend([Node::atom(":width"), Node::length(zone.width)]);
    match zone.joint {
        Joint::Solid => {}
        Joint::Thermal { gap, spoke } => {
            parts.extend([
                Node::atom(":thermal"),
                Node::length(gap),
                Node::length(spoke),
            ]);
        }
        Joint::Apart => parts.push(Node::atom(":apart")),
    }
    if zone.rank != 0 {
        parts.extend([Node::atom(":rank"), Node::atom(zone.rank.to_string())]);
    }
    if let Some(Hatch { width, gap, turn }) = zone.hatch {
        parts.push(Node::atom(":hatch"));
        parts.extend([Node::length(width), Node::length(gap), Node::angle(turn)]);
    }
    parts
}

fn keepout(form: &mut Form) -> Result<Keepout, ParseError> {
    let Some((_, words)) = form.values(":no") else {
        return Err(form.error("`keepout` needs `:no`"));
    };
    let barred = words.iter().map(|node| {
        let word = node.as_atom()?;
        let known = (Barred::ALL.into_iter()).find(|barred| barred.as_str() == word);
        known.ok_or_else(|| {
            let words = Barred::ALL.map(Keyword::as_str).join(", ");
            node.error(format!("`:no` is followed by some of {words}"))
        })
    });
    Ok(Keepout {
        name: form.optional_string(":name")?.unwrap_or_default(),
        barred: barred.collect::<Result<_, _>>()?,
        layers: layers(form)?,
        contour: contour(form)?,
    })
}

fn keepout_parts(keepout: &Keepout) -> Vec<Node<'_>> {
    let mut parts = Vec::new();
    if !keepout.name.is_empty() {
        parts.extend([Node::atom(":name"), Node::string(&keepout.name)]);
    }
    parts.push(Node::atom(":no"));
    parts.extend((keepout.barred.iter()).map(|barred| Node::atom(barred.as_str())));
    parts.extend(layer_parts(&keepout.layers));
    parts.extend(contour_parts(&keepout.contour));
    parts
}

fn hole(form: &mut Form) -> Result<Hole, ParseError> {
    Ok(Hole {
        at: form.point(":at")?,
        turn: turn(form)?,
        drill: drill(form)?.ok_or_else(|| form.error("`hole` needs `:drill`"))?,
    })
}

fn hole_parts(hole: &Hole) -> Vec<Node<'_>> {
    let at = Node::point(":at", hole.at).to_vec();
    [at, turn_parts(hole.turn), drill_parts(hole.drill)].concat()
}

fn drawing(form: &mut Form) -> Result<Drawing, ParseError> {
    let plane = match (form.has(":side"), form.optional::<1>(":layer")?) {
        (false, None) => Plane::Note,
        (true, None) => Plane::Ink(form.word(":side")?),
        (false, Some([node])) => Plane::Copper(layer(node)?),
        (true, Some([node])) => {
            return Err(node.error("`:side` and `:layer` do not go together"));
        }
    };
    let net = match plane {
        Plane::Copper(_) => form.optional_string(":net")?,
        _ => None,
    };
    Ok(Drawing {
        plane,
        net,
        ink: ink(form)?,
    })
}

fn drawing_parts(drawing: &Drawing) -> Vec<Node<'_>> {
    let mut parts = match drawing.plane {
        Plane::Copper(layer) => {
            let mut parts = vec![Node::atom(":layer"), Node::atom(layer.to_string())];
            parts.extend(net_parts(&drawing.net));
            parts
        }
        Plane::Ink(side) => side_parts(side).to_vec(),
        Plane::Note => Vec::new(),
    };
    parts.extend(ink_parts(&drawing.ink));
    parts
}

fn dimension(form: &mut Form) -> Result<Dimension, ParseError> {
    let [away] = form.required(":away")?;
    Ok(Dimension {
        plane: match form.has(":side") {
            true => Plane::Ink(form.word(":side")?),
            false => Plane::Note,
        },
        measure: form.word(":measure")?,
        from: form.point(":from")?,
        to: form.point(":to")?,
        away: away.as_length()?,
        size: positive(form, ":size")?,
        width: positive(form, ":width")?,
    })
}

fn dimension_parts(dimension: &Dimension) -> Vec<Node<'_>> {
    let mut parts = match dimension.plane {
        Plane::Ink(side) => side_parts(side).to_vec(),
        // It is never in copper.
        Plane::Copper(_) | Plane::Note => Vec::new(),
    };
    parts.extend([
        Node::atom(":measure"),
        Node::atom(dimension.measure.as_str()),
    ]);
    parts.extend(Node::point(":from", dimension.from));
    parts.extend(Node::point(":to", dimension.to));
    for (label, length) in [
        (":away", dimension.away),
        (":size", dimension.size),
        (":width", dimension.width),
    ] {
        parts.extend([Node::atom(label), Node::length(length)]);
    }
    parts
}

/// Writes a board as `.nva_pcb` text.
///
/// # Errors
///
/// Returns [`FileError::Invalid`] if the text could not be read back as the
/// same board, for example if a track has no width.
pub fn serialize_pcb(board: &Board) -> Result<String, FileError> {
    /// Writes the objects of a kind, a line each.
    fn write_all<'b, T: Sync>(
        name: &'static str,
        objects: &'b BTreeMap<Uuid, T>,
        parts: fn(&'b T) -> Vec<Node<'b>>,
        text: &mut String,
    ) {
        let objects: Vec<(&Uuid, &'b T)> = objects.iter().collect();
        let node = |&(id, object): &(&Uuid, &'b T)| {
            let id = Node::string(id.to_string());
            Node::list(name, [id].into_iter().chain(parts(object)))
        };
        sexpr::write_lines(&objects, node, text);
    }
    let mut text = sexpr::document_start("board");
    let Rules {
        defaults,
        classes,
        custom,
        limits,
        making,
        levels,
    } = &board.rules;
    if board.layers != Board::LEAST_LAYERS {
        let count = Node::atom(board.layers.to_string());
        sexpr::write_line(&Node::list("layers", [count]), &mut text);
    }
    if *defaults != Sizes::default() {
        sexpr::write_line(&Node::list("defaults", size_parts(defaults)), &mut text);
    }
    for class in classes {
        sexpr::write_line(&class_node(class), &mut text);
    }
    for rule in custom {
        sexpr::write_line(&custom_rules::node(rule), &mut text);
    }
    if *limits != Limits::default() {
        sexpr::write_line(&limits_node(*limits), &mut text);
    }
    let teardrops = &making.teardrops;
    let plain = Making {
        teardrops: Teardrops::default(),
        ..*making
    };
    if plain != Making::default() {
        sexpr::write_line(&making_node(making), &mut text);
    }
    if *teardrops != Teardrops::default() {
        sexpr::write_line(&teardrops_node(teardrops), &mut text);
    }
    for level in remarks::level_nodes(levels) {
        sexpr::write_line(&level, &mut text);
    }
    if let Some(outline) = &board.outline {
        sexpr::write_line(&Node::list("outline", contour_parts(outline)), &mut text);
    }
    let cut: fn(&Contour) -> Vec<Node> = |contour| contour_parts(contour);
    write_all("cut", &board.cuts, cut, &mut text);
    write_all("part", &board.parts, part_parts, &mut text);
    write_all("track", &board.tracks, track_parts, &mut text);
    write_all("via", &board.vias, via_parts, &mut text);
    write_all("zone", &board.zones, zone_parts, &mut text);
    write_all("keepout", &board.keepouts, keepout_parts, &mut text);
    write_all("hole", &board.holes, hole_parts, &mut text);
    write_all("drawing", &board.drawings, drawing_parts, &mut text);
    let sizes = &board.dimensions;
    write_all("dimension", sizes, dimension_parts, &mut text);
    write_all("group", &board.groups, remarks::group_parts, &mut text);
    let parts = remarks::exception_parts;
    write_all("exception", &board.exceptions, parts, &mut text);
    text.push_str(")\n");
    check_written(text, board, parse_pcb_str)
}

/// Saves a board, replacing the file in one step.
///
/// # Errors
///
/// Returns the errors of [`serialize_pcb`], and [`FileError::Io`] if writing
/// fails. The old file is then kept.
pub fn save_pcb(path: impl AsRef<Path>, board: &Board) -> Result<(), FileError> {
    let text = serialize_pcb(board)?;
    write_replacing(path.as_ref(), &text)?;
    Ok(())
}
