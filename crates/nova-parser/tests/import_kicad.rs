use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use nova_core::{
    Align, Contour, InkShape, LabelKind, LandKind, LandShape, Net, Point, Shape, Side, Size, Text,
    check_design, erc, nets,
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

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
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

/// The symbols that the sheets of these tests use.
const SYMBOLS: &str = r##"(lib_symbols
  (symbol "Device:R"
    (property "Reference" "R") (property "Value" "R")
    (symbol "R_0_1" (rectangle (start -1.016 -2.54) (end 1.016 2.54)))
    (symbol "R_1_1"
      (pin passive line (at 0 3.81 270) (length 1.27) (name "~") (number "1"))
      (pin passive line (at 0 -3.81 90) (length 1.27) (name "~") (number "2"))))
  (symbol "Mine:Corner"
    (property "Reference" "J")
    (symbol "Corner_1_1"
      (pin passive line (at 2.54 5.08 270) (length 2.54) (name "A") (number "1"))))
  (symbol "Mine:Dual"
    (property "Reference" "U")
    (symbol "Dual_1_1"
      (pin input line (at -5.08 0 0) (length 2.54) (name "INA") (number "1"))
      (pin output line (at 5.08 0 180) (length 2.54) (name "OUTA") (number "2")))
    (symbol "Dual_2_1"
      (pin input line (at -5.08 0 0) (length 2.54) (name "INB") (number "3"))
      (pin output line (at 5.08 0 180) (length 2.54) (name "OUTB") (number "4")))
    (symbol "Dual_0_1"
      (pin power_in line (at 0 5.08 270) (length 2.54) hide (name "VDD") (number "8"))))
  (symbol "power:GND" (power)
    (property "Reference" "#PWR") (property "Value" "GND")
    (symbol "GND_1_1"
      (pin power_in line (at 0 0 270) (length 0) (name "GND") (number "1"))))
  (symbol "power:PWR_FLAG" (power)
    (property "Reference" "#FLG") (property "Value" "PWR_FLAG")
    (symbol "PWR_FLAG_0_0"
      (pin power_out line (at 0 0 90) (length 0) (name "") (number "1")))))"##;

fn sheet(items: &str) -> String {
    format!(
        "(kicad_sch (version 20231120) (uuid \"{}\")\n{SYMBOLS}\n{items})\n",
        Uuid::from_u128(1)
    )
}

/// A placed symbol. `more` follows the position, such as `(mirror x)`.
fn symbol(lib: &str, reference: &str, value: &str, at: &str, more: &str) -> String {
    format!(
        "(symbol (lib_id \"{lib}\") (at {at}) {more} (uuid \"{}\")\n  \
         (property \"Reference\" \"{reference}\") (property \"Value\" \"{value}\"))\n",
        Uuid::new_v4()
    )
}

fn wire(from: &str, to: &str) -> String {
    format!("(wire (pts (xy {from}) (xy {to})))\n")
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
            (
                name.to_string(),
                pins.iter().map(|p| p.to_string()).collect(),
            )
        })
        .collect();
    assert_eq!(connections(design), wanted);
}

#[test]
fn takes_over_a_sheet() {
    let dir = TempDir::new();
    let items = [
        symbol("Device:R", "R1", "330", "50.8 50.8 0", "(unit 1)"),
        symbol("Device:R", "R2", "1k", "50.8 63.5 0", "(unit 1)"),
        symbol("power:GND", "#PWR01", "GND", "50.8 67.31 0", "(unit 1)"),
        symbol(
            "power:PWR_FLAG",
            "#FLG01",
            "PWR_FLAG",
            "50.8 67.31 0",
            "(unit 1)",
        ),
        wire("50.8 54.61", "50.8 59.69"),
        "(label \"MID\" (at 50.8 57.15 0) (uuid \"a\"))".into(),
        "(no_connect (at 50.8 46.99))".into(),
        "(text \"hello\" (at 0 0 0))".into(),
    ];
    dir.write("a.kicad_sch", &sheet(&items.concat()));
    let design = dir.import("a.kicad_sch");
    expect(&design, &[("MID", &["R1.2", "R2.1"]), ("GND", &["R2.2"])]);

    let schematic = &design.project.schematic;
    assert_eq!(design.project.name, "a");
    assert_eq!(schematic.symbols.len(), 2);
    let r1 = (schematic.symbols.values()).find(|symbol| symbol.reference == "R1");
    let r1 = r1.unwrap();
    assert_eq!(r1.lib.as_deref(), Some("kicad/Device/R"));
    assert_eq!((r1.value.as_str(), r1.at), ("330", mm(50.8, 50.8)));
    let ground = schematic.labels.values().find(|label| label.name == "GND");
    assert_eq!(ground.unwrap().kind, LabelKind::Ground);
    assert_eq!(schematic.no_connects.len(), 1);
    assert!(
        design
            .notes
            .iter()
            .any(|note| note.contains("left out 1 text")),
        "{:?}",
        design.notes
    );
}

