//! Writing all of a board into one file, in the format IPC-2581. What is in it
//! and in which order is what the schema of revision C says.

mod xml;

use std::collections::{BTreeMap, HashMap};
use std::fmt::Display;
use std::hash::Hash;
use std::time::SystemTime;

use nova_core::{Contour, Footprint, Id, LandKind, Layer, Point, Side, beside};

use super::assembly::{Assembly, Mount, Names, pins};
use super::stamp::{Shape, Stamp, is_nothing};
use super::{Drilling, Fabrication, Form, Piece, Role, Sheet, civil_time, layer_number};
use crate::draw::{FULL_TURN, THIN};
use crate::{Bore, Owner, Place, area_of, footprint_marks, land as land_copper};
use xml::{Degrees, Mm, Values, Xml, is_unknown, up};

/// How thick the copper is at most. A design does not say it, and this is what
/// nearly all boards have.
const COPPER: i64 = 35_000;

/// What the file calls the one that it comes from.
const OWNER: &str = "Owner";
const UNKNOWN: &str = "UNKNOWN";

const SPACE: &str = "http://webstds.ipc.org/2581";
const SCHEMA: &str = "http://webstds.ipc.org/2581 http://webstds.ipc.org/2581/IPC-2581C.xsd";

pub(super) fn ipc2581(fab: &Fabrication, name: &str, made: SystemTime) -> String {
    let step = clean(name, "board");
    let bom = format!("{step}_BOM");
    let layers = layers(fab);
    let mut writer = Writer::new(fab);
    // It is in the first element of the file, which comes last here, as it
    // lists the forms that are used.
    writer.xml.open.push("IPC-2581");
    writer.bom(&step, &bom);
    writer.ecad(&step, &layers);

    let mut xml = Xml::default();
    xml.text += "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
    xml.open(
        "IPC-2581",
        &[
            ("revision", &"C"),
            ("xmlns", &SPACE),
            ("xmlns:xsi", &"http://www.w3.org/2001/XMLSchema-instance"),
            ("xsi:schemaLocation", &SCHEMA),
        ],
    );
    xml.open("Content", &[("roleRef", &OWNER)]);
    xml.put("FunctionMode", &[("mode", &"ASSEMBLY")]);
    xml.put("StepRef", &[("name", &step)]);
    for layer in &layers {
        xml.put("LayerRef", &[("name", &layer.name)]);
    }
    if !writer.assembly.items.is_empty() {
        xml.put("BomRef", &[("name", &bom)]);
    }
    let units: Values = &[("units", &"MILLIMETER")];
    xml.open("DictionaryLineDesc", units);
    for (number, width) in writer.widths.all.iter().enumerate() {
        xml.open("EntryLineDesc", &[("id", &line_name(number))]);
        let width: Values = &[("lineEnd", &"ROUND"), ("lineWidth", &Mm(*width))];
        xml.put("LineDesc", width);
        xml.close();
    }
    xml.close();
    xml.open("DictionaryStandard", units);
    for (number, shape) in writer.shapes.all.iter().enumerate() {
        xml.open("EntryStandard", &[("id", &shape_name(number))]);
        xml.shape(shape);
        xml.close();
    }
    xml.close();
    xml.close();
    about(&mut xml, made);
    xml.text += &writer.xml.text;
    xml.close();
    xml.text
}

/// Who made the file, when and with what. Nothing is told about the user.
fn about(xml: &mut Xml, made: SystemTime) {
    xml.open("LogisticHeader", &[]);
    xml.put("Role", &[("id", &OWNER), ("roleFunction", &"SENDER")]);
    xml.put("Enterprise", &[("id", &UNKNOWN), ("code", &"NONE")]);
    let person: Values = &[
        ("name", &UNKNOWN),
        ("enterpriseRef", &UNKNOWN),
        ("roleRef", &OWNER),
    ];
    xml.put("Person", person);
    xml.close();
    let [year, month, day, hour, minute, second] = civil_time(made);
    let made = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z");
    let record: Values = &[
        ("number", &"1"),
        ("origination", &made),
        ("software", &"Nova"),
        ("lastChange", &made),
    ];
    xml.open("HistoryRecord", record);
    let revision: Values = &[("fileRevisionId", &"1"), ("comment", &""), ("label", &"")];
    xml.open("FileRevision", revision);
    let package: Values = &[
        ("name", &"Nova Layout"),
        ("revision", &env!("CARGO_PKG_VERSION")),
        ("vendor", &"Nova"),
    ];
    xml.open("SoftwarePackage", package);
    xml.put("Certification", &[("certificationStatus", &"SELFTEST")]);
    for _ in 0..3 {
        xml.close();
    }
}

