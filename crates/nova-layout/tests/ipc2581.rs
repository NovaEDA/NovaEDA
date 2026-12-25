//! The file in the IPC-2581 format. It is held against what the schema of
//! revision C says, and read again to see whether it says what the board is.

#[path = "common/full.rs"]
mod full;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{Duration, SystemTime};

use full::{MM, id, is_near_edge, is_there, land, net, project, t};
use nova_core::{
    Build, Contour, Entry, FIRST_SHEET, Footprint, Id, LandKind, LandShape, Layer, Order, Part,
    PlacedSymbol, Point, Project, Side, Size, SymbolInfo, SymbolLibrary, Track,
};
use nova_layout::fab::{Fabrication, Form, Sheet};
use nova_layout::{Blob, Island};
use roxmltree::{Document, Node};

/// The last second of a leap day.
fn made() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_709_251_199)
}

fn written(project: &Project) -> String {
    Fabrication::new(project).ipc2581("demo", made())
}

/// The forms that have a name.
const SHAPE: &str = "Circle/Contour/Oval/RectCenter/RectRound/StandardPrimitiveRef";

/// What the schema says about each element: its attributes, and what is in it
/// in which order. `?` can be missing, `*` can be there any number of times and
/// `+` at least once. Of what is divided by `/` it is any.
const SCHEMA: &str = "
IPC-2581: revision | Content LogisticHeader HistoryRecord Bom* Ecad Avl?
Content: roleRef | FunctionMode StepRef* LayerRef* BomRef* AvlRef? DictionaryColor? DictionaryLineDesc? DictionaryFillDesc? DictionaryFont? DictionaryStandard? DictionaryUser?
FunctionMode: mode comment? |
StepRef: name |
LayerRef: name |
BomRef: name |
DictionaryLineDesc: units | EntryLineDesc*
EntryLineDesc: id | LineDesc
LineDesc: lineEnd lineWidth lineProperty? |
LineDescRef: id |
DictionaryStandard: units | EntryStandard*
EntryStandard: id | SHAPE
StandardPrimitiveRef: id |
Circle: diameter |
Oval: width height |
RectCenter: width height |
RectRound: width height radius upperRight? upperLeft? lowerRight? lowerLeft? |
Contour: | Polygon Cutout*
Polygon: | PolyBegin PolyStepSegment/PolyStepCurve+ Xform? LineDesc/LineDescRef? FillDesc/FillDescRef?
Cutout: | PolyBegin PolyStepSegment/PolyStepCurve+ Xform? LineDesc/LineDescRef? FillDesc/FillDescRef?
Polyline: | PolyBegin PolyStepSegment/PolyStepCurve+ LineDesc/LineDescRef
PolyBegin: x y |
PolyStepSegment: x y |
PolyStepCurve: x y centerX centerY clockwise |
Line: startX startY endX endY | LineDesc/LineDescRef
UserSpecial: | SHAPE/Line/Polyline*
LogisticHeader: | Role+ Enterprise+ Person+
Role: id roleFunction |
Enterprise: id code name? |
Person: name enterpriseRef roleRef |
HistoryRecord: number origination software lastChange | FileRevision ChangeRec*
FileRevision: fileRevisionId comment label? | SoftwarePackage
SoftwarePackage: name vendor revision | Certification+
Certification: certificationStatus |
Bom: name | BomHeader BomItem+
BomHeader: assembly revision | StepRef*
BomItem: OEMDesignNumberRef quantity pinCount? category internalPartNumber? description? | RefDes* Characteristics SpecRef*
RefDes: name packageRef? populate? layerRef? |
Characteristics: category | Textual*
Textual: definitionSource? textualCharacteristicName? textualCharacteristicValue? |
Ecad: name | CadHeader CadData
CadHeader: units | Spec*
CadData: | Layer+ Stackup* Step+
Layer: name layerFunction side polarity | SpecRef* Span? Profile*
Span: fromLayer? toLayer? |
Stackup: name overallThickness tolPlus tolMinus whereMeasured stackupStatus | SpecRef* StackupGroup*
StackupGroup: name thickness tolPlus tolMinus | StackupLayer*
StackupLayer: layerOrGroupRef thickness tolPlus tolMinus sequence? | SpecRef*
Step: name type? | NonstandardAttribute* PadStackDef* Datum Profile? StepRepeat* Package* Component* LogicalNet* PhyNetGroup* LayerFeature*
PadStackDef: name? | PadstackHoleDef* PadstackPadDef*
PadstackHoleDef: name diameter platingStatus plusTol minusTol x y |
PadstackPadDef: layerRef padUse | Xform? Location SHAPE
Datum: x y |
Location: x y |
Xform: xOffset? yOffset? rotation? mirror? |
Profile: | Polygon Cutout*
Package: name type pinOne? pinOneOrientation height? comment? | Outline PickupPoint? LandPattern? SilkScreen? AssemblyDrawing? Pin*
Outline: | Polygon LineDesc/LineDescRef
PickupPoint: x y |
Pin: number name? type electricalType? | Xform? Location? SHAPE
Component: refDes? packageRef? part layerRef mountType | NonstandardAttribute* Xform? Location
LogicalNet: name | PinRef+
PinRef: componentRef? pin |
PhyNetGroup: name optimized? | PhyNet+
PhyNet: name | PhyNetPoint+
PhyNetPoint: x y layerRef secondaryLayerRef? netNode exposure via? | Xform? SHAPE
LayerFeature: layerRef | Set+
Set: net? polarity? padUsage? geometry? geometryUsage? componentRef? | Pad/Hole/SlotCavity/Features*
Pad: padstackDefRef? | Xform? Location SHAPE PinRef?
Features: | Xform? Location* SHAPE/UserSpecial
Hole: name diameter platingStatus plusTol minusTol x y |
SlotCavity: name platingStatus plusTol minusTol | Location Xform? SHAPE
";