#[test]
fn pins_are_where_kicad_has_them() {
    // The matrices KiCad uses, by angle and then by mirror; `y` of a symbol's
    // drawing grows upward and that of a sheet downward.
    let turned = |angle: i32, (x, y): (f64, f64)| match angle {
        0 => (x, -y),
        90 => (-y, -x),
        180 => (-x, y),
        _ => (y, x),
    };
    let dir = TempDir::new();
    for angle in [0, 90, 180, 270] {
        for mirror in ["", "(mirror x)", "(mirror y)"] {
            let at = format!("100 100 {angle}");
            let text = sheet(&symbol("Mine:Corner", "J1", "", &at, mirror));
            dir.write("a.kicad_sch", &text);
            let design = dir.import("a.kicad_sch");
            let (x, y) = turned(angle, (2.54, 5.08));
            let (x, y) = match mirror {
                "(mirror x)" => (x, -y),
                "(mirror y)" => (-x, y),
                _ => (x, y),
            };
            let placed = design.project.schematic.symbols.values().next().unwrap();
            let lib = placed.lib.as_deref().unwrap();
            let info = design.project.libraries.symbol(lib).unwrap();
            let Some(Shape::Pin(pin)) = info.shapes.first() else {
                panic!("no pin");
            };
            assert_eq!(
                placed.place(pin.at),
                Some(mm(100.0 + x, 100.0 + y)),
                "{angle} {mirror}"
            );
        }
    }
}

#[test]
fn a_junction_joins_wires_that_cross() {
    let dir = TempDir::new();
    let items = [
        symbol("Device:R", "R1", "", "50 46.19 0", ""),
        symbol("Device:R", "R2", "", "60 53.81 0", ""),
        // From below R1 and to the left of R2, crossing at 50 60.
        wire("50 50", "50 70"),
        wire("40 60", "60 60"),
        wire("60 60", "60 57.62"),
    ]
    .concat();
    dir.write("a.kicad_sch", &sheet(&items));
    expect(&dir.import("a.kicad_sch"), &[]);
    dir.write("a.kicad_sch", &sheet(&(items + "(junction (at 50 60))")));
    expect(&dir.import("a.kicad_sch"), &[("N_R1_2", &["R1.2", "R2.2"])]);
}

#[test]
fn the_units_of_a_part_become_one_symbol() {
    let dir = TempDir::new();
    let items = [
        symbol("Mine:Dual", "U1", "LM", "50.8 50.8 0", "(unit 1)"),
        symbol("Mine:Dual", "U1", "LM", "101.6 76.2 180", "(unit 2)"),
        // From the output of the first to the input of the second.
        wire("55.88 50.8", "106.68 50.8"),
        wire("106.68 50.8", "106.68 76.2"),
    ];
    dir.write("a.kicad_sch", &sheet(&items.concat()));
    let design = dir.import("a.kicad_sch");
    assert_eq!(design.project.schematic.symbols.len(), 1);
    // The hidden supply pin is on the net of its name, as in KiCad.
    expect(
        &design,
        &[("N_U1_2", &["U1.2", "U1.3"]), ("VDD", &["U1.8"])],
    );
    let (_, info) = design.project.libraries.symbols[0].resolve_all().remove(0);
    assert_eq!(info.prefix.as_deref(), Some("U"));
}

/// A sheet symbol with one pin on its left edge.
fn sub_sheet(name: &str, file: &str, id: u128, pin: &str, at: &str) -> String {
    format!(
        "(sheet (at {at}) (size 20 20) (uuid \"{}\")\n  \
         (property \"Sheetname\" \"{name}\") (property \"Sheetfile\" \"{file}\")\n  \
         (pin \"{pin}\" input (at {at} 180)))\n",
        Uuid::from_u128(id)
    )
}