/// A layer as the file lists it.
struct Row {
    name: String,
    function: &'static str,
    side: &'static str,
    /// The first and the last layer of copper that it goes through.
    span: Option<(usize, usize)>,
}

/// All layers, from the front to the back, and then those that are not at one
/// height.
fn layers(fab: &Fabrication) -> Vec<Row> {
    let row = |name: String, function, side| Row {
        name,
        function,
        side,
        span: None,
    };
    let sheet = |sheet: Sheet| {
        let (function, side) = match sheet {
            Sheet::Copper(layer) => ("CONDUCTOR", layer.side()),
            Sheet::Mask(side) => ("SOLDERMASK", Some(side)),
            Sheet::Paste(side) => ("SOLDERPASTE", Some(side)),
            Sheet::Ink(side) => ("SILKSCREEN", Some(side)),
            Sheet::Edge => ("BOARD_OUTLINE", None),
        };
        let side = match (sheet, side) {
            (Sheet::Edge, _) => "ALL",
            (_, None) => "INTERNAL",
            (_, Some(Side::Top)) => "TOP",
            (_, Some(Side::Bottom)) => "BOTTOM",
        };
        row(sheet_name(sheet, fab.layers), function, side)
    };
    let mut rows: Vec<Row> = [Sheet::Paste, Sheet::Ink, Sheet::Mask]
        .map(|of| sheet(of(Side::Top)))
        .into();
    for number in 0..fab.layers {
        if number > 0 {
            // Those next to the outer layers are pressed on, and then it takes
            // turns.
            let is_core = fab.layers < 3 || number % 2 == 0;
            let function = if is_core { "DIELCORE" } else { "DIELPREG" };
            rows.push(row(dielectric_name(number), function, "INTERNAL"));
        }
        rows.push(sheet(Sheet::Copper(copper_layer(number, fab.layers))));
    }
    rows.extend([Sheet::Mask, Sheet::Ink, Sheet::Paste].map(|of| sheet(of(Side::Bottom))));
    if fab.pictures.iter().any(|own| own.sheet == Sheet::Edge) {
        rows.push(sheet(Sheet::Edge));
    }
    for drilling in &fab.drillings {
        for is_slot in [false, true] {
            if of_kind(drilling, is_slot).next().is_some() {
                rows.push(Row {
                    span: Some((drilling.from, drilling.to)),
                    ..row(
                        drill_name(drilling, is_slot),
                        if is_slot { "ROUT" } else { "DRILL" },
                        "ALL",
                    )
                });
            }
        }
    }
    rows
}

/// The layer of copper at a place counted from the front.
fn copper_layer(number: usize, layers: usize) -> Layer {
    match number {
        0 => Layer::Top,
        _ if number + 1 == layers => Layer::Bottom,
        _ => Layer::Inner(number as u8),
    }
}

fn sheet_name(sheet: Sheet, layers: usize) -> String {
    let of = |what: &str, side: Side| match side {
        Side::Top => format!("{what}TOP"),
        Side::Bottom => format!("{what}BOTTOM"),
    };
    match sheet {
        Sheet::Copper(layer) => match layer.side() {
            Some(side) => of("", side),
            None => format!("INNER{}", layer_number(layer, layers)),
        },
        Sheet::Mask(side) => of("MASK_", side),
        Sheet::Paste(side) => of("PASTE_", side),
        Sheet::Ink(side) => of("PRINT_", side),
        Sheet::Edge => "OUTLINE".to_string(),
    }
}

fn dielectric_name(number: usize) -> String {
    format!("DIELECTRIC_{number}")
}

fn drill_name(drilling: &Drilling, is_slot: bool) -> String {
    let what = if is_slot { "SLOT" } else { "DRILL" };
    let end = if drilling.is_plated { "" } else { "_UNPLATED" };
    format!("{what}_{}-{}{end}", drilling.from + 1, drilling.to + 1)
}

/// The holes that are slots, or those that are round.
fn of_kind(drilling: &Drilling, is_slot: bool) -> impl Iterator<Item = &Bore> {
    let bores = drilling.bores.iter();
    bores.filter(move |bore| (diameter(bore).is_none()) == is_slot)
}

/// How wide a round hole is.
fn diameter(bore: &Bore) -> Option<i64> {
    let is_round = bore.blob.core.windows(2).all(|ends| ends[0] == ends[1]);
    is_round.then_some(2 * bore.blob.radius)
}

