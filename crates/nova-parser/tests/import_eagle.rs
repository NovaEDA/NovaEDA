use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use nova_core::{
    Align, Barred, Caption, Contour, Direction, Hatch, Ink, InkShape, Joint, LabelKind, LandKind,
    LandShape, Layer, Limits, Measure, Net, NetClass, PinKind, Plane, Point, Side, Sizes, Text,
    Via, Zone, check_design, nets, text_width,
};
use nova_parser::import::{ImportedDesign, import_design, save_design};
use nova_parser::parser::project::open_project;
use uuid::Uuid;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("nova-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        fs::write(self.0.join(name), text).unwrap();
    }

    fn import(&self, name: &str) -> ImportedDesign {
        import_design(self.0.join(name)).unwrap_or_else(|error| panic!("{error}"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const PACKAGES: &str = r#"<packages>
  <package name="R0603">
    <description>&lt;b&gt;RESISTOR&lt;/b&gt;&lt;p&gt; chip</description>
    <wire x1="-1" y1="0.8" x2="1" y2="0.8" width="0.2" layer="21"/>
    <wire x1="-1" y1="0.8" x2="1" y2="0.8" width="0.2" layer="51"/>
    <rectangle x1="-2" y1="-1" x2="2" y2="1.5" layer="39"/>
    <smd name="1" x="-0.85" y="0.1" dx="1" dy="1.1" layer="1"/>
    <smd name="2" x="0.85" y="0.1" dx="1.1" dy="1" layer="1" rot="R90"/>
    <text x="0" y="0" size="1" layer="25">&gt;NAME</text>
  </package>
  <package name="DIL3">
    <pad name="1" x="-2.54" y="0" drill="0.8" shape="square"/>
    <pad name="2" x="0" y="0" drill="0.8" diameter="1.5" shape="long" rot="R90"/>
    <pad name="3" x="2.54" y="0" drill="0.8" diameter="1.5" shape="octagon"/>
    <hole x="0" y="5" drill="3"/>
  </package>
</packages>"#;

/// The library that the sheets of these tests use.
fn library() -> String {
    format!(
        r#"<library name="my">{PACKAGES}
<symbols>
  <symbol name="R">
    <wire x1="-2.54" y1="-0.889" x2="2.54" y2="-0.889" width="0.254" layer="94"/>
    <pin name="1" x="-5.08" y="0" visible="off" length="short" direction="pas"/>
    <pin name="2" x="5.08" y="0" visible="off" length="short" direction="pas" rot="R180"/>
  </symbol>
  <symbol name="CORNER">
    <pin name="A" x="2.54" y="5.08" length="point" rot="R270"/>
  </symbol>
  <symbol name="GATE">
    <rectangle x1="-2.54" y1="-2.54" x2="2.54" y2="2.54" layer="94"/>
    <pin name="IN" x="-5.08" y="0" length="short" direction="in"/>
    <pin name="!OUT" x="5.08" y="0" length="short" direction="oc" rot="R180"/>
  </symbol>
  <symbol name="POWER">
    <pin name="VCC@1" x="0" y="7.62" length="middle" direction="pwr" rot="R270"/>
    <pin name="GND" x="0" y="-7.62" length="middle" direction="pwr" rot="R90"/>
  </symbol>
  <symbol name="GND"><pin name="GND" x="0" y="2.54" length="short" direction="sup" rot="R270"/></symbol>
  <symbol name="FRAME"><wire x1="0" y1="0" x2="100" y2="0" width="0.4" layer="94"/></symbol>
</symbols>
<devicesets>
  <deviceset name="R_*" prefix="R" uservalue="yes">
    <description>&lt;b&gt;Resistor&lt;/b&gt;&amp;nbsp;of any kind&lt;p&gt;More text</description>
    <gates><gate name="G$1" symbol="R" x="0" y="0"/></gates>
    <devices><device name="0603" package="R0603">
      <connects><connect gate="G$1" pin="1" pad="1"/><connect gate="G$1" pin="2" pad="2"/></connects>
      <technologies><technology name="HP"><attribute name="TOL" value="1%"/></technology></technologies>
    </device></devices>
  </deviceset>
  <deviceset name="CORNER" prefix="J">
    <gates><gate name="G$1" symbol="CORNER" x="0" y="0"/></gates>
    <devices><device name=""><technologies><technology name=""/></technologies></device></devices>
  </deviceset>
  <deviceset name="DUAL" prefix="IC">
    <gates>
      <gate name="A" symbol="GATE" x="0" y="0"/><gate name="B" symbol="GATE" x="0" y="0"/>
      <gate name="P" symbol="POWER" x="0" y="0" addlevel="request"/>
    </gates>
    <devices><device name="N" package="DIL3">
      <connects>
        <connect gate="A" pin="IN" pad="1"/><connect gate="A" pin="!OUT" pad="2"/>
        <connect gate="B" pin="IN" pad="4"/><connect gate="B" pin="!OUT" pad="5"/>
        <connect gate="P" pin="VCC@1" pad="8"/><connect gate="P" pin="GND" pad="3 7"/>
      </connects>
      <technologies><technology name=""/></technologies>
    </device></devices>
  </deviceset>
  <deviceset name="GND" prefix="GND">
    <gates><gate name="1" symbol="GND" x="0" y="0"/></gates>
    <devices><device name=""><technologies><technology name=""/></technologies></device></devices>
  </deviceset>
  <deviceset name="FRAME">
    <gates><gate name="G$1" symbol="FRAME" x="0" y="0"/></gates>
    <devices><device name=""><technologies><technology name=""/></technologies></device></devices>
  </deviceset>
</devicesets></library>"#
    )
}

fn file(drawing: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE eagle SYSTEM \"eagle.dtd\">\n\
         <eagle version=\"9.6.2\"><drawing>{drawing}</drawing></eagle>\n"
    )
}

/// A schematic. Each sheet is its instances and its nets.
fn schematic(parts: &str, sheets: &[(&str, &str)]) -> String {
    let sheets: String = (sheets.iter())
        .map(|(instances, nets)| {
            format!(
                "<sheet><plain/><instances>{instances}</instances><busses/><nets>{nets}</nets></sheet>"
            )
        })
        .collect();
    file(&format!(
        "<schematic><libraries>{}</libraries><parts>{parts}</parts><sheets>{sheets}</sheets></schematic>",
        library()
    ))
}

fn part(name: &str, set: &str, device: &str, more: &str) -> String {
    format!(
        "<part name=\"{name}\" library=\"my\" deviceset=\"{set}\" device=\"{device}\" {more}/>\n"
    )
}

fn resistor(name: &str) -> String {
    part(name, "R_*", "0603", "technology=\"HP\" value=\"10k\"")
}

fn instance(part: &str, gate: &str, x: f64, y: f64, rot: &str) -> String {
    format!("<instance part=\"{part}\" gate=\"{gate}\" x=\"{x}\" y=\"{y}\" rot=\"{rot}\"/>\n")
}

fn net(name: &str, segments: &[&str]) -> String {
    let segments: String = (segments.iter())
        .map(|segment| format!("<segment>{segment}</segment>"))
        .collect();
    format!("<net name=\"{name}\" class=\"0\">{segments}</net>\n")
}

fn pin(part: &str, gate: &str, pin: &str) -> String {
    format!("<pinref part=\"{part}\" gate=\"{gate}\" pin=\"{pin}\"/>")
}

fn wire(x1: f64, y1: f64, x2: f64, y2: f64) -> String {
    format!("<wire x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\" width=\"0.15\" layer=\"91\"/>")
}

fn mm(x: f64, y: f64) -> Point {
    let nanometers = |value: f64| (value * 1e6).round() as i64;
    Point {
        x: nanometers(x),
        y: nanometers(y),
    }
}

/// The pins of each net with more than one, or with a name, such as `R1.2`.
fn connections(design: &ImportedDesign) -> BTreeMap<String, Vec<String>> {
    let symbols = &design.project.schematic.symbols;
    let pins = |net: &Net| -> Vec<String> {
        (net.pins.iter())
            .map(|pin| format!("{}.{}", symbols[&pin.symbol].reference, pin.number))
            .collect()
    };
    (nets(&design.project).iter())
        .filter(|net| net.pins.len() > 1 || !net.labels.is_empty())
        .map(|net| (net.name.clone(), pins(net)))
        .collect()
}

fn expect(design: &ImportedDesign, wanted: &[(&str, &[&str])]) {
    let wanted: BTreeMap<String, Vec<String>> = (wanted.iter())
        .map(|(name, pins)| {
            let pins = pins.iter().map(|pin| pin.to_string()).collect();
            (name.to_string(), pins)
        })
        .collect();
    assert_eq!(connections(design), wanted);
}

/// Where a pin of a symbol is on the sheet, and which way it points.
fn pin_of(design: &ImportedDesign, reference: &str, number: &str) -> (Point, nova_core::Pin) {
    let project = &design.project;
    let symbol = (project.schematic.symbols.values())
        .find(|symbol| symbol.reference == reference)
        .unwrap();
    let info = project
        .libraries
        .symbol(symbol.lib.as_deref().unwrap())
        .unwrap();
    let mut pins = info.pins_by_unit();
    let (unit, pin) = pins.find(|(_, pin)| pin.number == number).unwrap();
    let mut units = project.schematic.units.values();
    let unit = units.find(|placed| Some(&*placed.unit) == unit);
    let shown = unit.map_or_else(|| symbol.clone(), |unit| symbol.as_unit(unit));
    (shown.place(pin.at).unwrap(), pin.clone())
}

#[test]
fn takes_over_a_sheet() {
    let dir = TempDir::new();
    let parts = resistor("R1") + &resistor("R2") + &part("FRAME1", "FRAME", "", "");
    let instances = instance("R1", "G$1", 20.32, 50.8, "R0")
        + &instance("R2", "G$1", 40.64, 50.8, "R0")
        + &instance("FRAME1", "G$1", 0.0, 0.0, "R0");
    let middle = [
        pin("R1", "G$1", "2"),
        pin("R2", "G$1", "1"),
        wire(25.4, 50.8, 35.56, 50.8),
    ];
    let end = pin("R2", "G$1", "2") + &wire(45.72, 50.8, 50.8, 50.8);
    let nets = net("N$1", &[&middle.concat()]) + &net("!RESET", &[&end]);
    dir.write("a.sch", schematic(&parts, &[(&instances, &nets)]));
    let design = dir.import("a.sch");
    let project = &design.project;

    // A net that only has a number needs no label.
    let found = connections(&design);
    assert_eq!(found["/RESET"], ["R2.2"]);
    assert_eq!(found.len(), 2);
    assert!(found.values().any(|pins| pins[..] == ["R1.2", "R2.1"]));
    assert_eq!(project.schematic.labels.len(), 1);

    assert_eq!(project.name, "a");
    assert_eq!(project.schematic.symbols.len(), 2);
    let (at, pin) = pin_of(&design, "R1", "1");
    // EAGLE counts upward, Nova downward.
    assert_eq!(at, mm(15.24, -50.8));
    assert_eq!((pin.length, pin.toward), (2_540_000, Direction::Right));
    let symbol = (project.schematic.symbols.values().next()).unwrap();
    assert_eq!(symbol.lib.as_deref(), Some("eagle/my/R_HP0603"));
    assert_eq!(symbol.value, "10k");
    assert_eq!(symbol.footprint.as_deref(), Some("R0603"));
    let info = project.libraries.symbol("eagle/my/R_HP0603").unwrap();
    assert_eq!(info.prefix.as_deref(), Some("R"));
    assert_eq!(info.about.as_deref(), Some("Resistor of any kind"));
    assert_eq!(info.fields[0].name, "TOL");
    assert_eq!(project.libraries.footprints[0].name, "R0603");
    assert_eq!(check_design(project), []);
    let notes = design.notes.join("\n");
    assert!(notes.contains("1 frame"), "{notes}");
}

#[test]
fn pins_are_where_eagle_has_them() {
    // The pin is 2.54 to the right and 5.08 above the origin of the symbol.
    // It is turned counter-clockwise first and mirrored left to right then.
    let cases = [
        ("R0", (2.54, 5.08)),
        ("R90", (-5.08, 2.54)),
        ("R180", (-2.54, -5.08)),
        ("R270", (5.08, -2.54)),
        ("MR0", (-2.54, 5.08)),
        ("MR90", (5.08, 2.54)),
        ("MR180", (2.54, -5.08)),
        ("MR270", (-5.08, -2.54)),
    ];
    for (rot, (x, y)) in cases {
        let dir = TempDir::new();
        let parts = part("J1", "CORNER", "", "");
        let instances = instance("J1", "G$1", 50.8, 25.4, rot);
        dir.write("a.sch", schematic(&parts, &[(&instances, "")]));
        let (at, _) = pin_of(&dir.import("a.sch"), "J1", "A");
        assert_eq!(at, mm(50.8 + x, -(25.4 + y)), "{rot}");
    }
}

#[test]
fn nets_go_over_all_sheets() {
    let dir = TempDir::new();
    let parts = resistor("R1") + &resistor("R2");
    let first = instance("R1", "G$1", 20.32, 50.8, "R0");
    let second = instance("R2", "G$1", 20.32, 50.8, "R0");
    let one = pin("R1", "G$1", "2") + &wire(25.4, 50.8, 35.56, 50.8);
    // Two lines of one segment that EAGLE joins by name only.
    let two = pin("R2", "G$1", "2")
        + &wire(25.4, 50.8, 35.56, 50.8)
        + &pin("R2", "G$1", "1")
        + &wire(15.24, 50.8, 10.16, 50.8);
    let sheets = [
        (first.as_str(), &*net("N$1", &[&one])),
        (second.as_str(), &*net("N$1", &[&two])),
    ];
    dir.write("a.sch", schematic(&parts, &sheets));
    let design = dir.import("a.sch");
    expect(&design, &[("N$1", &["R1.2", "R2.1", "R2.2"])]);
    // Names reach everywhere in EAGLE.
    let schematic = &design.project.schematic;
    let kinds: Vec<_> = schematic.labels.values().map(|label| label.kind).collect();
    assert_eq!(kinds, [LabelKind::Global; 3]);
    let sheets: Vec<(&str, &str)> = (schematic.sheets.iter())
        .map(|sheet| (sheet.name.as_str(), sheet.file.as_str()))
        .collect();
    let second = ("Sheet 2", "sheets/Sheet 2.nva_sch");
    assert_eq!(sheets, [("", ""), second]);
    let places: Vec<_> = (schematic.symbols.values())
        .map(|symbol| (symbol.reference.as_str(), symbol.at, symbol.sheet))
        .collect();
    let at = mm(20.32, -50.8);
    for (reference, place) in [("R1", 0), ("R2", 1)] {
        assert!(places.contains(&(reference, at, schematic.sheets[place].id)));
    }
}

#[test]
fn gates_become_units_and_power_is_connected() {
    let dir = TempDir::new();
    let parts = part("IC1", "DUAL", "N", "") + &part("GND1", "GND", "", "") + &resistor("R1");
    let instances = instance("IC1", "A", 20.32, 50.8, "R0")
        + &instance("IC1", "B", 20.32, 25.4, "MR0")
        + &instance("R1", "G$1", 50.8, 50.8, "R0")
        + &instance("GND1", "1", 60.96, 48.26, "R0");
    let ground = pin("R1", "G$1", "2") + &pin("GND1", "1", "GND");
    let ground = ground + &wire(55.88, 50.8, 60.96, 50.8);
    let out = pin("IC1", "A", "!OUT") + &pin("R1", "G$1", "1") + &wire(25.4, 50.8, 45.72, 50.8);
    // The gates are drawn facing each other.
    let loop_ = pin("IC1", "B", "IN") + &wire(25.4, 25.4, 30.48, 25.4);
    let nets = net("AGND", &[&ground]) + &net("N$1", &[&out]) + &net("IN_B", &[&loop_]);
    dir.write("a.sch", schematic(&parts, &[(&instances, &nets)]));
    let design = dir.import("a.sch");
    let found = connections(&design);
    // The supply gate is on no sheet. EAGLE connects it by the names of its
    // pins, of which `GND` has two pads.
    assert_eq!(found["VCC"], ["IC1.8"]);
    assert_eq!(found["GND"], ["IC1.3", "IC1.7"]);
    assert_eq!(found["AGND"], ["R1.2"]);
    assert_eq!(found["IN_B"], ["IC1.4"]);
    assert!(found.values().any(|pins| pins[..] == ["IC1.2", "R1.1"]));

    let labels = &design.project.schematic.labels;
    let ground = labels.values().find(|label| label.name == "AGND").unwrap();
    assert_eq!(
        (ground.kind, ground.at),
        (LabelKind::Ground, mm(60.96, -50.8))
    );
    assert_eq!(design.project.schematic.symbols.len(), 2);
    let units = design.project.schematic.units.values();
    let mut units: Vec<_> = units.map(|unit| unit.unit.as_str()).collect();
    units.sort_unstable();
    assert_eq!(units, ["B", "P"]);
    let (_, out) = pin_of(&design, "IC1", "2");
    assert_eq!(out.name.as_deref(), Some("/OUT"));
    assert_eq!(out.kind, PinKind::OpenDrain);
    let (at, input) = pin_of(&design, "IC1", "4");
    // It is mirrored where it is placed, not in the library.
    assert_eq!((at, input.toward), (mm(25.4, -25.4), Direction::Right));
    assert_eq!(check_design(&design.project), []);
}

const BOARD: &str = r#"<plain>
  <wire x1="0" y1="0" x2="40" y2="0" width="0" layer="20"/>
  <wire x1="40" y1="0" x2="40" y2="20" width="0" layer="20"/>
  <wire x1="40" y1="20" x2="0" y2="20" width="0" layer="20"/>
  <wire x1="0" y1="20" x2="0" y2="0" width="0" layer="20"/>
  <text x="1" y="1" size="1" layer="21">Hello</text>
</plain>
<elements>
  <element name="R1" library="my" package="R0603" value="10k" x="10" y="5" locked="yes" rot="R90"/>
  <element name="R2" library="my" package="R0603" value="10k" x="20" y="5" rot="MR90"/>
  <element name="IC1" library="my" package="DIL3" value="" x="30" y="10"/>
</elements>
<signals>
  <signal name="A">
    <contactref element="R1" pad="1"/>
    <wire x1="10" y1="5" x2="12" y2="5" width="0.25" layer="1"/>
    <wire x1="12" y1="5" x2="14" y2="7" width="0.25" layer="16" curve="90"/>
    <wire x1="12" y1="5" x2="14" y2="7" width="0.25" layer="2"/>
    <wire x1="12" y1="5" x2="14" y2="7" width="0" layer="19"/>
    <via x="12" y="5" extent="1-16" drill="0.3"/>
    <polygon width="0.2" layer="1"><vertex x="0" y="0"/><vertex x="1" y="0"/><vertex x="1" y="1"/></polygon>
  </signal>
</signals>"#;

fn board() -> String {
    file(&format!(
        "<board>{}</board>",
        BOARD.replacen(
            "<elements>",
            &format!("<libraries><library name=\"my\">{PACKAGES}</library></libraries><elements>"),
            1
        )
    ))
}

#[test]
fn takes_over_a_board() {
    let dir = TempDir::new();
    dir.write("a.brd", board());
    let design = dir.import("a.brd");
    let board = &design.project.board;
    let outline = board.outline.as_ref().unwrap().as_rectangle().unwrap();
    assert_eq!((outline.from, outline.to), (mm(0.0, -20.0), mm(40.0, 0.0)));

    let part = |reference: &str| {
        let mut parts = board.parts.values();
        parts.find(|part| part.reference == reference).unwrap()
    };
    assert_eq!((part("R1").at, part("R1").turn), (mm(10.0, -5.0), 90_000));
    assert_eq!(
        (part("R1").side, part("R2").side),
        (Side::Top, Side::Bottom)
    );
    assert_eq!((part("R1").locked, part("R2").locked), (true, false));
    // Land 1 is 0.85 to the left and 0.1 above. A quarter turn puts it below
    // and to the left, and the mirror to the right.
    let land = |reference: &str| {
        let part = part(reference);
        let name = part.footprint.as_ref().unwrap();
        let mut footprints = design.project.libraries.footprints.iter();
        let land = footprints.find(|f| f.name == *name).unwrap().lands[0].at;
        let x = if part.side == Side::Bottom {
            -land.x
        } else {
            land.x
        };
        let place = nova_core::PlacedSymbol {
            sheet: nova_core::FIRST_SHEET,
            lib: None,
            unit: None,
            reference: String::new(),
            value: String::new(),
            footprint: None,
            fields: Default::default(),
            at: part.at,
            turn: part.turn,
            flip: false,
            build: Default::default(),
            spice: Default::default(),
            swaps: Default::default(),
        };
        place.place(Point { x, y: land.y }).unwrap()
    };
    assert_eq!(land("R1"), mm(9.9, -4.15));
    assert_eq!(land("R2"), mm(20.1, -4.15));

    let footprints = &design.project.libraries.footprints;
    let chip = footprints.iter().find(|f| f.name == "R0603").unwrap();
    assert_eq!(chip.about.as_deref(), Some("RESISTOR"));
    assert_eq!(chip.lands[0].at, mm(-0.85, -0.1));
    // A quarter turn only has its sides the other way round.
    for land in &chip.lands {
        assert_eq!((land.size.width, land.size.height), (1_000_000, 1_100_000));
        assert_eq!(land.turn, 0);
        assert_eq!((land.kind, land.shape), (LandKind::Smd, LandShape::Rect));
    }
    assert_eq!((chip.ink.len(), chip.ink[0].width), (1, 200_000));
    let holes = footprints.iter().flat_map(|footprint| &footprint.holes);
    let holes: Vec<_> = holes.map(|hole| (hole.at, hole.drill.width)).collect();
    assert_eq!(holes, [(mm(0.0, -5.0), 3_000_000)]);
    let keepout = chip.keepout.as_ref().unwrap().as_rectangle().unwrap();
    assert_eq!((keepout.from, keepout.to), (mm(-2.0, -1.5), mm(2.0, 1.0)));
    let row = footprints.iter().find(|f| f.name == "DIL3").unwrap();
    let lands: Vec<_> = (row.lands.iter())
        .map(|land| {
            let drill = land.drill.unwrap();
            assert_eq!(drill.width, drill.height);
            (land.shape, land.size.width, land.size.height, drill.width)
        })
        .collect();
    // Without a diameter it is a quarter of the hole more on each side, but
    // at least 0.254.
    assert_eq!(
        lands,
        [
            (LandShape::Rect, 1_308_000, 1_308_000, 800_000),
            (LandShape::Oval, 1_500_000, 3_000_000, 800_000),
            (LandShape::Circle, 1_500_000, 1_500_000, 800_000),
        ]
    );

    let top: Vec<_> = (board.tracks.values())
        .filter(|track| track.layer == Layer::Top)
        .collect();
    assert_eq!(top.len(), 1);
    assert_eq!((top[0].from, top[0].to), (mm(10.0, -5.0), mm(12.0, -5.0)));
    // The curve bends around the point above its start.
    let bottom: Vec<_> = (board.tracks.values())
        .filter(|track| track.layer == Layer::Bottom)
        .collect();
    assert!(bottom.len() > 1);
    for track in bottom {
        for end in [track.from, track.to] {
            let (x, y) = ((end.x - 12_000_000) as f64, (end.y + 7_000_000) as f64);
            assert!((x.hypot(y) - 2e6).abs() < 10.0);
        }
    }
    assert_eq!(
        (board.layers, board.vias.len(), board.zones.len()),
        (3, 1, 1)
    );
}

const COPPER: &str = r#"<plain>
  <rectangle x1="0" y1="0" x2="40" y2="20" layer="20"/>
  <circle x="5" y="5" radius="1" width="0" layer="20"/>
  <text x="1" y="2" size="1" ratio="10" layer="22" rot="MR90" align="center-left">Back</text>
  <wire x1="1" y1="1" x2="2" y2="1" width="0.1" layer="48"/>
  <wire x1="1" y1="1" x2="2" y2="1" width="0.1" layer="29"/>
  <hole x="3" y="4" drill="2.5"/>
  <rectangle x1="1" y1="1" x2="2" y2="2" layer="43"/>
  <rectangle x1="1" y1="1" x2="2" y2="2" layer="42"/>
</plain>
<classes>
  <class number="0" name="default" width="0" drill="0"/>
  <class number="1" name="Power" width="0.5" drill="0.4"><clearance class="1" value="0.3"/></class>
</classes>
<designrules name="rules">
  <param name="layerSetup" value="(1+2*15+16)"/>
  <param name="mdWireWire" value="6mil"/><param name="msWidth" value="0.16mm"/>
  <param name="msDrill" value="0.25mm"/><param name="rvViaOuter" value="0.25"/>
  <param name="rlMinViaOuter" value="0.2mm"/><param name="rlMaxViaOuter" value="20mil"/>
  <param name="mdCopperDimension" value="0.5mm"/><param name="mdDrill" value="0.3mm"/>
  <param name="mlMinStopFrame" value="0.06mm"/><param name="mlMinCreamFrame" value="0.01mm"/><param name="slThermalIsolate" value="0.25mm"/>
</designrules>
<elements>
  <element name="R1" library="my" package="R0603" value="10k" x="10" y="5" rot="R90"/>
  <element name="R2" library="my" package="R0603" value="10k" x="20" y="5" smashed="yes" rot="MR90">
    <attribute name="VALUE" x="20" y="9" size="0.8" layer="28" rot="MR0"/>
    <attribute name="NAME" x="20" y="7" size="0.8" layer="26" rot="MR0" align="center"/>
  </element>
  <element name="R3" library="my" package="R0603" value="10k" x="30" y="5" smashed="yes"/>
</elements>
<signals>
  <signal name="!A" class="1">
    <contactref element="R1" pad="1"/><contactref element="R2" pad="2"/>
    <wire x1="10" y1="5" x2="12" y2="5" width="0.25" layer="2"/>
    <wire x1="10" y1="5" x2="12" y2="5" width="0.25" layer="15"/>
    <via x="12" y="5" extent="1-15" drill="0.3"/>
    <via x="13" y="5" extent="1-16" drill="0.3" diameter="0.6"/>
    <polygon width="0.2" layer="1" isolate="0.3" rank="2"><vertex x="0" y="0"/><vertex x="1" y="0"/><vertex x="1" y="1"/></polygon>
    <polygon width="0.3" layer="16" pour="hatch" spacing="1" thermals="no"><vertex x="0" y="0"/><vertex x="1" y="0"/><vertex x="1" y="1"/></polygon>
    <polygon width="0.2" layer="2" pour="cut"><vertex x="0" y="0"/><vertex x="1" y="0"/><vertex x="1" y="1"/></polygon>
  </signal>
</signals>"#;

fn copper(drawing: &str) -> String {
    let libraries = format!("<libraries><library name=\"my\">{PACKAGES}</library></libraries>");
    let drawing = drawing.replacen("<elements>", &format!("{libraries}<elements>"), 1);
    file(&format!("<board>{drawing}</board>"))
}

#[test]
fn takes_over_the_copper_of_a_board() {
    let dir = TempDir::new();
    dir.write("a.brd", copper(COPPER));
    let design = dir.import("a.brd");
    let board = &design.project.board;
    let net = Some("/A".to_string());
    assert_eq!(board.layers, 4);

    let part = |reference: &str| {
        let mut parts = board.parts.values();
        parts.find(|part| part.reference == reference).unwrap()
    };
    let nets = |land: &str| BTreeMap::from([(land.to_string(), "/A".to_string())]);
    assert_eq!(
        (&part("R1").nets, &part("R2").nets),
        (&nets("1"), &nets("2"))
    );
    // Unless it was moved it is where the package has it.
    let from_package = Caption {
        at: Point {
            x: text_width("R1", 1_000_000) / 2,
            y: -500_000,
        },
        size: 1_000_000,
        turn: 0,
    };
    assert_eq!(part("R1").caption, Some(from_package));
    let moved = Caption {
        at: mm(2.0, 0.0),
        size: 800_000,
        turn: 270_000,
    };
    assert_eq!(part("R2").caption, Some(moved));
    assert_eq!(part("R3").caption, None);

    let mut tracks: Vec<_> = board
        .tracks
        .values()
        .map(|track| (track.layer, &track.net))
        .collect();
    tracks.sort();
    assert_eq!(tracks, [(Layer::Inner(1), &net), (Layer::Inner(2), &net)]);
    let via = |x| {
        board
            .vias
            .values()
            .find(|via| via.at == mm(x, -5.0))
            .unwrap()
    };
    let expected = Via {
        at: mm(12.0, -5.0),
        size: 700_000,
        drill: 300_000,
        from: Layer::Top,
        to: Layer::Inner(2),
        net: net.clone(),
    };
    assert_eq!(via(12.0), &expected);
    assert!(via(13.0).is_through() && via(13.0).size == 600_000);

    let zone = |layer| {
        let mut zones = board.zones.values();
        zones.find(|zone| zone.layers.contains(&layer)).unwrap()
    };
    let corners = [mm(0.0, 0.0), mm(1.0, 0.0), mm(1.0, -1.0)];
    let expected = Zone {
        net,
        layers: [Layer::Top].into(),
        contour: Contour::polygon(corners),
        clearance: 300_000,
        width: 200_000,
        joint: Joint::Thermal {
            gap: 250_000,
            spoke: 200_000,
        },
        rank: 5,
        hatch: None,
    };
    assert_eq!(zone(Layer::Top), &expected);
    assert_eq!(zone(Layer::Bottom).joint, Joint::Solid);
    let hatch = Hatch {
        width: 300_000,
        gap: 700_000,
        turn: 0,
    };
    assert_eq!(zone(Layer::Bottom).hatch, Some(hatch));

    let mut keepouts: Vec<_> = (board.keepouts.values())
        .map(|keepout| {
            let layers: Vec<Layer> = keepout.layers.iter().copied().collect();
            (layers, keepout.barred.iter().copied().collect::<Vec<_>>())
        })
        .collect();
    keepouts.sort();
    let expected = [
        (board.copper().collect(), vec![Barred::Vias]),
        (vec![Layer::Inner(1)], vec![Barred::Fill]),
        (vec![Layer::Bottom], vec![Barred::Tracks, Barred::Fill]),
    ];
    assert_eq!(keepouts, expected);

    let outline = Contour::rectangle(mm(0.0, -20.0), mm(40.0, 0.0));
    assert_eq!((&board.outline, board.cuts.len()), (&Some(outline), 1));
    let hole = board.holes.values().next().unwrap();
    assert_eq!((hole.at, hole.drill.width), (mm(3.0, -4.0), 2_500_000));
    let mut drawings: Vec<_> = board.drawings.values().collect();
    drawings.sort_by_key(|drawing| drawing.plane);
    let text = Text {
        text: "Back".into(),
        at: mm(1.0, -2.0),
        // It is turned first, and then still leads up.
        align: Align::Left,
        size: 1_000_000,
        turn: 90_000,
    };
    assert_eq!(drawings[0].plane, Plane::Ink(Side::Bottom));
    assert_eq!(drawings[0].ink.shape, InkShape::Text(text));
    assert_eq!((drawings[1].plane, drawings.len()), (Plane::Note, 2));

    let notes = design.notes.join("\n");
    assert!(notes.contains("1 drawing: on the solder mask"), "{notes}");
}

#[test]
fn takes_over_what_is_drawn_on_a_sheet() {
    let dir = TempDir::new();
    let plain = r#"<plain><text x="10" y="5" size="2" layer="97">Hello
there</text><wire x1="0" y1="0" x2="5" y2="0" width="0.3" layer="97" curve="180"/>
<rectangle x1="1" y1="1" x2="2" y2="2" layer="97"/><frame x1="0" y1="0" x2="9" y2="9" columns="8" rows="5" layer="94"/></plain>"#;
    let text = schematic(
        &resistor("R1"),
        &[(&instance("R1", "G$1", 0.0, 0.0, "R0"), "")],
    );
    dir.write("a.sch", text.replacen("<plain/>", plain, 1));
    let design = import_design(dir.0.join("a.sch")).unwrap();
    let sketches = design.project.schematic.sketches.values();
    let inks: Vec<&Ink> = sketches.map(|sketch| &sketch.ink).collect();
    assert_eq!(inks.len(), 3, "{inks:?}");
    let text = inks.iter().find_map(|ink| match &ink.shape {
        InkShape::Text(text) => Some(text),
        _ => None,
    });
    let text = text.unwrap();
    // The lower line stands on the point.
    assert_eq!(
        (&*text.text, text.at.x, text.align),
        ("Hello\nthere", 10_000_000, Align::Left)
    );
    assert!(text.at.y < -8_000_000, "{:?}", text.at);
    let is_arc = |ink: &&&Ink| matches!(ink.shape, InkShape::Arc { .. }) && ink.width == 300_000;
    assert!(inks.iter().any(|ink| is_arc(&ink)));
    assert!(inks.iter().any(|ink| ink.shape.is_filled()));
    let notes = design.notes.join("\n");
    assert!(notes.contains("left out 1 frame"), "{notes}");
}

#[test]
fn takes_over_the_dimensions_of_a_board() {
    let dir = TempDir::new();
    let own = |kind: &str, ends: &str| {
        format!("<dimension {ends} textsize=\"1.27\" layer=\"47\" {kind}/>")
    };
    let ends = "x1=\"0\" y1=\"0\" x2=\"10\" y2=\"0\" x3=\"5\" y3=\"4\"";
    let plain = [
        own("", ends),
        own("dtype=\"horizontal\" width=\"0.2\"", ends),
        own(
            "dtype=\"vertical\"",
            "x1=\"0\" y1=\"0\" x2=\"0\" y2=\"7\" x3=\"-3\" y3=\"2\"",
        ),
        own(
            "dtype=\"diameter\"",
            "x1=\"-2\" y1=\"0\" x2=\"2\" y2=\"0\" x3=\"3\" y3=\"0\"",
        ),
        own(
            "dtype=\"radius\"",
            "x1=\"1\" y1=\"0\" x2=\"2\" y2=\"0\" x3=\"3\" y3=\"0\"",
        ),
        own("dtype=\"leader\"", ends),
    ];
    let board = format!("<board><plain>{}</plain></board>", plain.concat());
    dir.write("a.brd", file(&board));
    let design = import_design(dir.0.join("a.brd")).unwrap();
    let known = design.project.board.dimensions.values();
    let mut known: Vec<_> = known
        .map(|own| {
            (
                own.measure,
                own.text(),
                own.from,
                own.to,
                own.away,
                own.width,
            )
        })
        .collect();
    known.sort_by_key(|own| own.0);
    let (origin, end) = (mm(0.0, 0.0), mm(10.0, 0.0));
    let usual = 130_000;
    let expected = [
        (
            Measure::Level,
            "10".to_string(),
            origin,
            end,
            -4_000_000,
            200_000,
        ),
        (
            Measure::Upright,
            "7".to_string(),
            origin,
            mm(0.0, -7.0),
            -3_000_000,
            usual,
        ),
        (
            Measure::Direct,
            "10".to_string(),
            origin,
            end,
            -4_000_000,
            usual,
        ),
        (
            Measure::Radius,
            "R1".to_string(),
            mm(1.0, 0.0),
            mm(2.0, 0.0),
            1_000_000,
            usual,
        ),
        (
            Measure::Diameter,
            "\u{2300}4".to_string(),
            origin,
            mm(2.0, 0.0),
            1_000_000,
            usual,
        ),
    ];
    assert_eq!(known, expected);
    let notes = design.notes.join("\n");
    assert!(notes.contains("left out 1 arrow"), "{notes}");
}

#[test]
fn takes_over_the_rules_of_a_board() {
    let dir = TempDir::new();
    dir.write("a.brd", copper(COPPER));
    let rules = dir.import("a.brd").project.board.rules;
    let limits = Limits {
        clearance: 152_400,
        width: 160_000,
        via: 650_000,
        drill: 250_000,
        ring: 200_000,
        hole_gap: 300_000,
        edge_clearance: 500_000,
        mask: 60_000,
        ..Limits::default()
    };
    assert_eq!(rules.limits, limits);
    assert_eq!(rules.making.paste, 10_000);
    let defaults = Sizes {
        clearance: 152_400,
        via: 700_000,
        ..Sizes::default()
    };
    assert_eq!(rules.defaults, defaults);
    let power = NetClass {
        name: "Power".into(),
        nets: vec!["/A".into()],
        sizes: Sizes {
            clearance: 300_000,
            width: 500_000,
            via: 800_000,
            drill: 400_000,
            ..Sizes::default()
        },
    };
    assert_eq!(rules.classes, [power]);

    // What is not a length is as if it were not there.
    let odd = COPPER.replace("6mil", "6 apples").replace("0.16mm", "-1mm");
    dir.write("b.brd", copper(&odd));
    let limits = dir.import("b.brd").project.board.rules.limits;
    assert_eq!(limits.clearance, Limits::default().clearance);
    assert_eq!(limits.width, Limits::default().width);
}

#[test]
fn a_long_name_of_a_signal_is_not_copied_without_end() {
    let dir = TempDir::new();
    let long = "a".repeat(100_000);
    let corners = r#"<vertex x="0" y="0"/><vertex x="1" y="0"/><vertex x="1" y="1"/>"#;
    let resistor = r#"<element name="R1" library="my" package="R0603" x="1" y="1"/>"#;
    for (what, item) in [
        (
            "wire",
            r#"<wire x1="1" y1="5" x2="2" y2="5" width="0.2" layer="1"/>"#.to_string(),
        ),
        (
            "via",
            r#"<via x="1" y="5" extent="1-16" drill="0.3"/>"#.into(),
        ),
        (
            "polygon",
            format!(r#"<polygon width="0.2" layer="1">{corners}</polygon>"#),
        ),
        ("pad", r#"<contactref element="R1" pad="1"/>"#.into()),
    ] {
        let items = item.repeat(2000);
        let signal = format!(r#"<signal name="{long}">{items}</signal>"#);
        let board = format!("<elements>{resistor}</elements><signals>{signal}</signals>");
        dir.write("a.brd", copper(&board));
        let error = import_design(dir.0.join("a.brd")).err();
        let error = error.unwrap_or_else(|| panic!("{what}: nothing is wrong"));
        assert!(error.message.contains("too large"), "{what}: {error}");
    }
}

#[test]
fn a_small_file_cannot_fill_the_memory() {
    let dir = TempDir::new();
    let circles = r#"<circle x="0" y="0" radius="5" width="0.1" layer="94"/>"#.repeat(3000);
    let attributes: String = (0..1000)
        .map(|i| format!(r#"<attribute name="A{i}" value="{}"/>"#, "a".repeat(200)))
        .collect();
    let about = "a".repeat(200_000);
    let parts: String = (0..1000)
        .map(|i| format!(r#"<part name="U{i}" library="l" deviceset="D" device=""/>"#))
        .collect();
    let instances: String = (0..1000)
        .map(|i| format!(r#"<instance part="U{i}" gate="G" x="0" y="0"/>"#))
        .collect();
    for (circles, attributes, about) in [
        (circles.as_str(), "", ""),
        ("", attributes.as_str(), ""),
        ("", "", about.as_str()),
    ] {
        let text = file(&format!(
            r#"<schematic><libraries><library name="l">
            <symbols><symbol name="S">{circles}<pin name="1" x="0" y="0"/></symbol></symbols>
            <devicesets><deviceset name="D"><description>{about}</description>
            <gates><gate name="G" symbol="S" x="0" y="0"/></gates>
            <devices><device name=""><technologies><technology name="">{attributes}</technology>
            </technologies></device></devices></deviceset></devicesets></library></libraries>
            <parts>{parts}</parts>
            <sheets><sheet><instances>{instances}</instances></sheet></sheets></schematic>"#
        ));
        dir.write("a.sch", &text);
        let error = import_design(dir.0.join("a.sch")).unwrap_err();
        assert!(error.message.contains("too large"), "{error}");
    }
}

#[test]
fn a_long_name_is_not_copied_without_end() {
    let dir = TempDir::new();
    let fails = |what: &str, text: &str| {
        dir.write("a.sch", text);
        let error = import_design(dir.0.join("a.sch")).err();
        let error = error.unwrap_or_else(|| panic!("{what}: nothing is wrong"));
        assert!(error.message.contains("too large"), "{what}: {error}");
    };
    let long = "a".repeat(100_000);
    let wires: Vec<String> = (0..2000)
        .map(|i| wire(0.0, f64::from(i), 1.0, f64::from(i)))
        .collect();
    let wires: Vec<&str> = wires.iter().map(String::as_str).collect();
    fails(
        "pieces of a net",
        &schematic("", &[("", &net(&long, &wires))]),
    );

    // Pins that connect themselves by their name.
    let parts: String = (0..2000)
        .map(|i| part(&format!("G{i}"), "GND", "", ""))
        .collect();
    let instances: String = (0..2000)
        .map(|i| instance(&format!("G{i}"), "1", 0.0, 0.0, "R0"))
        .collect();
    let text = schematic(&parts, &[(&instances, "")]);
    let text = text.replace("pin name=\"GND\"", &format!("pin name=\"{long}\""));
    fails("supplies", &text);
}

#[test]
fn what_is_taken_over_can_be_saved_and_opened() {
    let dir = TempDir::new();
    let parts =
        resistor("R1") + &resistor("R2") + &part("IC1", "DUAL", "N", "value=\"a &lt;b&gt;\"");
    let instances = instance("R1", "G$1", 20.32, 50.8, "R0")
        + &instance("R2", "G$1", 20.32, 25.4, "MR270")
        + &instance("IC1", "A", 60.96, 50.8, "R0");
    dir.write("a.sch", schematic(&parts, &[(&instances, "")]));
    dir.write("a.brd", board());
    // Either file stands for the design.
    let design = dir.import("a.brd");
    let project = &design.project;
    for part in project.board.parts.values() {
        let symbol = &project.schematic.symbols[&part.symbol.unwrap()];
        assert_eq!(symbol.reference, part.reference);
        assert_eq!(symbol.footprint, part.footprint);
    }
    let folder = dir.0.join("taken");
    save_design(&folder, "taken", project).unwrap();
    let mut opened = open_project(&folder).unwrap().project;
    opened.schematic.sheets[0].file.clear();
    assert_eq!(opened.schematic, project.schematic);
    assert_eq!(opened.board, project.board);
    assert_eq!(opened.libraries, project.libraries);
}

#[test]
fn says_what_is_wrong() {
    let dir = TempDir::new();
    let error = |name: &str| import_design(dir.0.join(name)).unwrap_err().to_string();
    // Before version 6 the files were not text.
    dir.write("old.brd", [0x10, 0x00, 0x7f, 0xff, 0xfe]);
    let message = error("old.brd");
    assert!(
        message.contains("old.brd: ") && message.contains("EAGLE 6"),
        "{message}"
    );
    dir.write(
        "other.sch",
        "v 20110115 2\nC 40000 40000 0 0 0 title-B.sym\n",
    );
    assert!(error("other.sch").contains("other.sch"));
    dir.write("cut.sch", "<?xml version=\"1.0\"?>\n<eagle>\n<drawing>");
    assert!(error("cut.sch").contains("cut.sch"));
    assert!(error("missing.sch").contains("missing.sch"));

    let parts = resistor("R1").replace("0603", "0402");
    let instances = instance("R1", "G$1", 0.0, 0.0, "R0");
    dir.write("part.sch", schematic(&parts, &[(&instances, "")]));
    let message = error("part.sch");
    assert!(
        message.contains("line ") && message.contains("0402"),
        "{message}"
    );
    let bad = instance("R1", "G$1", 0.0, 0.0, "R45");
    dir.write("rot.sch", schematic(&resistor("R1"), &[(&bad, "")]));
    assert!(error("rot.sch").contains("quarter"), "{}", error("rot.sch"));
}

#[test]
fn a_package_is_there_once_whatever_its_users_call_its_library() {
    let dir = TempDir::new();
    let elements: String = (0..50)
        .map(|i| {
            format!(
                r#"<element name="U{i}" library="l" library_urn="{i}" package="P" value="" x="0" y="0"/>"#
            )
        })
        .collect();
    let text = file(&format!(
        r#"<board><plain/><libraries><library name="l"><packages><package name="P">
        <smd name="1" x="0" y="0" dx="1" dy="1" layer="1"/></package></packages></library></libraries>
        <elements>{elements}</elements><signals/></board>"#
    ));
    dir.write("a.brd", &text);
    let design = import_design(dir.0.join("a.brd")).unwrap();
    assert_eq!(design.project.board.parts.len(), 50);
    assert_eq!(design.project.libraries.footprints.len(), 1);
}

#[test]
fn takes_over_what_is_known_about_single_parts() {
    let dir = TempDir::new();
    let own = r#"<attribute name="TOL" value="1%"/><attribute name="MF" value="Acme"/>"#;
    let parts = resistor("R1") + &resistor("R2").replacen("/>", &format!(">{own}</part>"), 1);
    let sheet = instance("R1", "G$1", 0.0, 0.0, "R0") + &instance("R2", "G$1", 20.0, 0.0, "R0");
    dir.write("a.sch", schematic(&parts, &[(&sheet, "")]));
    let design = dir.import("a.sch");
    let of = |reference: &str| {
        let mut symbols = design.project.schematic.symbols.values();
        symbols.find(|own| own.reference == reference).unwrap()
    };
    // What the library says too is not repeated.
    assert_eq!(of("R1").lib, of("R2").lib);
    assert!(of("R1").fields.is_empty());
    let own: Vec<_> = of("R2").fields.iter().collect();
    assert_eq!(own, [(&"MF".to_string(), &"Acme".to_string())]);
}

#[test]
fn takes_over_the_variants_of_the_parts() {
    let dir = TempDir::new();
    let variants = r#"<variant name="Lite" populate="no"/><variant name="Pro" value="10k"/>"#;
    let parts = resistor("R1") + &resistor("R2").replacen("/>", &format!(">{variants}</part>"), 1);
    let sheet = instance("R1", "G$1", 0.0, 0.0, "R0") + &instance("R2", "G$1", 20.0, 0.0, "R0");
    let text = schematic(&parts, &[(&sheet, "")]);
    let defined = r#"<variantdefs><variantdef name="Lite"/><variantdef name="Pro" current="yes"/></variantdefs>"#;
    let text = text.replacen("<parts>", &format!("{defined}<parts>"), 1);
    assert!(text.contains(defined), "{text}");
    dir.write("a.sch", text);
    let design = dir.import("a.sch");
    let schematic = &design.project.schematic;
    let names = schematic
        .variants
        .iter()
        .map(|variant| variant.name.as_str());
    assert_eq!(names.collect::<Vec<_>>(), ["Lite", "Pro"]);
    let of = |reference: &str| {
        let mut symbols = schematic.symbols.values();
        let symbol = symbols.find(|symbol| symbol.reference == reference);
        symbol.unwrap().build.clone()
    };
    assert_eq!(of("R1"), Default::default());
    assert!(of("R2").is_left_out_in(Some("Lite")));
    assert!(!of("R2").is_left_out_in(Some("Pro")));
    assert_eq!(of("R2").variants["Pro"].value.as_deref(), Some("10k"));
}