#[test]
fn a_sheet_that_is_used_twice_is_there_twice() {
    let dir = TempDir::new();
    let (root, left, right) = (1, 21, 22);
    let path = |id: u128| format!("/{}/{}", Uuid::from_u128(root), Uuid::from_u128(id));
    let instances = format!(
        "(instances (project \"a\" (path \"{}\" (reference \"R1\") (unit 1)) \
         (path \"{}\" (reference \"R2\") (unit 1))))",
        path(left),
        path(right)
    );
    let child = [
        symbol("Device:R", "R1", "", "50.8 50.8 0", &instances),
        "(hierarchical_label \"IN\" (shape input) (at 50.8 46.99 90))".into(),
        "(label \"LOW\" (at 50.8 54.61 0))".into(),
        "(global_label \"ALL\" (shape input) (at 60 60 0))".into(),
        symbol("Mine:Corner", "J?", "", "57.46 65.08 0", ""),
    ];
    dir.write("sub/child.kicad_sch", &sheet(&child.concat()));
    let main = [
        sub_sheet("Left", "sub/child.kicad_sch", left, "IN", "100 50"),
        sub_sheet("Right", "sub/child.kicad_sch", right, "IN", "100 100"),
        symbol("Device:R", "R9", "", "80 46.19 0", ""),
        wire("80 50", "100 50"),
        "(label \"SIGNAL\" (at 90 50 0))".into(),
    ];
    dir.write("a.kicad_sch", &sheet(&main.concat()));
    let design = dir.import("a.kicad_sch");
    expect(
        &design,
        &[
            // The names of a port and of the net it is on are one.
            ("SIGNAL", &["R1.1", "R9.2"]),
            ("Right/IN", &["R2.1"]),
            // The same label on two sheets is two nets.
            ("Left/LOW", &["R1.2"]),
            ("Right/LOW", &["R2.2"]),
            // A global one is one net.
            ("ALL", &["J?.1", "J?.1"]),
        ],
    );
    let conflicts: Vec<_> = (erc(&design.project).into_iter())
        .filter(|finding| finding.message.contains("also named"))
        .collect();
    assert_eq!(conflicts, []);
}

#[test]
fn buses_reach_other_sheets() {
    let dir = TempDir::new();
    let child = [
        "(hierarchical_label \"D[0..1]\" (shape input) (at 10 10 0))".to_string(),
        "(bus (pts (xy 10 10) (xy 10 80)))".into(),
        symbol("Device:R", "R1", "", "50 50 0", ""),
        "(label \"D1\" (at 50 46.19 0))".into(),
    ];
    dir.write("child.kicad_sch", &sheet(&child.concat()));
    let main = [
        sub_sheet("Sub", "child.kicad_sch", 21, "D[0..1]", "100 50"),
        "(bus (pts (xy 100 50) (xy 60 50)))".into(),
        "(label \"DATA[0..1]\" (at 80 50 0))".into(),
        symbol("Device:R", "R2", "", "30 50 0", ""),
        "(label \"DATA1\" (at 30 46.19 0))".into(),
        "(label \"DATA0\" (at 30 53.81 0))".into(),
    ];
    dir.write("a.kicad_sch", &sheet(&main.concat()));
    expect(
        &dir.import("a.kicad_sch"),
        &[("DATA0", &["R2.2"]), ("DATA1", &["R1.1", "R2.1"])],
    );
}