fn line_name(number: usize) -> String {
    format!("LINE_{}", number + 1)
}

fn shape_name(number: usize) -> String {
    format!("SHAPE_{}", number + 1)
}

fn stack_name(number: usize) -> String {
    format!("PAD_{}", number + 1)
}

/// A name as the format allows it, or another one if nothing is left of it.
fn clean(name: &str, or: &str) -> String {
    let known = |letter: char| match letter {
        ':' => '_',
        _ if is_unknown(letter) => '_',
        _ => letter,
    };
    let name: String = name.trim().chars().map(known).collect();
    if name.is_empty() {
        or.to_string()
    } else {
        name
    }
}

/// Things that are listed once and then only named.
struct Known<T> {
    numbers: HashMap<T, usize>,
    all: Vec<T>,
}

impl<T: Clone + Eq + Hash> Known<T> {
    fn new() -> Self {
        Known {
            numbers: HashMap::new(),
            all: Vec::new(),
        }
    }

    /// The place of a thing in the list.
    fn number(&mut self, thing: T) -> usize {
        *self.numbers.entry(thing).or_insert_with_key(|thing| {
            self.all.push(thing.clone());
            self.all.len() - 1
        })
    }
}

/// A pad with a hole, or without one, on all layers that it is on.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Stack {
    shape: Shape,
    layers: Vec<usize>,
    /// How wide the hole is, how it is made, and where it is before the pad is
    /// turned.
    hole: Option<(i64, &'static str, Point)>,
}

/// A pad or a via of the board.
struct Pad {
    /// The place of its [`Stack`] in the list.
    stack: usize,
    stamp: Stamp,
    net: Option<u32>,
}

struct Writer<'f, 'p> {
    fab: &'f Fabrication<'p>,
    assembly: Assembly<'p>,
    xml: Xml,
    shapes: Known<Shape>,
    widths: Known<i64>,
    stacks: Known<Stack>,
    pads: BTreeMap<Owner, Pad>,
    /// The names of the nets, of the parts, of the footprints and of what is
    /// bought.
    nets: Vec<String>,
    net_names: Names,
    parts: HashMap<Id, String>,
    packages: HashMap<&'p str, String>,
    items: Vec<String>,
    /// How many holes there are up to now.
    holes: usize,
}

impl<'f, 'p> Writer<'f, 'p> {
    fn new(fab: &'f Fabrication<'p>) -> Self {
        let assembly = Assembly::new(fab.project, &fab.parts);
        let mut net_names = Names::default();
        let nets = fab.nets.iter();
        let nets = nets.map(|net| net_names.give(&clean(net, "NET"))).collect();
        let mut names = Names::default();
        let parts = assembly.placed.iter().map(|placed| {
            let name = clean(&placed.part.reference, "PART");
            (placed.id, names.give(&name))
        });
        let parts = parts.collect();
        let mut names = Names::default();
        let packages = assembly.footprints().into_iter();
        let packages = packages.map(|footprint| {
            let name = clean(&footprint.name, "PACKAGE");
            (footprint.name.as_str(), names.give(&name))
        });
        let packages = packages.collect();
        let mut names = Names::default();
        let items = assembly.items.iter();
        let items = items.map(|item| names.give(&clean(&item.name(), "PART")));
        let items = items.collect();
        let mut writer = Writer {
            fab,
            assembly,
            xml: Xml::default(),
            shapes: Known::new(),
            widths: Known::new(),
            stacks: Known::new(),
            pads: BTreeMap::new(),
            nets,
            net_names,
            parts,
            packages,
            items,
            holes: 0,
        };
        writer.find_pads();
        writer
    }

    /// Finds all pads and vias, and on which layers they are.
    fn find_pads(&mut self) {
        let mut found: BTreeMap<Owner, (Stamp, Option<u32>, Vec<usize>)> = BTreeMap::new();
        for picture in &self.fab.pictures {
            let Sheet::Copper(layer) = picture.sheet else {
                continue;
            };
            let number = layer_number(layer, self.fab.layers);
            for piece in &picture.pieces {
                if let (Form::Flash(blob), Some(owner)) = (&piece.form, piece.owner)
                    && matches!(owner, Owner::Land(..) | Owner::Via(_))
                    && !is_nothing(blob)
                {
                    let pad = found.entry(owner);
                    let pad = pad.or_insert_with(|| (Stamp::new(blob), piece.net, Vec::new()));
                    pad.2.push(number);
                }
            }
        }
        let bores = self.fab.drillings.iter().flat_map(|own| &own.bores);
        let bores: HashMap<Owner, &Bore> = bores.map(|bore| (bore.owner, bore)).collect();
        for (owner, (stamp, net, layers)) in found {
            let hole = bores.get(&owner).and_then(|bore| {
                let (width, middle) = (diameter(bore)?, bore.blob.middle());
                let (x, y) = (middle.x - stamp.at.x, middle.y - stamp.at.y);
                let back = (FULL_TURN - stamp.turn) % FULL_TURN;
                let at = beside(Point::default(), back, x, y);
                Some((width, status(bore), at))
            });
            let stack = self.stacks.number(Stack {
                shape: stamp.shape.clone(),
                layers,
                hole,
            });
            self.pads.insert(owner, Pad { stack, stamp, net });
        }
    }