/// The words that some attributes are limited to.
const WORDS: &str = "
mode: USERDEF BOM STACKUP FABRICATION ASSEMBLY TEST STENCIL DFX
units: MILLIMETER MICRON INCH
roleFunction: SENDER OWNER RECEIVER DESIGNER ENGINEER BUYER OTHER
certificationStatus: ALPHA BETA CERTIFIED SELFTEST
category: ELECTRICAL PROGRAMMABLE MECHANICAL MATERIAL DOCUMENT
layerFunction: BOARD_OUTLINE CONDUCTOR DIELCORE DIELPREG DRILL ROUT SILKSCREEN SOLDERMASK SOLDERPASTE
side: TOP BOTTOM BOTH INTERNAL ALL NONE
polarity: POSITIVE NEGATIVE
whereMeasured: LAMINATE METAL MASK OTHER
stackupStatus: SPECIFIED PROPOSED APPROVED
platingStatus: PLATED NONPLATED VIA VIA_CAPPED
padUse: REGULAR ANTIPAD THERMAL OTHER
padUsage: TERMINATION VIA PLANE MASK TOOLING_HOLE THIEVING THERMAL_RELIEF FIDUCIAL NONE
geometryUsage: THIEVING THERMAL_RELIEF TEXT TEARDROP GRAPHIC NONE
mountType: SMT THMT EMBEDDED PRESSFIT WIRE_BONDED GLUED CLAMPED SOCKETED FORMED OTHER
electricalType: ELECTRICAL MECHANICAL UNDEFINED
netNode: END MIDDLE
exposure: EXPOSED COVERED_PRIMARY COVERED_SECONDARY COVERED
lineEnd: NONE ROUND SQUARE
populate: true false
clockwise: true false
mirror: true false
via: true false
";

/// Attributes that are numbers, and whether they can be negative.
const NUMBERS: [(&str, bool); 21] = [
    ("x", true),
    ("y", true),
    ("startX", true),
    ("startY", true),
    ("endX", true),
    ("endY", true),
    ("centerX", true),
    ("centerY", true),
    ("diameter", false),
    ("width", false),
    ("height", false),
    ("radius", false),
    ("lineWidth", false),
    ("rotation", false),
    ("plusTol", false),
    ("minusTol", false),
    ("tolPlus", false),
    ("tolMinus", false),
    ("thickness", false),
    ("overallThickness", false),
    ("sequence", false),
];

/// Names that things are known by, by the elements that have them, and where
/// they are used.
const KEYS: &str = "
Step.name: StepRef.name
Layer.name: LayerRef.name Component.layerRef LayerFeature.layerRef PhyNetPoint.layerRef PhyNetPoint.secondaryLayerRef RefDes.layerRef StackupLayer.layerOrGroupRef PadstackPadDef.layerRef Span.fromLayer Span.toLayer
Bom.name: BomRef.name
BomItem.OEMDesignNumberRef: Component.part
RefDes.name: PinRef.componentRef Component.refDes
Package.name: Component.packageRef RefDes.packageRef
PadStackDef.name: Pad.padstackDefRef
EntryStandard.id: StandardPrimitiveRef.id
EntryLineDesc.id: LineDescRef.id
Role.id: Person.roleRef Content.roleRef
Enterprise.id: Person.enterpriseRef
SlotCavity.name:
Hole.name:
LogicalNet.name:
PhyNet.name:
";

/// The lines of a table: a name and what is said about it.
fn table(text: &'static str) -> HashMap<&'static str, &'static str> {
    let lines = text.lines().filter(|line| !line.is_empty());
    let lines = lines.map(|line| line.split_once(':').unwrap());
    lines.collect()
}