const BOARD: &str = r#"(kicad_pcb (version 20240108)
  (footprint "Mine:TWO" (layer "F.Cu") (at 100 50 90)
    (path "/00000000-0000-0000-0000-000000000021/00000000-0000-0000-0000-0000000000aa")
    (property "Reference" "R1" (at 0 0) (layer "F.SilkS"))
    (fp_line (start -1 1) (end 1 1) (stroke (width 0.12) (type solid)) (layer "F.SilkS"))
    (fp_rect (start -2 -1.5) (end 2 1.5) (layer "F.CrtYd"))
    (pad "1" smd roundrect (at -1 0.5 90) (size 1 2) (layers "F.Cu" "F.Mask") (net 1 "A"))
    (pad "2" thru_hole circle (at 1 0 90) (size 1.6 1.6) (drill 0.8) (layers "*.Cu"))
    (pad "" np_thru_hole circle (at 0 0) (size 3 3) (drill 3) (layers "*.Cu")))
  (footprint "Mine:SHAPES" (layer "F.Cu") (at 100 90 45)
    (property "Reference" "J1" (at 0 0) (layer "F.SilkS"))
    (fp_circle (center 0 0) (end 1 0) (stroke (width 0) (type solid)) (fill solid) (layer "F.SilkS"))
    (fp_arc (start 1 0) (mid 0 1) (end -1 0) (stroke (width 0.1) (type solid)) (layer "F.SilkS"))
    (fp_poly (pts (xy 0 0) (xy 1 0) (xy 0 1)) (stroke (width 0.1) (type solid)) (fill none) (layer "F.SilkS"))
    (fp_text user "+" (at 2 0 135) (layer "F.SilkS") (effects (font (size 0.8 0.8) (thickness 0.12)) (justify left)))
    (fp_text user "${REFERENCE}" (at 0 0 45) (layer "F.Fab"))
    (fp_circle (center 0 0) (end 3 0) (stroke (width 0.05) (type solid)) (fill none) (layer "F.CrtYd"))
    (pad "1" smd roundrect (at -1 0 75) (size 1 2) (layers "F.Cu") (roundrect_rratio 0.25))
    (pad "2" thru_hole oval (at 1 0 45) (size 1.2 2.2) (drill oval 0.6 1.6) (layers "*.Cu"))
    (pad "3" smd rect (at 3 0 45) (size 1 1) (layers "B.Cu"))
    (pad "4" smd custom (at 5 0 45) (size 0.5 0.5) (layers "F.Cu") (options (clearance outline) (anchor circle))
      (primitives (gr_poly (pts (xy 0 0) (xy 1 0) (xy 0 1)) (width 0) (fill yes)))))
  (footprint "Mine:TWO" (layer "B.Cu") (at 120 50 90)
    (fp_text reference "R2" (at 0 0) (layer "B.SilkS"))
    (fp_line (start -1 -1) (end 1 -1) (width 0.12) (layer "B.SilkS"))
    (fp_rect (start -2 1.5) (end 2 -1.5) (layer "B.CrtYd"))
    (pad "1" smd roundrect (at -1 -0.5 90) (size 1 2) (layers "B.Cu" "B.Mask") (net 1 "A"))
    (pad "2" thru_hole circle (at 1 0 90) (size 1.6 1.6) (drill 0.8) (layers "*.Cu"))
    (pad "" np_thru_hole circle (at 0 0) (size 3 3) (drill 3) (layers "*.Cu")))
  (gr_line (start 90 40) (end 130 40) (layer "Edge.Cuts"))
  (gr_line (start 130 40) (end 130 60) (layer "Edge.Cuts"))
  (gr_line (start 130 60) (end 90 60) (layer "Edge.Cuts"))
  (gr_line (start 90 60) (end 90 40) (layer "Edge.Cuts"))
  (segment (start 100 50) (end 105 50) (width 0.25) (layer "F.Cu") (net 1))
  (segment (start 100 50) (end 105 50) (width 0.25) (layer "In1.Cu") (net 1))
  (arc (start 105 50) (mid 106 51) (end 105 52) (width 0.25) (layer "B.Cu") (net 1))
  (via (at 105 50) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 1))
  (zone (net 1) (layer "F.Cu")))
"#;

fn size(width: f64, height: f64) -> Size {
    let Point { x, y } = mm(width, height);
    Size {
        width: x,
        height: y,
    }
}

#[test]
fn takes_over_every_shape_of_a_footprint() {
    let dir = TempDir::new();
    let design = import_design(dir.write("a.kicad_pcb", BOARD)).unwrap();
    let mut footprints = design.project.libraries.footprints.iter();
    let shapes = footprints.find(|f| f.name == "SHAPES").unwrap();

    let [round, slot, back, center, custom] = &shapes.lands[..] else {
        panic!("{:?}", shapes.lands);
    };
    // The file gives the angles as they are seen on the board.
    assert_eq!((round.turn, round.corner), (30_000, 250_000));
    assert_eq!(
        (slot.shape, slot.drill),
        (LandShape::Oval, Some(size(0.6, 1.6)))
    );
    assert_eq!(back.kind, LandKind::Back);
    // A land of its own shape is one around its anchor and one for each piece.
    assert_eq!(
        (center.shape, center.size),
        (LandShape::Circle, size(0.5, 0.5))
    );
    assert_eq!(
        (custom.shape, custom.at),
        (LandShape::Polygon, mm(5.0, 0.0))
    );
    assert_eq!((center.number.as_str(), custom.number.as_str()), ("4", "4"));
    let corners = [mm(0.0, 0.0), mm(1.0, 0.0), mm(0.0, 1.0)];
    assert_eq!(custom.outline.points(), corners);

    let [dot, arc, triangle, plus] = &shapes.ink[..] else {
        panic!("{:?}", shapes.ink);
    };
    let filled = InkShape::Circle {
        at: mm(0.0, 0.0),
        radius: 1_000_000,
        filled: true,
    };
    assert_eq!((&dot.shape, dot.width), (&filled, 0));
    let over = mm(0.0, 1.0);
    assert!(matches!(arc.shape, InkShape::Arc { over: at, .. } if at == over));
    assert!(
        matches!(&triangle.shape, InkShape::Polygon { contour, filled: false }
        if contour.points() == corners)
    );
    let text = Text {
        text: "+".into(),
        at: mm(2.0, 0.0),
        align: Align::Left,
        size: 800_000,
        turn: 90_000,
    };
    assert_eq!((&plus.shape, plus.width), (&InkShape::Text(text), 120_000));
    let keepout = Contour::circle(mm(0.0, 0.0), 3_000_000);
    assert_eq!(shapes.keepout, Some(keepout));
}