    fn copper_name(&self, number: usize) -> String {
        let layer = copper_layer(number, self.fab.layers);
        sheet_name(Sheet::Copper(layer), self.fab.layers)
    }

    fn side_name(&self, side: Side) -> String {
        sheet_name(Sheet::Copper(side.into()), self.fab.layers)
    }

    /// What is bought, and for which parts.
    fn bom(&mut self, step: &str, name: &str) {
        if self.assembly.items.is_empty() {
            return;
        }
        self.xml.open("Bom", &[("name", &name)]);
        let header: Values = &[("assembly", &step), ("revision", &"1.0")];
        self.xml.open("BomHeader", header);
        self.xml.put("StepRef", &[("name", &step)]);
        self.xml.close();
        for (item, name) in self.assembly.items.iter().zip(&self.items) {
            let first = &self.assembly.placed[item.parts[0]];
            let pins = first.footprint.map_or(0, |footprint| pins(footprint).len());
            let category = match Mount::of(first.footprint) {
                Mount::Other => "MECHANICAL",
                Mount::Surface | Mount::Through => "ELECTRICAL",
            };
            let about: Values = &[
                ("OEMDesignNumberRef", name),
                ("quantity", &item.count),
                ("pinCount", &pins),
                ("category", &category),
            ];
            self.xml.open("BomItem", about);
            for placed in item.parts.iter().map(|at| &self.assembly.placed[*at]) {
                let layer = self.side_name(placed.part.side);
                let name = &self.parts[&placed.id];
                let mut about: Vec<(&str, &dyn Display)> = vec![("name", name)];
                let package = placed.footprint;
                let package = package.map(|footprint| &self.packages[footprint.name.as_str()]);
                if let Some(package) = package {
                    about.push(("packageRef", package));
                }
                about.push(("populate", &placed.is_fitted));
                about.push(("layerRef", &layer));
                self.xml.put("RefDes", &about);
            }
            self.xml.open("Characteristics", &[("category", &category)]);
            for (name, text) in &item.about {
                let about: Values = &[
                    ("definitionSource", &"Nova"),
                    ("textualCharacteristicName", name),
                    ("textualCharacteristicValue", text),
                ];
                self.xml.put("Textual", about);
            }
            self.xml.close();
            self.xml.close();
        }
        self.xml.close();
    }

    /// The board itself.
    fn ecad(&mut self, step: &str, layers: &[Row]) {
        self.xml.open("Ecad", &[("name", &"Design")]);
        self.xml.put("CadHeader", &[("units", &"MILLIMETER")]);
        self.xml.open("CadData", &[]);
        for layer in layers {
            let about: Values = &[
                ("name", &layer.name),
                ("layerFunction", &layer.function),
                ("side", &layer.side),
                // Also of a solder mask, which shows where it is open. That is
                // how other programs write it, and so how it is read.
                ("polarity", &"POSITIVE"),
            ];
            let Some((from, to)) = layer.span else {
                self.xml.put("Layer", about);
                continue;
            };
            self.xml.open("Layer", about);
            let (from, to) = (self.copper_name(from), self.copper_name(to));
            let span: Values = &[("fromLayer", &from), ("toLayer", &to)];
            self.xml.put("Span", span);
            self.xml.close();
        }
        self.stackup();
        self.xml
            .open("Step", &[("name", &step), ("type", &"BOARD")]);
        self.stacks();
        self.xml.point("Datum", Point::default());
        self.profile();
        for footprint in self.assembly.footprints() {
            self.package(footprint);
        }
        self.components();
        self.logical_nets();
        self.physical_nets();
        self.pictures();
        self.drillings();
        for _ in 0..3 {
            self.xml.close();
        }
    }