/// Fails if the file is not as the schema wants it.
fn check(text: &str) {
    let document = Document::parse(text).unwrap();
    let root = document.root_element();
    let space = Some("http://webstds.ipc.org/2581");
    assert_eq!(root.tag_name().namespace(), space);
    assert_eq!(root.attribute("revision"), Some("C"));
    let (schema, words) = (table(SCHEMA), table(WORDS));
    let numbers = HashMap::from(NUMBERS);
    for node in root.descendants().filter(Node::is_element) {
        let name = node.tag_name().name();
        let rule = schema.get(name).unwrap_or_else(|| panic!("no {name}"));
        let (attributes, children) = rule.split_once('|').unwrap();
        let known: Vec<&str> = attributes.split_whitespace().collect();
        for wanted in known.iter().filter(|name| !name.ends_with('?')) {
            assert!(node.has_attribute(*wanted), "{name} without {wanted}");
        }
        for attribute in node.attributes() {
            if attribute.namespace().is_some() {
                continue;
            }
            let (key, value) = (attribute.name(), attribute.value());
            let is_known = known.iter().any(|name| name.trim_end_matches('?') == key);
            assert!(is_known, "{name} with {key}");
            if let Some(words) = words.get(key) {
                let is_word = words.split_whitespace().any(|word| word == value);
                assert!(is_word, "{name} {key} {value}");
            }
            if let Some(is_signed) = numbers.get(key) {
                let number: f64 = value.parse().unwrap();
                assert!(number.is_finite() && (*is_signed || number >= 0.0));
            }
            let is_name = ["name", "number", "refDes", "net", "id"].contains(&key);
            assert!(!is_name || !value.is_empty(), "{name} {key}");
            let is_free = ["Textual", "FileRevision", "HistoryRecord"].contains(&name);
            assert!(!is_name || is_free || !value.contains(':'), "{key} {value}");
        }
        let children = children.replace("SHAPE", SHAPE);
        let mut own = node.children().filter(Node::is_element).peekable();
        for wanted in children.split_whitespace() {
            let names: Vec<&str> = wanted
                .trim_end_matches(['?', '*', '+'])
                .split('/')
                .collect();
            let (least, most) = match wanted.chars().last() {
                Some('?') => (0, 1),
                Some('*') => (0, usize::MAX),
                Some('+') => (1, usize::MAX),
                _ => (1, 1),
            };
            let mut count = 0;
            while count < most
                && own
                    .next_if(|child| names.contains(&child.tag_name().name()))
                    .is_some()
            {
                count += 1;
            }
            assert!(count >= least, "{name} without {wanted}");
        }
        let left = own.next().map(|child| child.tag_name().name());
        assert_eq!(left, None, "in {name}");
    }

    let values = |of: &str| -> Vec<&str> {
        let (name, attribute) = of.split_once('.').unwrap();
        let nodes = root.descendants().filter(|node| node.has_tag_name(name));
        nodes.filter_map(|node| node.attribute(attribute)).collect()
    };
    for (key, users) in table(KEYS) {
        let names = values(key);
        let known: HashSet<&str> = names.iter().copied().collect();
        assert_eq!(known.len(), names.len(), "{key} is there twice");
        for user in users.split_whitespace() {
            for value in values(user) {
                assert!(known.contains(value), "{user} {value}");
            }
        }
    }
    let nets = [values("LogicalNet.name"), values("PhyNet.name")].concat();
    let known: BTreeSet<&str> = nets.iter().copied().collect();
    assert_eq!(known.len(), nets.len());
}

/// All elements with a name.
fn all<'a, 'i>(document: &'a Document<'i>, name: &'static str) -> Vec<Node<'a, 'i>> {
    let nodes = document.descendants();
    nodes.filter(|node| node.has_tag_name(name)).collect()
}

/// The first element with this name in another one.
fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|child| child.has_tag_name(name))
}

/// How something is put somewhere: first turned, then mirrored, then moved.
#[derive(Clone, Copy, Default)]
struct Moved {
    turn: f64,
    is_mirrored: bool,
    by: (f64, f64),
}

impl Moved {
    fn of(node: Node) -> Self {
        let mut moved = Moved::default();
        if let Some(form) = child(node, "Xform") {
            moved.turn = number(form, "rotation").to_radians();
            moved.is_mirrored = form.attribute("mirror") == Some("true");
        }
        if let Some(at) = child(node, "Location") {
            moved.by = (number(at, "x"), number(at, "y"));
        }
        moved
    }

    fn point(self, (x, y): (f64, f64)) -> (f64, f64) {
        let (sin, cos) = self.turn.sin_cos();
        let (x, y) = (x * cos - y * sin, x * sin + y * cos);
        let x = if self.is_mirrored { -x } else { x };
        (x + self.by.0, y + self.by.1)
    }
}

/// A number of an element, or zero.
fn number(node: Node, name: &str) -> f64 {
    let value = node.attribute(name);
    value.map_or(0.0, |value| value.parse().unwrap())
}

/// A point of the file as one of the board, where `y` grows downward.
fn on_board((x, y): (f64, f64)) -> Point {
    Point {
        x: (x * MM as f64).round() as i64,
        y: (-y * MM as f64).round() as i64,
    }
}