#[test]
fn takes_over_a_board() {
    let dir = TempDir::new();
    let path = dir.write("a.kicad_pcb", BOARD);
    let design = import_design(&path).unwrap();
    let board = &design.project.board;
    let part = |reference: &str| {
        (board.parts.values())
            .find(|part| part.reference == reference)
            .unwrap()
    };
    let (front, back) = (part("R1"), part("R2"));
    assert_eq!((front.at, front.turn), (mm(100.0, 50.0), 90_000));
    assert_eq!((front.side, back.side), (Side::Top, Side::Bottom));
    // Both are the same footprint, seen from its own side.
    assert_eq!(front.footprint.as_deref(), Some("TWO"));
    assert_eq!(back.footprint, front.footprint);
    let footprints = &design.project.libraries.footprints;
    assert_eq!(footprints.len(), 2);
    let footprint = footprints.iter().find(|f| f.name == "TWO").unwrap();
    assert_eq!(footprint.lands[0].at, mm(-1.0, 0.5));
    assert_eq!(footprint.lands[0].size, size(1.0, 2.0));
    // KiCad rounds a quarter of the shorter side unless it is told how much.
    assert_eq!(footprint.lands[0].corner, 250_000);
    assert_eq!(footprint.lands[1].drill, Some(size(0.8, 0.8)));
    assert_eq!(footprint.ink.len(), 1);
    assert_eq!(footprint.holes[0].drill, size(3.0, 3.0));
    let keepout = footprint.keepout.as_ref().unwrap();
    assert_eq!(keepout.as_rectangle().unwrap().from, mm(-2.0, -1.5));
    // Seen from above a part on the back is mirrored left to right and then
    // turned. In KiCad its second pad is 1 mm to the right of the middle
    // before turning, so it is above the middle.
    assert_eq!(back.turn, 270_000);

    let outline = board.outline.unwrap();
    assert_eq!(
        (outline.from, outline.to),
        (mm(90.0, 40.0), mm(130.0, 60.0))
    );
    let straight = board.tracks.values().filter(|t| t.side == Side::Top);
    assert_eq!(straight.count(), 1);
    assert!(board.tracks.len() > 3, "the arc is drawn in pieces");
    for left_out in ["1 via", "1 track", "1 zone"] {
        assert!(
            design.notes.iter().any(|note| note.contains(left_out)),
            "{left_out}: {:?}",
            design.notes
        );
    }
}

#[test]
fn a_part_on_the_board_knows_its_symbol() {
    let dir = TempDir::new();
    let footprint = "(property \"Footprint\" \"Mine:TWO\")";
    let child = symbol("Device:R", "R1", "", "50 50 0", footprint);
    let id = "00000000-0000-0000-0000-0000000000aa";
    let start = child.find("(uuid \"").unwrap() + 7;
    let child = format!("{}{id}{}", &child[..start], &child[start + 36..]);
    dir.write("child.kicad_sch", &sheet(&child));
    let main = sub_sheet("Sub", "child.kicad_sch", 0x21, "IN", "100 50");
    dir.write("a.kicad_sch", &sheet(&main));
    dir.write("a.kicad_pcb", BOARD);
    dir.write("a.kicad_pro", "{}");
    // Any file of the project stands for the project, and so does its folder.
    for name in ["a.kicad_pro", "a.kicad_sch", "a.kicad_pcb", ""] {
        let design = dir.import(name);
        let project = &design.project;
        let (symbol, placed) = project.schematic.symbols.iter().next().unwrap();
        assert_eq!(symbol.to_string(), id);
        assert_eq!(placed.footprint.as_deref(), Some("TWO"));
        let part = (project.board.parts.values()).find(|part| part.reference == "R1");
        assert_eq!(part.unwrap().symbol, Some(*symbol), "{name}");
    }
}

#[test]
fn a_part_without_a_path_is_found_by_its_reference() {
    let dir = TempDir::new();
    let items = [
        symbol("Device:R", "R1", "", "50 50 0", ""),
        symbol("Device:R", "R2", "", "80 50 0", ""),
        symbol("Device:R", "R2", "", "90 50 0", ""),
    ];
    dir.write("a.kicad_sch", &sheet(&items.concat()));
    dir.write("a.kicad_pcb", BOARD);
    let project = dir.import("a.kicad_sch").project;
    let symbol_of = |reference: &str| {
        let part = (project.board.parts.values()).find(|part| part.reference == reference);
        part.unwrap().symbol
    };
    let r1 = &project.schematic.symbols[&symbol_of("R1").unwrap()];
    assert_eq!(r1.reference, "R1");
    // Two symbols have this one, and nothing says which is meant.
    assert_eq!(symbol_of("R2"), None);
}