    /// How thick each layer is. The copper has its usual thickness, and what is
    /// between shares the rest. It is only a proposal, as a design says just
    /// how thick the board is.
    fn stackup(&mut self) {
        let whole = self.fab.project.board.rules.making.thickness;
        let count = self.fab.layers as i64;
        let gaps = (count - 1).max(1);
        let copper = COPPER.min(whole / (2 * (count + gaps)));
        let rest = whole - copper * count;
        let zero = Mm(0);
        let about: Values = &[
            ("name", &"STACKUP"),
            ("overallThickness", &Mm(whole)),
            ("tolPlus", &zero),
            ("tolMinus", &zero),
            ("whereMeasured", &"METAL"),
            ("stackupStatus", &"PROPOSED"),
        ];
        self.xml.open("Stackup", about);
        let about: Values = &[
            ("name", &"STACKUP_GROUP"),
            ("thickness", &Mm(whole)),
            ("tolPlus", &zero),
            ("tolMinus", &zero),
        ];
        self.xml.open("StackupGroup", about);
        let mut sequence = 0;
        let mut row = |xml: &mut Xml, name: String, thickness: i64| {
            sequence += 1;
            let about: Values = &[
                ("layerOrGroupRef", &name),
                ("thickness", &Mm(thickness)),
                ("tolPlus", &zero),
                ("tolMinus", &zero),
                ("sequence", &sequence),
            ];
            xml.put("StackupLayer", about);
        };
        for number in 0..self.fab.layers {
            if number > 0 {
                let own = number as i64;
                let thickness = rest * own / gaps - rest * (own - 1) / gaps;
                row(&mut self.xml, dielectric_name(number), thickness);
            }
            let name = self.copper_name(number);
            row(&mut self.xml, name, copper);
        }
        self.xml.close();
        self.xml.close();
    }

    /// All kinds of pads.
    fn stacks(&mut self) {
        let stacks = std::mem::take(&mut self.stacks.all);
        for (number, stack) in stacks.iter().enumerate() {
            let name = stack_name(number);
            self.xml.open("PadStackDef", &[("name", &name)]);
            if let Some((width, status, at)) = stack.hole {
                let about: Values = &[
                    ("name", &format!("HOLE_{}", number + 1)),
                    ("diameter", &Mm(width)),
                    ("platingStatus", &status),
                    ("plusTol", &Mm(0)),
                    ("minusTol", &Mm(0)),
                    ("x", &Mm(at.x)),
                    ("y", &up(at.y)),
                ];
                self.xml.put("PadstackHoleDef", about);
            }
            let shape = shape_name(self.shapes.number(stack.shape.clone()));
            for layer in &stack.layers {
                let layer = self.copper_name(*layer);
                let about: Values = &[("layerRef", &layer), ("padUse", &"REGULAR")];
                self.xml.open("PadstackPadDef", about);
                self.xml.point("Location", Point::default());
                self.xml.put("StandardPrimitiveRef", &[("id", &shape)]);
                self.xml.close();
            }
            self.xml.close();
        }
        self.stacks.all = stacks;
    }

    /// The edge of the board, with what is cut out of it.
    fn profile(&mut self) {
        let board = &self.fab.project.board;
        if board.outline.is_none() {
            return;
        }
        self.xml.open("Profile", &[]);
        for (id, contour) in board.edges() {
            let name = if id.is_none() { "Polygon" } else { "Cutout" };
            self.xml.open(name, &[]);
            self.xml.around(contour);
            self.xml.close();
        }
        self.xml.close();
    }