/// The points of a line, with many on its arcs.
fn path(node: Node) -> Vec<(f64, f64)> {
    let mut points: Vec<(f64, f64)> = Vec::new();
    for step in node.children().filter(Node::is_element) {
        let to = (number(step, "x"), number(step, "y"));
        match step.tag_name().name() {
            "PolyBegin" | "PolyStepSegment" => points.push(to),
            "PolyStepCurve" => {
                let middle = (number(step, "centerX"), number(step, "centerY"));
                let from = *points.last().unwrap();
                let angle = |point: (f64, f64)| (point.1 - middle.1).atan2(point.0 - middle.0);
                let radius = (from.0 - middle.0).hypot(from.1 - middle.1);
                let full = std::f64::consts::TAU;
                let mut way = (angle(to) - angle(from)).rem_euclid(full);
                if step.attribute("clockwise") == Some("true") {
                    way -= full;
                }
                points.extend((1..=100).map(|part| {
                    let at = angle(from) + way * f64::from(part) / 100.0;
                    (middle.0 + radius * at.cos(), middle.1 + radius * at.sin())
                }));
            }
            _ => {}
        }
    }
    points
}

/// A file that is read again.
struct Read<'a, 'i> {
    shapes: HashMap<&'a str, Node<'a, 'i>>,
    widths: HashMap<&'a str, f64>,
}

impl<'a, 'i> Read<'a, 'i> {
    fn new(document: &'a Document<'i>) -> Self {
        let shapes = all(document, "EntryStandard").into_iter().map(|entry| {
            let id = entry.attribute("id").unwrap();
            (id, entry.first_element_child().unwrap())
        });
        let widths = all(document, "EntryLineDesc").into_iter().map(|entry| {
            let line = child(entry, "LineDesc").unwrap();
            assert_eq!(line.attribute("lineEnd"), Some("ROUND"));
            (entry.attribute("id").unwrap(), number(line, "lineWidth"))
        });
        Read {
            shapes: shapes.collect(),
            widths: widths.collect(),
        }
    }

    fn width(&self, node: Node) -> i64 {
        let line = child(node, "LineDescRef").unwrap();
        (self.widths[line.attribute("id").unwrap()] * MM as f64).round() as i64
    }

    /// What an element with a form shows, with what is in it.
    fn forms(&self, node: Node<'a, 'i>, moved: Moved) -> Vec<Form> {
        let points = |points: Vec<(f64, f64)>| -> Vec<Point> {
            (points.into_iter())
                .map(|point| on_board(moved.point(point)))
                .collect()
        };
        let flash = |corners: Vec<(f64, f64)>, radius: f64| {
            vec![Form::Flash(Blob {
                core: points(corners),
                radius: (radius * MM as f64).round() as i64,
            })]
        };
        let (width, height) = (number(node, "width"), number(node, "height"));
        let around = |x: f64, y: f64| vec![(-x, -y), (x, -y), (x, y), (-x, y)];
        match node.tag_name().name() {
            "StandardPrimitiveRef" => self.forms(self.shapes[node.attribute("id").unwrap()], moved),
            "Circle" => flash(vec![(0.0, 0.0)], number(node, "diameter") / 2.0),
            "Oval" => {
                assert!(width >= height);
                let end = (width - height) / 2.0;
                flash(vec![(-end, 0.0), (end, 0.0)], height / 2.0)
            }
            "RectCenter" => flash(around(width / 2.0, height / 2.0), 0.0),
            "RectRound" => {
                for corner in ["upperLeft", "upperRight", "lowerLeft", "lowerRight"] {
                    assert_eq!(node.attribute(corner), Some("true"));
                }
                let radius = number(node, "radius");
                flash(around(width / 2.0 - radius, height / 2.0 - radius), radius)
            }
            "Contour" => {
                let mut lines = node.children().filter(Node::is_element).map(|line| {
                    let line = path(line);
                    assert_eq!(line.first(), line.last());
                    points(line)
                });
                vec![Form::Area(Island {
                    outline: lines.next().unwrap(),
                    holes: lines.collect(),
                })]
            }
            "Line" => vec![Form::Line {
                points: points(vec![
                    (number(node, "startX"), number(node, "startY")),
                    (number(node, "endX"), number(node, "endY")),
                ]),
                width: self.width(node),
            }],
            "Polyline" => vec![Form::Line {
                points: points(path(node)),
                width: self.width(node),
            }],
            "UserSpecial" => (node.children().filter(Node::is_element))
                .flat_map(|child| self.forms(child, moved))
                .collect(),
            other => panic!("{other}"),
        }
    }

    /// What a pad, a pin or a feature shows.
    fn shown(&self, node: Node<'a, 'i>) -> Vec<Form> {
        let known = ["Xform", "Location", "PinRef"];
        let mut shapes = node.children().filter(Node::is_element);
        let shape = shapes.find(|child| !known.contains(&child.tag_name().name()));
        self.forms(shape.unwrap(), Moved::of(node))
    }
}

#[test]
fn a_file_is_as_the_schema_wants_it() {
    check(&written(&project()));
    check(&written(&Project::default()));
    check(&written(&bought()));
}