#[test]
fn a_power_flag_becomes_a_power_label_of_its_net() {
    let dir = TempDir::new();
    let items = [
        symbol("Mine:Dual", "U1", "", "50.8 50.8 0", "(unit 1)").replace("Dual", "Taker"),
        symbol("power:PWR_FLAG", "#FLG01", "PWR_FLAG", "60 45.72 0", ""),
        wire("50.8 45.72", "60 45.72"),
        "(label \"RAIL\" (at 55 45.72 0))".into(),
    ];
    let taker = "(symbol \"Mine:Taker\" (symbol \"Taker_1_1\" \
                 (pin power_in line (at 0 5.08 270) (length 2.54) (name \"V\") (number \"1\")))) \
                 (symbol \"power:GND\"";
    let text = sheet(&items.concat()).replacen("(symbol \"power:GND\"", taker, 1);
    dir.write("a.kicad_sch", &text);
    let design = dir.import("a.kicad_sch");
    expect(&design, &[("RAIL", &["U1.1"])]);
    let kinds: Vec<_> = erc(&design.project).iter().map(|f| f.kind).collect();
    assert!(!kinds.contains(&nova_core::FindingKind::PowerNotDriven));
}

#[test]
fn footprints_come_from_the_folders_of_the_project_too() {
    let dir = TempDir::new();
    let part = symbol("Device:R", "R1", "", "50 50 0", "").replace(
        "(property \"Value\"",
        "(property \"Footprint\" \"Mine:ONE\") (property \"Value\"",
    );
    dir.write("a.kicad_sch", &sheet(&part));
    let pad = "(footprint \"ONE\" (layer \"F.Cu\") \
               (pad \"1\" smd rect (at 0 0) (size 1 1) (layers \"F.Cu\")))";
    dir.write("Mine.pretty/ONE.kicad_mod", pad);
    let design = dir.import("a.kicad_sch");
    assert_eq!(design.project.libraries.footprints[0].name, "ONE");
    assert_eq!(check_design(&design.project), []);
}

#[test]
fn footprint_folders_are_relative_to_the_project() {
    let dir = TempDir::new();
    let part = symbol("Device:R", "R1", "", "50 50 0", "").replace(
        "(property \"Value\"",
        "(property \"Footprint\" \"Mine:ONE\") (property \"Value\"",
    );
    dir.write("project/a.kicad_sch", &sheet(&part));
    let pad = "(footprint \"ONE\" (layer \"F.Cu\") \
               (pad \"1\" smd rect (at 0 0) (size 1 1) (layers \"F.Cu\")))";
    let file = dir.write("shared/ONE.kicad_mod", pad);
    let table = |folder: &str| {
        let row = format!("(lib (name \"Mine\") (uri \"${{KIPRJMOD}}/{folder}\"))");
        dir.write("project/fp-lib-table", &format!("(fp_lib_table {row})"));
        dir.import("project/a.kicad_sch")
    };
    // Projects share libraries, but that is not to happen unseen.
    let design = table("../shared");
    assert_eq!(design.project.libraries.footprints.len(), 1);
    let notes = design.notes.join("\n");
    assert!(notes.contains("../shared"), "{notes}");
    let absolute = file.parent().unwrap().to_str().unwrap();
    assert_eq!(table(absolute).project.libraries.footprints, []);
}

#[test]
fn a_footprint_is_not_copied_for_every_name_of_its_library() {
    let dir = TempDir::new();
    let text = "(fp_text user \"x\" (at 0 0) (layer \"F.SilkS\"))".repeat(5000);
    dir.write(
        "Mine.pretty/ONE.kicad_mod",
        &format!("(footprint \"ONE\" {text})"),
    );
    let names = 0..1000;
    let table: String = (names.clone())
        .map(|i| format!("(lib (name \"L{i}\") (uri \"${{KIPRJMOD}}/Mine.pretty\"))"))
        .collect();
    dir.write("fp-lib-table", &format!("(fp_lib_table {table})"));
    let parts: String = names
        .map(|i| {
            let footprint = format!("(property \"Footprint\" \"L{i}:ONE\") (property \"Value\"");
            symbol("Device:R", "R1", "", "50 50 0", "").replace("(property \"Value\"", &footprint)
        })
        .collect();
    let path = dir.write("a.kicad_sch", &sheet(&parts));
    let Err(error) = import_design(path) else {
        panic!("nothing is wrong");
    };
    assert!(error.message.contains("too large"), "{error}");
}