    /// A footprint as it is before it is put anywhere.
    fn package(&mut self, footprint: &'p Footprint) {
        let pins = pins(footprint);
        let first = pins
            .iter()
            .find(|land| ["1", "A1"].contains(&&*land.number));
        let first = first.or(pins.first());
        let first = first.map(|land| clean(&land.number, "PIN"));
        let name = &self.packages[footprint.name.as_str()];
        let mut about: Vec<(&str, &dyn Display)> = vec![("name", name), ("type", &"OTHER")];
        if let Some(first) = &first {
            about.push(("pinOne", first));
        }
        about.push(("pinOneOrientation", &"OTHER"));
        // The format wants a reason for each `OTHER`.
        let comment = footprint.about.as_deref().filter(|about| !about.is_empty());
        let comment = comment.unwrap_or("The kind of package is not known");
        about.push(("comment", &comment));
        self.xml.open("Package", &about);

        let around = footprint.keepout.clone().unwrap_or_else(|| {
            let marks = footprint_marks(footprint, &Place::LIBRARY);
            let area = area_of(&marks).unwrap_or_default();
            // One without anything is a dot that can still be seen.
            let (from, mut to) = (area.from, area.to);
            to.x = to.x.max(from.x + THIN);
            to.y = to.y.max(from.y + THIN);
            Contour::rectangle(from, to)
        });
        self.xml.open("Outline", &[]);
        self.xml.open("Polygon", &[]);
        self.xml.around(&around);
        self.xml.close();
        self.line_width(THIN);
        self.xml.close();
        self.xml.point("PickupPoint", Point::default());
        for land in pins {
            let blob = land_copper(land, &Place::LIBRARY);
            if is_nothing(&blob) {
                continue;
            }
            let stamp = Stamp::new(&blob);
            let kind = match land.kind {
                LandKind::Thru => "THRU",
                LandKind::Smd | LandKind::Back => "SURFACE",
            };
            let about: Values = &[
                ("number", &clean(&land.number, "PIN")),
                ("type", &kind),
                ("electricalType", &"ELECTRICAL"),
            ];
            self.xml.open("Pin", about);
            self.stamp(stamp);
            self.xml.close();
        }
        self.xml.close();
    }

    /// Where each part is.
    fn components(&mut self) {
        for placed in &self.assembly.placed {
            let part = placed.part;
            let layer = self.side_name(part.side);
            let mount = match Mount::of(placed.footprint) {
                Mount::Surface => "SMT",
                Mount::Through => "THMT",
                Mount::Other => "OTHER",
            };
            let mut about: Vec<(&str, &dyn Display)> = vec![("refDes", &self.parts[&placed.id])];
            let package = placed.footprint;
            let package = package.map(|footprint| &self.packages[footprint.name.as_str()]);
            if let Some(package) = package {
                about.push(("packageRef", package));
            }
            about.push(("part", &self.items[placed.item]));
            about.push(("layerRef", &layer));
            about.push(("mountType", &mount));
            self.xml.open("Component", &about);
            // On the back a turn is counted as it is seen from there, and what
            // comes of it is mirrored.
            let is_mirrored = part.side == Side::Bottom;
            let turn = match is_mirrored {
                true => (FULL_TURN - part.turn % FULL_TURN) % FULL_TURN,
                false => part.turn % FULL_TURN,
            };
            self.xml.place(part.at, turn, is_mirrored);
            self.xml.close();
        }
    }

    /// The part and the pin that a land is, if it has a number.
    fn pin(&self, owner: Owner) -> Option<(String, String)> {
        let (_, number) = self.fab.land(owner)?;
        let part = self.parts.get(&owner.id())?;
        (!number.is_empty()).then(|| (part.clone(), clean(number, "PIN")))
    }

    /// The pins that each net connects.
    fn logical_nets(&mut self) {
        let mut pins: BTreeMap<u32, Vec<(String, String)>> = BTreeMap::new();
        for (owner, pad) in &self.pads {
            if let (Some(net), Some(pin)) = (pad.net, self.pin(*owner)) {
                pins.entry(net).or_default().push(pin);
            }
        }
        for (net, mut pins) in pins {
            pins.sort_unstable();
            pins.dedup();
            let name = &self.nets[net as usize];
            self.xml.open("LogicalNet", &[("name", name)]);
            for (part, pin) in pins {
                self.xml
                    .put("PinRef", &[("componentRef", &part), ("pin", &pin)]);
            }
            self.xml.close();
        }
    }