#[test]
fn layers_show_what_is_drawn() {
    let project = project();
    let fab = Fabrication::new(&project);
    let text = fab.ipc2581("demo", made());
    let document = Document::parse(&text).unwrap();
    let read = Read::new(&document);
    let features = all(&document, "LayerFeature");
    for picture in &fab.pictures {
        let name = match picture.sheet {
            Sheet::Copper(Layer::Top) => "TOP",
            Sheet::Copper(Layer::Inner(1)) => "INNER1",
            Sheet::Copper(Layer::Inner(_)) => "INNER2",
            Sheet::Copper(Layer::Bottom) => "BOTTOM",
            Sheet::Mask(Side::Top) => "MASK_TOP",
            Sheet::Mask(Side::Bottom) => "MASK_BOTTOM",
            Sheet::Paste(Side::Top) => "PASTE_TOP",
            Sheet::Paste(Side::Bottom) => "PASTE_BOTTOM",
            Sheet::Ink(Side::Top) => "PRINT_TOP",
            Sheet::Ink(Side::Bottom) => "PRINT_BOTTOM",
            Sheet::Edge => "OUTLINE",
        };
        let mut own = features.iter();
        let layer = own.find(|node| node.attribute("layerRef") == Some(name));
        let mut pieces: Vec<(bool, Form)> = Vec::new();
        for set in layer.unwrap().children().filter(Node::is_element) {
            let is_clear = set.attribute("polarity") == Some("NEGATIVE");
            for node in set.children().filter(Node::is_element) {
                pieces.extend(read.shown(node).into_iter().map(|form| (is_clear, form)));
            }
        }
        let read: Vec<(bool, &Form)> = pieces.iter().map(|(is, form)| (*is, form)).collect();
        let own: Vec<(bool, &Form)> = (picture.pieces.iter())
            .map(|piece| (piece.is_clear, &piece.form))
            .collect();
        let mut on = 0;
        for x in (-100_000..30_500_000).step_by(170_003) {
            for y in (-2_500_000..20_500_000).step_by(130_007) {
                let point = Point { x, y };
                let is = is_there(&own, point);
                on += usize::from(is);
                assert!(
                    is_there(&read, point) == is || is_near_edge(&own, point),
                    "{name}: {point:?} is {is}"
                );
            }
        }
        assert!(on > 3, "{name}: {on}");
    }
}

#[test]
fn pins_of_parts_are_on_their_pads() {
    let text = written(&project());
    let document = Document::parse(&text).unwrap();
    let read = Read::new(&document);
    let packages = all(&document, "Package");
    let mut pins: HashMap<(&str, &str), (Moved, Vec<Form>)> = HashMap::new();
    for part in all(&document, "Component") {
        let is_it = |node: &&Node| node.attribute("name") == part.attribute("packageRef");
        let package = packages.iter().find(is_it).unwrap();
        let place = Moved::of(part);
        for pin in package.children().filter(|node| node.has_tag_name("Pin")) {
            let own = Moved::of(pin);
            let shape = pin.last_element_child().unwrap();
            // The form as it is in the package, and with it on the board.
            let forms = read.forms(shape, own);
            let forms = forms.into_iter().map(|form| moved_form(form, place));
            let key = (
                part.attribute("refDes").unwrap(),
                pin.attribute("number").unwrap(),
            );
            pins.insert(key, (place, forms.collect()));
        }
    }
    assert_eq!(pins.len(), 3 * 5);
    let mut seen = HashSet::new();
    for pad in all(&document, "Pad") {
        let Some(pin) = child(pad, "PinRef") else {
            continue;
        };
        let key = (
            pin.attribute("componentRef").unwrap(),
            pin.attribute("pin").unwrap(),
        );
        let (_, wanted) = &pins[&key];
        seen.insert(key);
        let there = read.shown(pad);
        let (own, wanted) = ([(false, &there[0])], [(false, &wanted[0])]);
        let area = there[0].area().unwrap();
        for x in (area.from.x - 100_000..area.to.x + 100_000).step_by(37_003) {
            for y in (area.from.y - 100_000..area.to.y + 100_000).step_by(41_011) {
                let point = Point { x, y };
                let is = is_there(&own, point);
                assert!(
                    is_there(&wanted, point) == is || is_near_edge(&own, point),
                    "{key:?} at {point:?}"
                );
            }
        }
    }
    assert_eq!(seen.len(), 3 * 5);
}

/// A form of a package where its part is.
fn moved_form(form: Form, place: Moved) -> Form {
    let points = |points: Vec<Point>| -> Vec<Point> {
        let moved = points.into_iter().map(|point| {
            let at = (point.x as f64 / MM as f64, -point.y as f64 / MM as f64);
            on_board(place.point(at))
        });
        moved.collect()
    };
    match form {
        Form::Flash(Blob { core, radius }) => Form::Flash(Blob {
            core: points(core),
            radius,
        }),
        Form::Area(Island { outline, holes }) => Form::Area(Island {
            outline: points(outline),
            holes: holes.into_iter().map(points).collect(),
        }),
        other => panic!("{other:?}"),
    }
}