#[test]
fn sheets_are_relative_to_the_sheet_they_are_in() {
    let dir = TempDir::new();
    let child = dir.write("shared/child.kicad_sch", &sheet(""));
    let with = |file: &str| {
        let text = sheet(&sub_sheet("Sub", file, 21, "IN", "100 50"));
        dir.write("project/a.kicad_sch", &text);
        import_design(dir.0.join("project/a.kicad_sch"))
    };
    let notes = with("../shared/child.kicad_sch").unwrap().notes.join("\n");
    assert!(notes.contains("../shared/child.kicad_sch"), "{notes}");
    for file in [
        child.to_str().unwrap(),
        "//server/a.kicad_sch",
        "C:/a.kicad_sch",
    ] {
        let message = with(file).unwrap_err().to_string();
        assert!(message.contains("absolute"), "{message}");
    }
}

#[test]
fn an_alias_of_a_bus_can_name_itself() {
    let dir = TempDir::new();
    let items = "(bus_alias \"A\" (members \"{A}\" \"{A A}\" \"X\"))\n\
                 (label \"{A}\" (at 10 10 0))\n(bus (pts (xy 10 10) (xy 10 80)))\n";
    dir.write("a.kicad_sch", &sheet(items));
    assert!(
        dir.import("a.kicad_sch")
            .project
            .schematic
            .labels
            .is_empty()
    );
}

#[test]
fn a_small_file_cannot_fill_the_memory() {
    let dir = TempDir::new();
    let fails = |text: &str| {
        dir.write("a.kicad_sch", text);
        let error = import_design(dir.0.join("a.kicad_sch")).unwrap_err();
        assert!(error.message.contains("too large"), "{error}");
    };
    let start = "(kicad_sch (version 20231120) (lib_symbols (symbol \"x:A\" (symbol \"A_1_1\"";
    let uses = "(symbol (lib_id \"x:A\") (at 0 0 0))".repeat(1000);
    let circles = "(circle (center 0 0) (radius 5))".repeat(3000);
    fails(&format!("{start} {circles}))) {uses})"));
    let about = format!("(property \"Description\" \"{}\")", "a".repeat(200_000));
    fails(&format!("{start}) {about})) {uses})"));

    let long = "a".repeat(100_000);
    let bus = |name: &str| format!("(label \"{name}\" (at 0 0 0))");
    fails(&sheet(&bus("D[0..4000]").repeat(2000)));
    fails(&sheet(&bus(&format!("{long}[0..4000]"))));
    fails(&sheet(&bus(&format!("{long}{{{}}}", "a ".repeat(4000)))));

    // A sheet with much on it that is used often.
    let texts = format!("(text \"{}\" (at 0 0 0))", "a".repeat(1_000_000));
    dir.write("child.kicad_sch", &sheet(&texts));
    let uses = (0..200).map(|i| sub_sheet(&format!("S{i}"), "child.kicad_sch", i, "IN", "0 0"));
    fails(&sheet(&uses.collect::<String>()));
}

#[test]
fn a_long_name_is_not_copied_without_end() {
    let dir = TempDir::new();
    let fails = |what: &str, text: &str| {
        dir.write("a.kicad_sch", text);
        let error = import_design(dir.0.join("a.kicad_sch")).err();
        let error = error.unwrap_or_else(|| panic!("{what}: nothing is wrong"));
        assert!(error.message.contains("too large"), "{what}: {error}");
    };
    let long = "a".repeat(100_000);
    let many = |item: &dyn Fn(usize) -> String| (0..2000).map(item).collect::<String>();
    let label = |i| format!("(label \"N{i}\" (at {i} 0 0))");

    // The name of a sheet is in front of the names on it.
    dir.write("child.kicad_sch", &sheet(&many(&label)));
    let child = |name: &str| sub_sheet(name, "child.kicad_sch", 5, "IN", "0 0");
    fails("labels of a sheet", &sheet(&child(&long)));
    let power = "(symbol (lib_id \"power:GND\") (at 0 0 0) (property \"Value\" \"V\"))";
    let local = sheet(&power.repeat(2000)).replace("(power)", "(power local)");
    dir.write("child.kicad_sch", &local);
    fails("supplies of a sheet", &sheet(&child(&long)));
    let inner = many(&|i| sub_sheet(&format!("S{i}"), "b.kicad_sch", 6, "", "0 0"));
    let inner = inner.replace("(pin \"\" input (at 0 0 180))", "");
    dir.write("child.kicad_sch", &sheet(&inner));
    fails("sheets of a sheet", &sheet(&child(&long)));

    // So is its ID in front of what is on it.
    dir.write(
        "child.kicad_sch",
        &sheet(&"(symbol (lib_id \"Device:R\") (at 0 0 0))".repeat(2000)),
    );
    let id = Uuid::from_u128(5).to_string();
    fails(
        "symbols of a sheet",
        &sheet(&child("S").replace(&id, &long)),
    );

    // Symbols of one ID get what KiCad 6 says about it at the end.
    let same = format!("(symbol (lib_id \"Device:R\") (at 0 0 0) (uuid \"{id}\"))");
    for what in ["reference", "value", "footprint"] {
        let listed = format!("(symbol_instances (path \"/{id}\" ({what} \"{long}\")))");
        fails(what, &sheet(&format!("{} {listed}", same.repeat(2000))));
    }

    // One symbol with many pins.
    let pins = |kind: &str, number: &str| {
        many(&|i| {
            format!("(pin {kind} line (at {i} 0 0) (length 1) (name \"\") (number \"{number}\"))")
        })
    };
    let one = |mark: &str, kind: &str, properties: &str| {
        let pins = pins(kind, "1");
        format!(
            "(kicad_sch (version 20231120) (lib_symbols (symbol \"x:A\" {mark} \
             (symbol \"A_1_1\" {pins}))) (symbol (lib_id \"x:A\") (at 0 0 0) {properties}))"
        )
    };
    let value = format!("(property \"Value\" \"{long}\")");
    fails("a supply", &one("(power)", "power_in", &value));
    let reference = format!("(property \"Reference\" \"{long}\")");
    fails("pins of one number", &one("", "passive", &reference));

    // Labels that get the name of their net.
    let links = many(&|i| format!("(hierarchical_label \"H{i}\" (at {i} 0 0))"));
    let net = format!(
        "{} (global_label \"{long}\" (at 0 0 0)) {links}",
        wire("0 0", "2000 0")
    );
    fails("labels of a net", &sheet(&net));

    // Buses that are one take the names of the first.
    let buses = many(&|i| format!("(label \"{{B{i}}}\" (at {i} 0 0))"));
    let bus = format!("(bus (pts (xy 0 0) (xy 2000 0))) (label \"{{{long}}}\" (at 0 0 0)) {buses}");
    fails("buses", &sheet(&bus));
}