    /// The places at which each net can be reached to test it.
    fn physical_nets(&mut self) {
        let mut nets: BTreeMap<u32, Vec<Owner>> = BTreeMap::new();
        for (owner, pad) in &self.pads {
            if let Some(net) = pad.net {
                nets.entry(net).or_default().push(*owner);
            }
        }
        if nets.is_empty() {
            return;
        }
        let is_open = self.fab.project.board.rules.making.open_vias;
        self.xml.open("PhyNetGroup", &[("name", &"NETS")]);
        for (net, owners) in nets {
            let name = format!("{}_PHY", self.nets[net as usize]);
            let name = self.net_names.give(&name);
            self.xml.open("PhyNet", &[("name", &name)]);
            for owner in owners {
                let pad = &self.pads[&owner];
                let layers = &self.stacks.all[pad.stack].layers;
                let is_via = matches!(owner, Owner::Via(_));
                let last = self.fab.layers - 1;
                let [front, back] = [0, last].map(|outer| layers.contains(&outer));
                let exposure = match (front, back) {
                    _ if is_via && !is_open => "COVERED",
                    (true, true) => "EXPOSED",
                    (true, false) => "COVERED_SECONDARY",
                    (false, true) => "COVERED_PRIMARY",
                    (false, false) => "COVERED",
                };
                let layer = self.copper_name(layers.first().copied().unwrap_or(0));
                let other = self.copper_name(last);
                let (x, y) = (Mm(pad.stamp.at.x), up(pad.stamp.at.y));
                let mut about: Vec<(&str, &dyn Display)> =
                    vec![("x", &x), ("y", &y), ("layerRef", &layer)];
                if front && back {
                    about.push(("secondaryLayerRef", &other));
                }
                about.push(("netNode", if is_via { &"MIDDLE" } else { &"END" }));
                about.push(("exposure", &exposure));
                if is_via {
                    about.push(("via", &true));
                }
                self.xml.open("PhyNetPoint", &about);
                if pad.stamp.turn != 0 {
                    let turn = Degrees(pad.stamp.turn);
                    self.xml.put("Xform", &[("rotation", &turn)]);
                }
                let shape = shape_name(self.shapes.number(pad.stamp.shape.clone()));
                self.xml.put("StandardPrimitiveRef", &[("id", &shape)]);
                self.xml.close();
            }
            self.xml.close();
        }
        self.xml.close();
    }

    /// What is on each layer.
    fn pictures(&mut self) {
        let fab = self.fab;
        for picture in &fab.pictures {
            let pieces = picture.pieces.iter();
            let pieces: Vec<&Piece> = pieces.filter(|piece| is_there(&piece.form)).collect();
            if pieces.is_empty() {
                continue;
            }
            let name = sheet_name(picture.sheet, fab.layers);
            self.xml.open("LayerFeature", &[("layerRef", &name)]);
            let is_copper = matches!(picture.sheet, Sheet::Copper(_));
            let kind = |piece: &Piece| {
                let is_drop =
                    is_copper && piece.role == Role::Track && matches!(piece.form, Form::Area(_));
                (piece.net, piece.role, piece.is_clear, is_drop)
            };
            for pieces in pieces.chunk_by(|a, b| kind(a) == kind(b)) {
                let (net, role, is_clear, is_drop) = kind(pieces[0]);
                let mut about: Vec<(&str, &dyn Display)> = Vec::new();
                if let Some(net) = net {
                    about.push(("net", &self.nets[net as usize]));
                }
                if is_clear {
                    about.push(("polarity", &"NEGATIVE"));
                }
                match role {
                    Role::Via => about.push(("padUsage", &"VIA")),
                    Role::ThruPad | Role::SmdPad => about.push(("padUsage", &"TERMINATION")),
                    Role::Zone | Role::Track | Role::Drawing => {}
                }
                if is_drop {
                    about.push(("geometryUsage", &"TEARDROP"));
                }
                self.xml.open("Set", &about);
                for piece in pieces {
                    self.piece(piece, is_copper);
                }
                self.xml.close();
            }
            self.xml.close();
        }
    }

    fn piece(&mut self, piece: &Piece, is_copper: bool) {
        if let Form::Flash(blob) = &piece.form {
            let pad = piece.owner.filter(|_| is_copper);
            let pad = pad.and_then(|owner| Some((owner, self.pads.get(&owner)?)));
            let Some((owner, pad)) = pad else {
                self.feature(Stamp::new(blob));
                return;
            };
            let (stack, stamp) = (stack_name(pad.stack), pad.stamp.clone());
            self.xml.open("Pad", &[("padstackDefRef", &stack)]);
            self.stamp(stamp);
            if let Some((part, pin)) = self.pin(owner) {
                self.xml
                    .put("PinRef", &[("componentRef", &part), ("pin", &pin)]);
            }
            self.xml.close();
            return;
        }
        if let Form::Line { points, width } = &piece.form
            && points.iter().all(|point| *point == points[0])
        {
            self.feature(Stamp {
                shape: Shape::Round(*width),
                at: points[0],
                turn: 0,
            });
            return;
        }
        self.xml.open("Features", &[]);
        self.xml.point("Location", Point::default());
        self.xml.open("UserSpecial", &[]);
        match &piece.form {
            Form::Line { points, width } => {
                if let [from, to] = points[..] {
                    let ends: Values = &[
                        ("startX", &Mm(from.x)),
                        ("startY", &up(from.y)),
                        ("endX", &Mm(to.x)),
                        ("endY", &up(to.y)),
                    ];
                    self.xml.open("Line", ends);
                } else {
                    self.xml.open("Polyline", &[]);
                    for (number, point) in points.iter().enumerate() {
                        let step = if number == 0 {
                            "PolyBegin"
                        } else {
                            "PolyStepSegment"
                        };
                        self.xml.point(step, *point);
                    }
                }
                self.line_width(*width);
                self.xml.close();
            }
            Form::Around { contour, width } => {
                self.xml.open("Polyline", &[]);
                self.xml.around(contour);
                self.line_width(*width);
                self.xml.close();
            }
            Form::Area(island) => self.xml.island(island),
            Form::Flash(_) => {}
        }
        self.xml.close();
        self.xml.close();
    }