#[test]
fn nets_list_their_pins_and_points() {
    let text = written(&project());
    let document = Document::parse(&text).unwrap();
    let nets: BTreeMap<&str, Vec<(&str, &str)>> = (all(&document, "LogicalNet").into_iter())
        .map(|net| {
            let pins = net.children().filter(Node::is_element).map(|pin| {
                let part = pin.attribute("componentRef").unwrap();
                (part, pin.attribute("pin").unwrap())
            });
            (net.attribute("name").unwrap(), pins.collect())
        })
        .collect();
    let of = |pin| ["U1", "U2", "U3"].map(|part| (part, pin)).to_vec();
    let wanted = BTreeMap::from([("GND", of("1")), ("IN*OUT", of("A,1"))]);
    assert_eq!(nets, wanted);

    // The pads on their sides, and the vias.
    let points = all(&document, "PhyNet").into_iter().find(|net| {
        let name = net.attribute("name").unwrap();
        name.starts_with("GND")
    });
    let mut points: Vec<[Option<&str>; 5]> = (points.unwrap().children())
        .filter(Node::is_element)
        .map(|point| {
            [
                "layerRef",
                "secondaryLayerRef",
                "netNode",
                "exposure",
                "via",
            ]
            .map(|name| point.attribute(name))
        })
        .collect();
    points.sort();
    let via = |from, to| {
        [
            Some(from),
            to,
            Some("MIDDLE"),
            Some("COVERED"),
            Some("true"),
        ]
    };
    let mut wanted = vec![
        [
            Some("TOP"),
            None,
            Some("END"),
            Some("COVERED_SECONDARY"),
            None,
        ],
        [
            Some("TOP"),
            None,
            Some("END"),
            Some("COVERED_SECONDARY"),
            None,
        ],
        [
            Some("BOTTOM"),
            None,
            Some("END"),
            Some("COVERED_PRIMARY"),
            None,
        ],
        via("TOP", Some("BOTTOM")),
        via("TOP", None),
        via("INNER1", None),
    ];
    wanted.sort();
    assert_eq!(points, wanted);
}

#[test]
fn holes_and_slots_are_on_layers_of_their_own() {
    let text = written(&project());
    let document = Document::parse(&text).unwrap();
    let layers: BTreeMap<&str, [&str; 3]> = (all(&document, "Layer").into_iter())
        .filter_map(|layer| {
            let span = child(layer, "Span")?;
            let about = [
                layer.attribute("layerFunction")?,
                span.attribute("fromLayer")?,
                span.attribute("toLayer")?,
            ];
            Some((layer.attribute("name")?, about))
        })
        .collect();
    let wanted = [
        ("DRILL_1-4", ["DRILL", "TOP", "BOTTOM"]),
        ("SLOT_1-4", ["ROUT", "TOP", "BOTTOM"]),
        ("DRILL_1-2", ["DRILL", "TOP", "INNER1"]),
        ("DRILL_2-3", ["DRILL", "INNER1", "INNER2"]),
        ("DRILL_1-4_UNPLATED", ["DRILL", "TOP", "BOTTOM"]),
    ];
    assert_eq!(layers, BTreeMap::from(wanted));

    let holes = |layer: &str| -> Vec<(String, [f64; 3])> {
        let features = all(&document, "LayerFeature").into_iter();
        let mut own = features.filter(|node| node.attribute("layerRef") == Some(layer));
        let nodes = own.next().unwrap().descendants();
        let mut holes: Vec<_> = nodes
            .filter(|node| node.has_tag_name("Hole"))
            .map(|hole| {
                let about = ["diameter", "x", "y"].map(|name| number(hole, name));
                let status = hole.attribute("platingStatus").unwrap();
                (status.to_string(), about)
            })
            .collect();
        holes.sort_by(|a, b| a.partial_cmp(b).unwrap());
        holes
    };
    let via = |x: f64| ("VIA".to_string(), [0.3, x, -9.0]);
    assert_eq!(holes("DRILL_1-4"), [via(12.0)]);
    assert_eq!(holes("DRILL_1-2"), [via(15.0)]);
    assert_eq!(holes("DRILL_2-3"), [via(16.0)]);
    let bare = holes("DRILL_1-4_UNPLATED");
    assert_eq!(bare.len(), 4);
    assert!(bare.contains(&("NONPLATED".to_string(), [3.0, 20.0, -15.0])));
    assert!(bare.contains(&("NONPLATED".to_string(), [1.0, 7.0, -3.0])));

    // That of the turned part goes as far to the right as it goes up.
    let read = Read::new(&document);
    let slots = all(&document, "SlotCavity");
    assert_eq!(slots.len(), 3);
    let has = |x, y| {
        let forms = slots.iter().flat_map(|slot| read.shown(*slot));
        let point = Point { x, y };
        forms.into_iter().any(|form| form.has(point))
    };
    // 1.2 mm long and 0.3 mm wide around 5, 8.
    assert!(has(5_590_000, 8 * MM) && has(4_410_000, 8 * MM));
    assert!(!has(5_610_000, 8 * MM) && !has(5 * MM, 8_160_000));
    // The one on the back is upright.
    assert!(has(3 * MM, 13_590_000) || has(9 * MM, 13_590_000));
}