#[test]
fn what_is_taken_over_can_be_saved_and_opened() {
    let dir = TempDir::new();
    let items = [
        symbol("Device:R", "R1", "a \\\"b\\\"\\n c", "50.8 50.8 0", ""),
        "(label \"~{RESET}\" (at 50.8 46.99 0))".into(),
        "(label \"A{slash}B\" (at 50.8 54.61 0))".into(),
    ];
    dir.write("a.kicad_sch", &sheet(&items.concat()));
    dir.write("a.kicad_pcb", BOARD);
    let design = dir.import("a.kicad_sch");
    expect(&design, &[("/RESET", &["R1.1"]), ("A/B", &["R1.2"])]);
    let folder = dir.0.join("taken");
    save_design(&folder, "taken", &design.project).unwrap();
    let opened = open_project(&folder).unwrap().project;
    assert_eq!(opened.schematic, design.project.schematic);
    assert_eq!(opened.board, design.project.board);
    assert_eq!(opened.libraries, design.project.libraries);
    // Nothing that is there is written over.
    assert!(save_design(&folder, "taken", &design.project).is_err());
}

#[test]
fn says_what_is_wrong() {
    let dir = TempDir::new();
    let error = |name: &str| import_design(dir.0.join(name)).unwrap_err().to_string();
    dir.write("bad.kicad_sch", "(kicad_sch\n  (wire))\n");
    let message = error("bad.kicad_sch");
    assert!(message.contains("bad.kicad_sch: line 2"), "{message}");
    dir.write("old.sch", "EESchema Schematic File Version 4\n");
    let message = error("old.sch");
    assert!(message.contains("KiCad 6 or newer"), "{message}");
    dir.write("a.txt", "x");
    assert!(error("a.txt").contains("a.txt"));
    assert!(error("missing.kicad_sch").contains("missing.kicad_sch"));

    let own = sub_sheet("Self", "own.kicad_sch", 21, "IN", "100 50");
    dir.write("own.kicad_sch", &sheet(&own));
    let message = error("own.kicad_sch");
    assert!(message.contains("inside itself"), "{message}");
}

#[test]
fn a_long_pad_number_is_not_copied_without_end() {
    let dir = TempDir::new();
    let piece = "(gr_line (start 0 0) (end 1 0) (width 0.1))";
    let board = |number: &str, pieces: usize| {
        format!(
            "(kicad_pcb (footprint \"a:A\" (layer \"F.Cu\") (at 0 0)
             (pad \"{number}\" smd custom (at 0 0) (size 1 1) (layers \"F.Cu\")
             (options (anchor rect)) (primitives {}))))",
            piece.repeat(pieces)
        )
    };
    let path = dir.write("a.kicad_pcb", &board(&"a".repeat(100_000), 3000));
    let Err(error) = import_design(&path) else {
        panic!("nothing is wrong");
    };
    assert!(error.message.contains("too large"), "{error}");
    let path = dir.write("a.kicad_pcb", &board("1", 3000));
    assert!(import_design(&path).is_ok());
}