    /// A form that is on a layer without being a pad.
    fn feature(&mut self, stamp: Stamp) {
        self.xml.open("Features", &[]);
        self.stamp(stamp);
        self.xml.close();
    }

    /// Where a form is, and which one it is.
    fn stamp(&mut self, stamp: Stamp) {
        self.xml.place(stamp.at, stamp.turn, false);
        let shape = shape_name(self.shapes.number(stamp.shape));
        self.xml.put("StandardPrimitiveRef", &[("id", &shape)]);
    }

    fn line_width(&mut self, width: i64) {
        let name = line_name(self.widths.number(width));
        self.xml.put("LineDescRef", &[("id", &name)]);
    }

    /// The holes and the slots.
    fn drillings(&mut self) {
        let fab = self.fab;
        for drilling in &fab.drillings {
            for is_slot in [false, true] {
                let bores: Vec<&Bore> = of_kind(drilling, is_slot).collect();
                if bores.is_empty() {
                    continue;
                }
                let name = drill_name(drilling, is_slot);
                self.xml.open("LayerFeature", &[("layerRef", &name)]);
                let stack = |pads: &BTreeMap<Owner, Pad>, bore: &Bore| {
                    pads.get(&bore.owner).map(|pad| pad.stack)
                };
                let is_same = |a: &&Bore, b: &&Bore| {
                    a.net == b.net && stack(&self.pads, a) == stack(&self.pads, b)
                };
                let groups: Vec<&[&Bore]> = bores.chunk_by(is_same).collect();
                for bores in groups {
                    self.bores(bores);
                }
                self.xml.close();
            }
        }
    }

    /// Holes of one net and one kind.
    fn bores(&mut self, bores: &[&Bore]) {
        let stack = self.pads.get(&bores[0].owner);
        let stack = stack.map(|pad| stack_name(pad.stack));
        let mut about: Vec<(&str, &dyn Display)> = Vec::new();
        if let Some(net) = bores[0].net {
            about.push(("net", &self.nets[net as usize]));
        }
        if let Some(stack) = &stack {
            about.push(("geometry", stack));
        }
        self.xml.open("Set", &about);
        for bore in bores {
            self.holes += 1;
            let name = format!("H{}", self.holes);
            let (status, zero) = (status(bore), Mm(0));
            let mut about: Vec<(&str, &dyn Display)> = vec![
                ("name", &name),
                ("platingStatus", &status),
                ("plusTol", &zero),
                ("minusTol", &zero),
            ];
            if let Some(width) = diameter(bore) {
                let at = bore.blob.middle();
                let (width, x, y) = (Mm(width), Mm(at.x), up(at.y));
                about.extend([("diameter", &width as &dyn Display), ("x", &x), ("y", &y)]);
                self.xml.put("Hole", &about);
                continue;
            }
            let stamp = Stamp::new(&bore.blob);
            self.xml.open("SlotCavity", &about);
            // Here the place comes before the turn.
            self.xml.point("Location", stamp.at);
            if stamp.turn != 0 {
                let turn = Degrees(stamp.turn);
                self.xml.put("Xform", &[("rotation", &turn)]);
            }
            self.xml.shape(&stamp.shape);
            self.xml.close();
        }
        self.xml.close();
    }
}

/// Whether there is something of a form to be seen.
fn is_there(form: &Form) -> bool {
    match form {
        Form::Flash(blob) => !is_nothing(blob),
        Form::Line { points, .. } => !points.is_empty(),
        Form::Area(island) => island.outline.len() > 2,
        Form::Around { contour, .. } => !contour.corners.is_empty(),
    }
}

/// How the inside of a hole is made.
fn status(bore: &Bore) -> &'static str {
    match bore.owner {
        Owner::Via(_) => "VIA",
        _ if bore.is_plated => "PLATED",
        _ => "NONPLATED",
    }
}