#[test]
fn a_hole_is_where_it_is_drilled_through_its_pad() {
    // The pad is longer to the right of the hole than to the left.
    let mut long = land("1", LandKind::Thru, LandShape::Polygon, t(5, 5));
    long.outline = Contour::rectangle(t(-10, -5), t(30, 5));
    long.drill = Some(Size {
        width: MM / 2,
        height: MM / 2,
    });
    let mut project = Project::default();
    project.libraries.footprints.push(Footprint {
        name: "Long".into(),
        lands: vec![long],
        ..Footprint::default()
    });
    for (number, turn) in [(1, 0), (2, 30_000), (3, 290_000)] {
        let mut part = part("J1", "Long", None, t(100 * number as i64, 50));
        part.turn = turn;
        project.board.parts.insert(id(number), part);
    }
    let text = written(&project);
    check(&text);
    let document = Document::parse(&text).unwrap();
    let drilled: Vec<(f64, f64)> = (all(&document, "Hole").into_iter())
        .map(|hole| (number(hole, "x"), number(hole, "y")))
        .collect();
    assert_eq!(drilled.len(), 3);
    let stacks = all(&document, "PadStackDef");
    let mut count = 0;
    for pad in all(&document, "Pad") {
        let is_it = |node: &&Node| node.attribute("name") == pad.attribute("padstackDefRef");
        let stack = stacks.iter().find(is_it).unwrap();
        let hole = child(*stack, "PadstackHoleDef").unwrap();
        assert_eq!(number(hole, "diameter"), 0.5);
        let (x, y) = Moved::of(pad).point((number(hole, "x"), number(hole, "y")));
        let is_near = |at: &(f64, f64)| (at.0 - x).hypot(at.1 - y) < 1e-4;
        assert!(drilled.iter().any(is_near), "{x} {y} in {drilled:?}");
        count += 1;
    }
    // On both sides of the board.
    assert_eq!(count, 6);
}

/// A board with parts of a schematic: two alike, another of these that is left
/// out, one that has a code and one without a symbol.
fn bought() -> Project {
    let mut project = Project::default();
    project.libraries.footprints.push(Footprint {
        name: "R_0603".into(),
        lands: vec![
            land("1", LandKind::Smd, LandShape::Rect, t(-8, 0)),
            land("2", LandKind::Smd, LandShape::Rect, t(8, 0)),
        ],
        ..Footprint::default()
    });
    project.libraries.footprints.push(Footprint {
        name: "Logo".into(),
        ..Footprint::default()
    });
    let symbol = SymbolInfo {
        name: "Chip".into(),
        order: Some(Order {
            maker: "Some & Co".into(),
            code: "AB<12>".into(),
        }),
        ..SymbolInfo::default()
    };
    project.libraries.symbols.push(SymbolLibrary {
        name: "own".into(),
        entries: vec![Entry::Symbol(symbol)],
    });
    project.board.outline = Some(Contour::rectangle(t(0, 0), t(300, 200)));
    for (number, reference, value, lib, is_left_out) in [
        (1, "R10", "10k", None, false),
        (2, "R2", "10k", None, false),
        (3, "R3", "10k", None, true),
        (4, "U1", "Chip", Some("own/Chip"), false),
    ] {
        let symbol = PlacedSymbol {
            sheet: FIRST_SHEET,
            lib: lib.map(str::to_string),
            reference: reference.into(),
            value: value.into(),
            footprint: net("R_0603"),
            at: Point::default(),
            turn: 0,
            flip: false,
            build: Build {
                is_left_out,
                ..Build::default()
            },
        };
        project.schematic.symbols.insert(id(100 + number), symbol);
        let part = part(
            reference,
            "R_0603",
            Some(id(100 + number)),
            t(40 * number as i64, 50),
        );
        project.board.parts.insert(id(number), part);
    }
    let logo = part("G1", "Logo", None, t(200, 150));
    project.board.parts.insert(id(5), logo);
    project
}

fn part(reference: &str, footprint: &str, symbol: Option<Id>, at: Point) -> Part {
    Part {
        symbol,
        footprint: net(footprint),
        reference: reference.into(),
        at,
        ..Part::default()
    }
}

#[test]
fn what_is_bought_is_listed_with_what_is_left_out() {
    let text = written(&bought());
    let document = Document::parse(&text).unwrap();
    let items: Vec<_> = (all(&document, "BomItem").into_iter())
        .map(|item| {
            let parts = item.children().filter(|node| node.has_tag_name("RefDes"));
            let parts: Vec<_> = parts
                .map(|part| ["name", "populate"].map(|name| part.attribute(name).unwrap()))
                .collect();
            let about = ["quantity", "pinCount", "category"];
            let about = about.map(|name| item.attribute(name).unwrap());
            let texts = child(item, "Characteristics").unwrap().children();
            let texts: BTreeMap<_, _> = (texts.filter(Node::is_element))
                .map(|text| {
                    let of = |name| text.attribute(name).unwrap();
                    (
                        of("textualCharacteristicName"),
                        of("textualCharacteristicValue"),
                    )
                })
                .collect();
            (parts, about, texts)
        })
        .collect();
    assert_eq!(items.len(), 3);
    let (parts, about, texts) = &items[0];
    assert_eq!(
        (&parts[..], about),
        (&[["G1", "true"]][..], &["1", "0", "MECHANICAL"])
    );
    assert_eq!(texts, &BTreeMap::from([("Footprint", "Logo")]));
    let (parts, about, texts) = &items[1];
    assert_eq!(parts, &[["R2", "true"], ["R3", "false"], ["R10", "true"]]);
    assert_eq!(about, &["2", "2", "ELECTRICAL"]);
    assert_eq!(
        texts,
        &BTreeMap::from([("Value", "10k"), ("Footprint", "R_0603")])
    );
    let (parts, about, texts) = &items[2];
    assert_eq!(
        (&parts[..], about),
        (&[["U1", "true"]][..], &["1", "2", "ELECTRICAL"])
    );
    let wanted = [
        ("Value", "Chip"),
        ("Footprint", "R_0603"),
        ("Symbol", "own/Chip"),
        ("Manufacturer", "Some & Co"),
        ("Part number", "AB<12>"),
    ];
    assert_eq!(texts, &BTreeMap::from(wanted));

    // Each part says what is bought for it.
    let parts: Vec<_> = (all(&document, "Component").into_iter())
        .map(|part| ["refDes", "part", "mountType"].map(|name| part.attribute(name).unwrap()))
        .collect();
    let wanted = [
        ["G1", "Logo", "OTHER"],
        ["R2", "10k_R_0603", "SMT"],
        ["R3", "10k_R_0603", "SMT"],
        ["R10", "10k_R_0603", "SMT"],
        ["U1", "AB<12>", "SMT"],
    ];
    assert_eq!(parts, wanted);
}

#[test]
fn every_name_is_there_once() {
    let mut project = bought();
    let track = |name: &str| Track {
        from: t(10, 10),
        to: t(20, 10),
        width: MM / 5,
        layer: Layer::Top,
        net: net(name),
    };
    for (number, name) in ["A:B", "A_B", "A_B_2", "  "].into_iter().enumerate() {
        let number = number as u128;
        project.board.tracks.insert(id(50 + number), track(name));
        let mut twice = part("R1", "R_0603", None, t(100, 100 + 20 * number as i64));
        twice.nets = [("1".to_string(), name.to_string())].into();
        project.board.parts.insert(id(60 + number), twice);
    }
    let nameless = part("", "R_0603", None, t(250, 100));
    project.board.parts.insert(id(70), nameless);
    let text = written(&project);
    check(&text);
    let document = Document::parse(&text).unwrap();
    assert_eq!(all(&document, "Component").len(), 10);
    assert_eq!(all(&document, "LogicalNet").len(), 4);
}

#[test]
fn the_layers_together_are_as_thick_as_the_board() {
    let mut project = project();
    for (layers, thickness) in [(4, 1_600_000), (2, 800_001), (6, 100_000)] {
        project.board.layers = layers;
        project.board.rules.making.thickness = thickness;
        let text = written(&project);
        let document = Document::parse(&text).unwrap();
        let rows: Vec<(String, i64)> = (all(&document, "StackupLayer").into_iter())
            .map(|row| {
                let name = row.attribute("layerOrGroupRef").unwrap().to_string();
                (name, (number(row, "thickness") * MM as f64).round() as i64)
            })
            .collect();
        let sum: i64 = rows.iter().map(|(_, thickness)| thickness).sum();
        assert_eq!(sum, thickness, "{rows:?}");
        let stackup = all(&document, "Stackup")[0];
        let whole = (number(stackup, "overallThickness") * MM as f64).round() as i64;
        assert_eq!(whole, thickness);
        assert!(rows.iter().all(|(_, thickness)| *thickness > 0));
        assert_eq!(rows[0].0, "TOP");
        assert_eq!(rows.len(), usize::from(layers) * 2 - 1);
    }
}

#[test]
fn a_file_says_when_it_was_made_and_what_it_is_of() {
    let text = Fabrication::new(&project()).ipc2581("Drone: \"A\" & <B>\u{1}", made());
    check(&text);
    let document = Document::parse(&text).unwrap();
    let record = all(&document, "HistoryRecord")[0];
    let wanted = Some("2024-02-29T23:59:59Z");
    assert_eq!(record.attribute("origination"), wanted);
    let step = all(&document, "Step")[0];
    assert_eq!(step.attribute("name"), Some("Drone_ \"A\" & <B>_"));
    // The same board gives the same file.
    let again = Fabrication::new(&project()).ipc2581("Drone: \"A\" & <B>\u{1}", made());
    assert_eq!(text, again);
}
