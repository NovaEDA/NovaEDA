use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use nova_core::{
    Align, Barred, Caption, Contour, Dimension, Drawing, FIRST_SHEET, Frame, Hatch, Heading, Ink,
    InkShape, Joint, Keepout, LabelKind, LandKind, LandShape, Layer, Limits, Making, Measure, Net,
    NetClass, Part, Plane, Point, Schematic, Shape, Side, Size, Sizes, Teardrops, Text, Via,
    check_design, erc, id_in, is_inside, nets, whole,
};
use nova_parser::import::{ImportedDesign, import_design, save_design};
use nova_parser::parser::pcb_parser::serialize_pcb;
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
    let whole = whole(&design.project.schematic);
    let symbols = &whole.schematic.symbols;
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
    assert_eq!(schematic.sketches.len(), 1);
}

/// What is drawn on the sheet with these items.
fn sketched(items: &str) -> (Vec<Ink>, Vec<String>) {
    let dir = TempDir::new();
    dir.write("a.kicad_sch", &sheet(items));
    let design = dir.import("a.kicad_sch");
    let sketches = design.project.schematic.sketches.into_values();
    (sketches.map(|sketch| sketch.ink).collect(), design.notes)
}

fn written(items: &str) -> Text {
    let (inks, _) = sketched(items);
    let texts = inks.into_iter().filter_map(|ink| match ink.shape {
        InkShape::Text(text) => Some(text),
        _ => None,
    });
    let texts: Vec<Text> = texts.collect();
    let [text] = &texts[..] else {
        panic!("{texts:?}");
    };
    text.clone()
}

#[test]
fn takes_over_what_is_drawn_on_a_sheet() {
    let stroke = "(stroke (width 0.3) (type dash)) (fill (type none))";
    let plain = "(stroke (width 0) (type default)) (fill (type none))";
    let items = [
        format!("(polyline (pts (xy 0 0) (xy 10 0) (xy 10 5)) {stroke} (uuid \"b\"))"),
        format!("(rectangle (start 20 0) (end 30 5) {plain})"),
        format!("(circle (center 40 5) (radius 2) {plain})"),
        format!("(arc (start 50 0) (mid 52 1) (end 54 0) {plain})"),
        "(polyline (pts (xy 60 0) (xy 62 0) (xy 62 2) (xy 60 0)) (stroke (width 0)) \
         (fill (type outline)))"
            .to_string(),
        "(image (at 0 0))".to_string(),
    ];
    let (inks, notes) = sketched(&items.concat());
    assert_eq!(inks.len(), 6, "{inks:?}");
    let has = |shape: InkShape, width: i64| {
        let ink = Ink { shape, width };
        assert!(inks.contains(&ink), "{ink:?} is not in {inks:?}");
    };
    let line = |from, to| InkShape::Line { from, to };
    has(line(mm(0.0, 0.0), mm(10.0, 0.0)), 300_000);
    has(line(mm(10.0, 0.0), mm(10.0, 5.0)), 300_000);
    // One without a width is as wide as other lines.
    let polygon = |contour, filled| InkShape::Polygon { contour, filled };
    let around = Contour::rectangle(mm(20.0, 0.0), mm(30.0, 5.0));
    has(polygon(around, false), 0);
    let circle = InkShape::Circle {
        at: mm(40.0, 5.0),
        radius: 2_000_000,
        filled: false,
    };
    has(circle, 0);
    let arc = InkShape::Arc {
        from: mm(50.0, 0.0),
        over: mm(52.0, 1.0),
        to: mm(54.0, 0.0),
    };
    has(arc, 0);
    let corners = [mm(60.0, 0.0), mm(62.0, 0.0), mm(62.0, 2.0)];
    has(polygon(Contour::polygon(corners), true), 0);
    let notes = notes.join("\n");
    assert!(notes.contains("left out 1 picture"), "{notes}");
}

#[test]
fn takes_over_the_paper_and_the_title_block() {
    let dir = TempDir::new();
    let of = |items: &str| {
        dir.write("a.kicad_sch", &sheet(items));
        dir.import("a.kicad_sch")
    };
    let paper = |text: &str| {
        let design = of(text);
        design.project.schematic.sheets[0].frame
    };
    let on = |x: f64, y: f64| {
        let end = mm(x, y);
        let (width, height) = (end.x, end.y);
        Some(Frame {
            at: Point::default(),
            size: Size { width, height },
        })
    };
    assert_eq!(paper(""), None);
    assert_eq!(paper("(paper \"A3\")"), on(420.0, 297.0));
    assert_eq!(paper("(paper \"A4\" portrait)"), on(210.0, 297.0));
    assert_eq!(paper("(paper \"USLedger\")"), on(431.8, 279.4));
    assert_eq!(paper("(paper \"C\")"), on(558.8, 431.8));
    assert_eq!(paper("(paper \"User\" 300 200.5)"), on(300.0, 200.5));
    for useless in ["\"User\" 3 200", "\"User\"", "\"User\" x y", "\"Napkin\""] {
        assert_eq!(paper(&format!("(paper {useless})")), None, "{useless}");
    }

    let block = "(title_block (title \"Motor driver\") (date \"2026-12-27\") (rev \"B\")
         (company \"Acme\") (comment 2 \"second\") (comment 1 \"first\") (comment 3 \"\"))";
    let design = of(block);
    let wanted = Heading {
        title: "Motor driver".into(),
        company: "Acme".into(),
        revision: "B".into(),
        date: "2026-12-27".into(),
        notes: vec!["first".into(), "second".into()],
    };
    assert_eq!(design.project.schematic.heading, wanted);
}

#[test]
fn texts_of_a_sheet_are_where_they_were() {
    let text = |at: &str, justify: &str| {
        written(&format!(
            "(text \"one\\ntwo\" (at {at}) (effects (font (size 1.4 1.4)) {justify}))"
        ))
    };
    // Its letters stand on the point, the last line lowest: a line is 2.4 high.
    let bottom = text("10 20 0", "(justify left bottom)");
    assert_eq!(bottom.text, "one\ntwo");
    assert_eq!((bottom.align, bottom.size), (Align::Left, 1_400_000));
    assert_eq!(bottom.at, mm(10.0, 20.0 - 0.7 - 2.4));
    assert_eq!(text("10 20 0", "").at, mm(10.0, 20.0 - 1.2));
    let top = text("10 20 0", "(justify right top)");
    assert_eq!((top.at, top.align), (mm(10.0, 20.7), Align::Right));
    // One that leads up has its lines beside each other.
    let up = text("10 20 90", "(justify left top)");
    assert_eq!((up.at, up.turn), (mm(10.7, 20.0), 90_000));
    // None is upside down: only the side changes, which the file says as well.
    let back = text("10 20 180", "(justify right)");
    assert_eq!((back.turn, back.align), (0, Align::Right));
    assert_eq!(text("10 20 270", "").turn, 90_000);
}

#[test]
fn a_text_in_a_box_has_the_box_around_it() {
    let effects = "(effects (font (size 1 1)) (justify left top))";
    let framed =
        "(at 10 10 0) (size 20 8) (margins 1 2 1 1) (stroke (width 0.2)) (fill (type none))";
    let (inks, _) = sketched(&format!("(text_box \"hello\" {framed} {effects})"));
    let around = InkShape::Polygon {
        contour: Contour::rectangle(mm(10.0, 10.0), mm(30.0, 18.0)),
        filled: false,
    };
    assert!(
        inks.iter()
            .any(|ink| (&ink.shape, ink.width) == (&around, 200_000))
    );
    let text = written(&format!("(text_box \"hello\" {framed} {effects})"));
    assert_eq!((text.at, text.align), (mm(11.0, 12.5), Align::Left));
    // What does not fit in a line goes on in the next one.
    let long = "word ".repeat(20);
    let text = written(&format!("(text_box \"{long}\" {framed} {effects})"));
    let lines: Vec<&str> = text.text.lines().collect();
    assert!(
        lines.len() > 3 && lines.iter().all(|line| line.len() < 40),
        "{lines:?}"
    );
    // In the middle, and upward along the left side.
    let turned = framed.replace("(at 10 10 0)", "(at 10 10 90)");
    let text = written(&format!(
        "(text_box \"up\" {turned} (effects (font (size 1 1)) (justify top)))"
    ));
    assert_eq!((text.turn, text.align), (90_000, Align::Middle));
    assert_eq!(text.at, mm(12.5, 14.0));
    // A table is as many boxes.
    let cell = |x: i32| format!("(table_cell \"c{x}\" (at {x} 0 0) (size 5 5) {effects})");
    let (inks, _) = sketched(&format!(
        "(table (column_count 2) (cells {} {}))",
        cell(0),
        cell(5)
    ));
    assert_eq!(inks.len(), 4);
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

/// The units of a part as they are placed: the name of each and where it is.
fn units_of(design: &ImportedDesign, reference: &str) -> Vec<(String, Point)> {
    let schematic = &design.project.schematic;
    let symbols = &schematic.symbols;
    let (id, symbol) = (symbols.iter())
        .find(|(_, symbol)| symbol.reference == reference)
        .unwrap();
    let first = (symbol.unit.clone().unwrap(), symbol.at);
    let others = schematic.units.values().filter(|unit| unit.symbol == *id);
    let mut units: Vec<_> = others.map(|unit| (unit.unit.clone(), unit.at)).collect();
    units.push(first);
    units.sort_by(|a, b| a.0.cmp(&b.0));
    units
}

#[test]
fn the_units_of_a_part_stay_where_they_are() {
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
    assert_eq!(
        units_of(&design, "U1"),
        [
            ("A".to_string(), mm(50.8, 50.8)),
            ("B".to_string(), mm(101.6, 76.2))
        ]
    );
    // The hidden supply pin is on the net of its name, as in KiCad. All units
    // have it, but nothing leads to it at the second one.
    let labels = design.project.schematic.labels.values();
    let labels: Vec<_> = labels
        .map(|label| (label.name.as_str(), label.at))
        .collect();
    assert_eq!(labels, [("VDD", mm(50.8, 45.72))]);
    expect(
        &design,
        &[("N_U1_2", &["U1.2", "U1.3"]), ("VDD", &["U1.8"])],
    );
    let (_, info) = design.project.libraries.symbols[0].resolve_all().remove(0);
    assert_eq!(info.prefix.as_deref(), Some("U"));
}

#[test]
fn a_pin_of_all_units_is_joined_to_what_leads_to_it() {
    let dir = TempDir::new();
    let items = [
        symbol("Mine:Dual", "U1", "LM", "50.8 50.8 0", "(unit 2)"),
        symbol("Mine:Dual", "U1", "LM", "101.6 50.8 0", "(unit 1)"),
        // To the supply pin at the second unit, which is hidden.
        symbol("Device:R", "R1", "", "50.8 41.91 0", ""),
    ];
    let shown = |items: &str| sheet(items).replace(" hide (name \"VDD\")", " (name \"VDD\")");
    dir.write("a.kicad_sch", &sheet(&items.concat()));
    expect(&dir.import("a.kicad_sch"), &[("VDD", &["R1.2", "U1.8"])]);
    dir.write("a.kicad_sch", &shown(&items.concat()));
    expect(&dir.import("a.kicad_sch"), &[("U1.8", &["R1.2", "U1.8"])]);
    // If only the second one is there, that one has the pin.
    dir.write("a.kicad_sch", &shown(&(items[0].clone() + &items[2])));
    let design = dir.import("a.kicad_sch");
    expect(&design, &[("N_R1_2", &["R1.2", "U1.8"])]);
    assert_eq!(units_of(&design, "U1"), [("B".into(), mm(50.8, 50.8))]);
}

#[test]
fn the_units_of_a_part_can_be_drawn_in_different_styles() {
    let dir = TempDir::new();
    let other = "(symbol \"Dual_2_2\"
      (pin input line (at -7.62 0 0) (length 2.54) (name \"INB\") (number \"3\"))
      (pin output line (at 7.62 0 180) (length 2.54) (name \"OUTB\") (number \"4\")))
    (symbol \"Dual_0_1\"";
    let items = [
        symbol("Mine:Dual", "U1", "LM", "50.8 50.8 0", "(unit 1)"),
        symbol(
            "Mine:Dual",
            "U1",
            "LM",
            "101.6 50.8 0",
            "(unit 2) (body_style 2)",
        ),
        symbol("Mine:Dual", "U2", "LM", "101.6 76.2 0", "(unit 2)"),
        wire("55.88 50.8", "93.98 50.8"),
        wire("55.88 50.8", "55.88 76.2"),
        wire("55.88 76.2", "96.52 76.2"),
    ];
    // What both units have is of the first style, so that they share nothing.
    let text = sheet(&items.concat()).replacen("(symbol \"Dual_0_1\"", other, 1);
    dir.write("a.kicad_sch", &text);
    let design = dir.import("a.kicad_sch");
    let found = connections(&design);
    let joined = ["U1.2", "U1.3", "U2.3"].map(String::from);
    assert!(
        found.values().any(|pins| {
            let mut pins = pins.clone();
            pins.sort();
            pins == joined
        }),
        "{found:?}"
    );
    assert_eq!(found["VDD"], ["U1.8", "U2.8"]);
    assert_eq!(design.project.libraries.symbols[0].resolve_all().len(), 2);
    let wrong = check_design(&design.project).into_iter();
    let wrong: Vec<String> = wrong.map(|finding| finding.message).collect();
    assert_eq!(wrong, ["U2: unit A is on no sheet"]);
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

/// What a symbol is called for each use of its sheet, on the way there.
fn instances(uses: &[(u128, &str, u32)]) -> String {
    let paths = uses.iter().map(|(sheet, reference, unit)| {
        let root = Uuid::from_u128(1);
        let sheet = Uuid::from_u128(*sheet);
        format!("(path \"/{root}/{sheet}\" (reference \"{reference}\") (unit {unit}))")
    });
    let paths: String = paths.collect();
    format!("(instances (project \"a\" {paths}))")
}

/// Labels with their sheets, by name.
fn labels(schematic: &Schematic) -> Vec<(&str, &str, LabelKind)> {
    let mut labels: Vec<_> = (schematic.labels.values())
        .map(|label| {
            let sheet = schematic.sheet(label.sheet).unwrap();
            (sheet.name.as_str(), label.name.as_str(), label.kind)
        })
        .collect();
    labels.sort_by_key(|(sheet, name, kind)| (*sheet, *name, format!("{kind:?}")));
    labels
}

#[test]
fn a_sheet_that_is_used_twice_has_two_blocks() {
    let dir = TempDir::new();
    let (left, right) = (21, 22);
    let uses = instances(&[(left, "R1", 1), (right, "R2", 1)]);
    let resistor = symbol("Device:R", "R1", "", "50.8 50.8 0", &uses);
    let id = resistor.split("(uuid \"").nth(1).unwrap()[..36].to_string();
    let child = [
        resistor,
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
    let board = |sheet: u128, reference: &str| {
        let sheet = Uuid::from_u128(sheet);
        format!(
            "(footprint \"a:A\" (at 0 0) (layer \"F.Cu\") (path \"/{sheet}/{id}\")
             (property \"Reference\" \"{reference}\" (at 0 0)))"
        )
    };
    let parts = [board(left, "X"), board(right, "R2")].concat();
    dir.write(
        "a.kicad_pcb",
        &format!("(kicad_pcb (version 20240108) {parts})"),
    );
    let design = dir.import("a.kicad_sch");
    expect(
        &design,
        &[
            ("SIGNAL", &["R1.1", "R9.2"]),
            ("Right/IN", &["R2.1"]),
            // The same label on two sheets is two nets.
            ("Left/LOW", &["R1.2"]),
            ("Right/LOW", &["R2.2"]),
            // A global one is one net.
            ("ALL", &["J?.1", "J?.1"]),
        ],
    );

    let schematic = &design.project.schematic;
    let sheets: Vec<(&str, &str)> = (schematic.sheets.iter())
        .map(|sheet| (sheet.name.as_str(), sheet.file.as_str()))
        .collect();
    assert_eq!(sheets, [("", ""), ("child", "sheets/child.nva_sch")]);
    use LabelKind::{Global, Port, Signal};
    assert_eq!(
        labels(schematic),
        [
            ("", "SIGNAL", Signal),
            ("child", "ALL", Global),
            ("child", "IN", Port),
            ("child", "LOW", Signal),
        ]
    );
    let resistor = |reference: &str| {
        let symbols = schematic.symbols.iter();
        let mut symbols = symbols.filter(|(_, symbol)| symbol.reference == reference);
        symbols.next().map(|(id, symbol)| (*id, symbol.at))
    };
    let (inside, at) = resistor("R1").unwrap();
    assert_eq!((at, resistor("R2")), (mm(50.8, 50.8), None));
    let blocks: Vec<_> = (schematic.blocks.values())
        .map(|block| {
            let pins = block.pins.iter().map(|pin| (pin.name.as_str(), pin.at));
            let references = block.references.iter();
            let references = references.map(|(path, name)| (path.clone(), name.as_str()));
            (
                block.name.as_str(),
                block.at,
                block.size,
                pins.collect::<Vec<_>>(),
                references.collect::<Vec<_>>(),
            )
        })
        .collect();
    let (one, two) = (mm(100.0, 50.0), mm(100.0, 100.0));
    assert!(
        schematic
            .blocks
            .values()
            .all(|block| block.file == "sheets/child.nva_sch")
    );
    assert_eq!(
        blocks,
        [
            ("Left", one, size(20.0, 20.0), vec![("IN", one)], vec![]),
            (
                "Right",
                two,
                size(20.0, 20.0),
                vec![("IN", two)],
                vec![(vec![inside], "R2")]
            ),
        ]
    );
    // The parts on the board belong to the symbol in one of the blocks.
    let whole = whole(schematic);
    let mut linked: Vec<_> = (design.project.board.parts.values())
        .map(|part| {
            let symbol = &whole.schematic.symbols[&part.symbol.unwrap()];
            (part.reference.as_str(), symbol.reference.as_str())
        })
        .collect();
    linked.sort_unstable();
    assert_eq!(linked, [("R2", "R2"), ("X", "R1")]);
}

#[test]
fn a_sheet_with_other_units_for_each_use_is_there_for_each() {
    let dir = TempDir::new();
    let uses = instances(&[(21, "U1", 1), (22, "U1", 2)]);
    let child = [
        symbol("Mine:Dual", "U1", "LM", "50.8 50.8 0", &uses),
        "(hierarchical_label \"IN\" (shape input) (at 45.72 50.8 90))".into(),
        "(label \"OUT\" (at 55.88 50.8 0))".into(),
        "(global_label \"ALL\" (shape input) (at 60 60 0))".into(),
        symbol("Mine:Corner", "J?", "", "57.46 65.08 0", ""),
    ];
    dir.write("child.kicad_sch", &sheet(&child.concat()));
    let main = [
        sub_sheet("Left", "child.kicad_sch", 21, "IN", "100 50"),
        sub_sheet("Right", "child.kicad_sch", 22, "IN", "100 100"),
        symbol("Device:R", "R9", "", "80 46.19 0", ""),
        wire("80 50", "100 50"),
        "(label \"SIGNAL\" (at 90 50 0))".into(),
    ];
    dir.write("a.kicad_sch", &sheet(&main.concat()));
    let design = dir.import("a.kicad_sch");
    let found = connections(&design);
    for (name, pins) in [
        ("SIGNAL", ["R9.2", "U1.1"].as_slice()),
        ("Left/OUT", &["U1.2"]),
        ("Right/IN", &["U1.3"]),
        ("Right/OUT", &["U1.4"]),
        ("ALL", &["J?.1", "J?.1"]),
    ] {
        assert_eq!(
            found.get(name).map_or(&[][..], Vec::as_slice),
            pins,
            "{name}: {found:?}"
        );
    }
    let schematic = &design.project.schematic;
    let sheets: Vec<&str> = (schematic.sheets.iter())
        .map(|sheet| sheet.file.as_str())
        .collect();
    assert_eq!(sheets, ["", "sheets/Left.nva_sch", "sheets/Right.nva_sch"]);
    assert!(schematic.blocks.is_empty());
    let dual = (schematic.symbols.values()).filter(|symbol| symbol.reference == "U1");
    assert_eq!(dual.count(), 1);
    let notes = design.notes.join("\n");
    assert!(notes.contains("each use of a sheet"), "{notes}");
}

#[test]
fn a_flag_for_power_stays_where_its_net_is_one() {
    let dir = TempDir::new();
    let flag = |at: &str| symbol("power:PWR_FLAG", "#FLG1", "PWR_FLAG", at, "");
    let child = [
        flag("10 10 0"),
        "(global_label \"VCC\" (shape input) (at 10 10 0))".into(),
        flag("20 10 0"),
        "(label \"OWN\" (at 20 10 0))".into(),
    ];
    dir.write("child.kicad_sch", &sheet(&child.concat()));
    let main = [
        sub_sheet("Left", "child.kicad_sch", 21, "", "100 50"),
        sub_sheet("Right", "child.kicad_sch", 22, "", "100 100"),
        flag("30 10 0"),
        "(label \"VIN\" (at 30 10 0))".into(),
    ];
    let main = main
        .concat()
        .replace("(pin \"\" input (at 100 50 180))", "");
    let main = main.replace("(pin \"\" input (at 100 100 180))", "");
    dir.write("a.kicad_sch", &sheet(&main));
    let design = dir.import("a.kicad_sch");
    use LabelKind::{Global, Power, Signal};
    assert_eq!(
        labels(&design.project.schematic),
        [
            ("", "VIN", Power),
            ("", "VIN", Signal),
            ("child", "OWN", Signal),
            ("child", "VCC", Global),
            ("child", "VCC", Power),
        ]
    );
    let notes = design.notes.join("\n");
    assert!(notes.contains("left out 1 power flag"), "{notes}");
}

#[test]
fn the_units_of_a_part_can_be_on_several_sheets() {
    let dir = TempDir::new();
    let child = [
        symbol("Mine:Dual", "U1", "LM", "101.6 76.2 180", "(unit 2)"),
        wire("106.68 76.2", "120 76.2"),
        "(label \"HERE\" (at 120 76.2 0))".to_string(),
    ];
    dir.write("child.kicad_sch", &sheet(&child.concat()));
    let main = [
        symbol("Mine:Dual", "U1", "LM", "50.8 50.8 0", "(unit 1)"),
        wire("55.88 50.8", "106.68 50.8"),
        sub_sheet("Sub", "child.kicad_sch", 21, "IN", "150 50"),
    ];
    dir.write("a.kicad_sch", &sheet(&main.concat()));
    let design = dir.import("a.kicad_sch");
    let schematic = &design.project.schematic;
    assert_eq!(schematic.blocks.len(), 1);
    let symbols: Vec<_> = schematic.symbols.values().collect();
    assert_eq!(symbols.len(), 1);
    assert_eq!(
        (symbols[0].sheet, symbols[0].at),
        (FIRST_SHEET, mm(50.8, 50.8))
    );
    let units: Vec<_> = schematic.units.values().collect();
    assert_eq!(units.len(), 1);
    assert_eq!(
        (units[0].sheet, units[0].at, &*units[0].unit),
        (schematic.sheets[1].id, mm(101.6, 76.2), "B")
    );
    expect(&design, &[("Sub/HERE", &["U1.3"]), ("VDD", &["U1.8"])]);
    assert_eq!(design.notes, [""; 0]);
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
    let design = dir.import("a.kicad_sch");
    expect(
        &design,
        &[("DATA0", &["R2.2"]), ("DATA1", &["R1.1", "R2.1"])],
    );
    let schematic = &design.project.schematic;
    assert_eq!(schematic.buses.len(), 2);
    let block = schematic.blocks.values().next().unwrap();
    assert_eq!(block.pins[0].name, "D[0..1]");
}

#[test]
fn wires_leave_a_bus_over_its_entries() {
    let dir = TempDir::new();
    let entry = |at: &str, size: &str| format!("(bus_entry (at {at}) (size {size}))");
    let items = [
        "(bus (pts (xy 10 10) (xy 10 80)))".to_string(),
        "(bus (pts (xy 20 82) (xy 30 82)))".into(),
        "(label \"D[0..1]\" (at 10 80 0))".into(),
        // Two of them begin at one point of the bus.
        entry("10 20", "2 2"),
        entry("10 20", "-2 2"),
        wire("12 22", "20 22"),
        "(label \"D0\" (at 20 22 0))".into(),
        wire("8 22", "0 22"),
        "(label \"D1\" (at 0 22 0))".into(),
        symbol("Device:R", "R1", "", "20 25.81 0", ""),
        symbol("Device:R", "R2", "", "0 25.81 0", ""),
        // From bus to bus.
        "(bus (pts (xy 18 80) (xy 10 80)))".into(),
        entry("18 80", "2 2"),
        "(label \"D[0..1]\" (at 30 82 0))".into(),
    ];
    dir.write("a.kicad_sch", &sheet(&items.concat()));
    let design = dir.import("a.kicad_sch");
    expect(&design, &[("D0", &["R1.1"]), ("D1", &["R2.1"])]);
    let schematic = &design.project.schematic;
    assert_eq!((schematic.wires.len(), schematic.buses.len()), (4, 4));
    let of_buses: Vec<_> = (erc(&design.project).into_iter())
        .filter(|finding| finding.message.contains("bus"))
        .collect();
    assert_eq!(of_buses, []);
}

const BOARD: &str = r#"(kicad_pcb (version 20240108)
  (footprint "Mine:TWO" (locked yes) (layer "F.Cu") (at 100 50 90)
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
  (footprint "Mine:TWO" locked (layer "B.Cu") (at 120 50 90)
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
    // Both ways to write it, and one that is not.
    let locked = ["R1", "R2", "J1"].map(|reference| part(reference).locked);
    assert_eq!(locked, [true, true, false]);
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

    let outline = board.outline.as_ref().unwrap().as_rectangle().unwrap();
    assert_eq!(
        (outline.from, outline.to),
        (mm(90.0, 40.0), mm(130.0, 60.0))
    );
    let straight = board.tracks.values().filter(|t| t.layer == Layer::Top);
    assert_eq!(straight.count(), 1);
    assert!(board.tracks.len() > 3, "the arc is drawn in pieces");
    // Nothing says how many layers there are, but one inside is used.
    let inner = board.tracks.values().filter(|t| t.layer == Layer::Inner(1));
    assert_eq!((board.layers, inner.count(), board.vias.len()), (3, 1, 1));
    assert!(design.notes.iter().any(|note| note.contains("1 zone")));
}

const COPPER: &str = r#"(kicad_pcb (version 20240108)
  (layers (0 "F.Cu" signal) (1 "In1.Cu" signal) (2 "In2.Cu" power) (31 "B.Cu" signal) (36 "B.SilkS" user))
  (general (thickness 0.8))
  (setup (pad_to_mask_clearance 0.07) (pad_to_paste_clearance -0.02) (tenting none))
  (net 0 "") (net 1 "GND") (net 2 "/A")
  (footprint "Mine:U" (layer "F.Cu") (at 10 10 90)
    (property "Reference" "U1" (at 0 -2 90) (layer "F.SilkS") (effects (font (size 0.9 0.8) (thickness 0.1))))
    (fp_text user "+" (at 2 1 180) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.1))))
    (fp_circle (center 1 0) (end 1.5 0) (layer "Edge.Cuts"))
    (pad "1" thru_hole circle (at 0 0 90) (size 2 2) (drill 1) (layers "*.Cu") (net 1 "GND"))
    (pad "2" smd rect (at 3 0 90) (size 1 1) (layers "F.Cu") (net 3 "unconnected-(U1-Pad2)"))
    (pad "3" smd rect (at 5 0 90) (size 1 1) (layers "F.Cu") (net 2 "/A"))
    (zone (net 0) (net_name "") (layers "F.Cu" "In2.Cu") (keepout (tracks allowed) (vias not_allowed) (pads allowed) (copperpour not_allowed) (footprints not_allowed))
      (polygon (pts (xy 8 8) (xy 9 8) (xy 9 9)))))
  (footprint "Mine:U" (layer "B.Cu") (at 30 10 180)
    (property "Reference" "U2" (at 0 2 0) (layer "B.SilkS") (hide yes) (effects (font (size 0.9 0.8) (thickness 0.1)) (justify mirror)))
    (fp_text user "+" (at 2 -1 270) (layer "B.SilkS") (effects (font (size 1 1) (thickness 0.1)) (justify mirror)))
    (pad "1" thru_hole circle (at 0 0 180) (size 2 2) (drill 1) (layers "*.Cu") (net 1 "GND"))
    (pad "2" smd rect (at 3 0 180) (size 1 1) (layers "B.Cu"))
    (pad "3" smd rect (at 5 0 180) (size 1 1) (layers "B.Cu") (net 2 "/A")))
  (gr_line (start 40 20) (end 0 20) (layer "Edge.Cuts"))
  (gr_line (start 40 20) (end 40 0) (layer "Edge.Cuts"))
  (gr_line (start 0 0) (end 40 0) (layer "Edge.Cuts"))
  (gr_line (start 0 0) (end 0 20) (layer "Edge.Cuts"))
  (gr_poly (pts (xy 20 5) (xy 22 5) (xy 22 8)) (layer "Edge.Cuts"))
  (gr_text "Rev" (at 5 15 45) (layer "B.SilkS") (effects (font (size 1 1) (thickness 0.2)) (justify left mirror)))
  (gr_line (start 1 1) (end 2 1) (stroke (width 0.1) (type solid)) (layer "Dwgs.User"))
  (gr_rect (start 1 1) (end 2 2) (stroke (width 0) (type solid)) (fill solid) (layer "In1.Cu") (net 2))
  (gr_line (start 1 1) (end 2 1) (stroke (width 0.1) (type solid)) (layer "F.Mask"))
  (segment (start 1 1) (end 5 1) (width 0.25) (layer "In2.Cu") (net 2))
  (segment (start 1 2) (end 5 2) (width 0.25) (layer "F.Cu") (net 0))
  (via (at 1 1) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 2))
  (via blind (at 5 1) (size 0.5) (layers "In2.Cu" "F.Cu") (net 1))
  (zone (net 1) (net_name "GND") (layers "F&B.Cu" "In1.Cu") (hatch edge 0.5) (priority 3)
    (connect_pads (clearance 0.4)) (min_thickness 0.3) (fill yes (thermal_gap 0.5) (thermal_bridge_width 0.6))
    (polygon (pts (xy 0 0) (arc (start 10 0) (mid 15 5) (end 10 10)) (xy 0 10)))
    (filled_polygon (layer "F.Cu") (pts (xy 0 0) (xy 10 0) (xy 10 10))))
  (zone (net 1) (net_name "GND") (layer "F.Cu") (connect_pads yes (clearance 0)) (fill yes (mode hatch) (hatch_thickness 0.4) (hatch_gap 0.9) (hatch_orientation 30)) (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1))))
  (zone (net 0) (net_name "") (layers "*.Cu") (connect_pads no (clearance 0.1)) (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1)))
    (polygon (pts (xy 0.5 0.1) (xy 0.6 0.1) (xy 0.6 0.2))))
)"#;

const RULES: &str = r#"{
  "board": {"design_settings": {"rules": {
    "min_clearance": 0.12, "min_track_width": 0.13, "min_via_diameter": 0.4, "min_through_hole_diameter": 0.21,
    "min_via_annular_width": 0.11, "min_hole_to_hole": 0.24, "min_hole_clearance": 0.23,
    "min_copper_edge_clearance": 0.45}}},
  "net_settings": {
    "classes": [
      {"name": "Default", "clearance": 0.2, "track_width": 0.22, "via_diameter": 0.65, "via_drill": 0.35, "diff_pair_width": 0.21, "diff_pair_gap": 0.18},
      {"name": "Slow", "track_width": 0.3, "priority": 5},
      {"name": "Power", "clearance": 0.25, "track_width": 0.8, "via_diameter": 0.9, "via_drill": 0.5, "priority": 1}],
    "netclass_patterns": [{"netclass": "Power", "pattern": "V*"}, {"netclass": "Gone", "pattern": "X"}],
    "netclass_assignments": {"/A": ["Slow"], "GND": "Power"}}}"#;

fn corners(contour: &Contour) -> Vec<Point> {
    contour.corners.iter().map(|corner| corner.at).collect()
}

#[test]
fn takes_over_whether_tracks_get_wider_at_pads() {
    let import = |items: &str| {
        let dir = TempDir::new();
        let text = format!("(kicad_pcb (version 20240108) {items})");
        let design = import_design(dir.write("a.kicad_pcb", &text)).unwrap();
        assert!(design.project.board.zones.is_empty());
        (design.project.board.rules.making.teardrops, design.notes)
    };
    let how = |is_on: &str| {
        format!(
            "(teardrops (best_length_ratio 0.6) (max_length 1) (best_width_ratio 0.8) \
             (max_width 2) (filter_ratio 0.9) (enabled {is_on}))"
        )
    };
    let via = |number: u8, is_on: &str| {
        format!(
            "(via (at {number} 0) (size 0.6) (drill 0.3) (layers \"F.Cu\" \"B.Cu\") {})",
            how(is_on)
        )
    };
    let pad = |is_on: &str| {
        format!(
            "(footprint \"X\" (layer \"F.Cu\") (at 5 5) \
             (pad \"1\" smd rect (at 0 0) (size 1 1) (layers \"F.Cu\") {}))",
            how(is_on)
        )
    };
    let zone = "(zone (net 0) (net_name \"\") (layer \"F.Cu\") (attr (teardrop (type padvia))) \
                (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1))))";
    let (none, notes) = import(&(via(1, "no") + &pad("no")));
    assert_eq!((none, notes.len()), (Teardrops::default(), 0));
    let (on, notes) = import(&(via(1, "yes") + &pad("no") + zone));
    let wanted = Teardrops {
        pads: false,
        vias: true,
        length: 60,
        width: 80,
    };
    assert_eq!((on, notes.len()), (wanted, 0));
    // Nova has them at all vias or at none.
    let (on, notes) = import(&(via(1, "yes") + &via(2, "no") + &pad("yes")));
    assert_eq!((on.pads, on.vias), (true, true));
    assert!(notes[0].contains("teardrops"), "{notes:?}");
    // Older boards have only their copper.
    let (on, notes) = import(zone);
    assert_eq!((on.pads, on.vias, notes.len()), (true, true, 0));
}

#[test]
fn takes_over_the_copper_of_a_board() {
    let dir = TempDir::new();
    dir.write("a.kicad_pro", RULES);
    let design = import_design(dir.write("a.kicad_pcb", COPPER)).unwrap();
    let board = &design.project.board;
    let net = |name: &str| Some(name.to_string());

    assert_eq!((board.layers, board.rules.limits.mask), (4, 70_000));
    let making = Making {
        thickness: 800_000,
        paste: 20_000,
        open_vias: true,
        ..Making::default()
    };
    assert_eq!(board.rules.making, making);
    let part = |reference: &str| {
        let mut parts = board.parts.values();
        parts.find(|part| part.reference == reference).unwrap()
    };
    // A pin that is not connected has a net of its own in KiCad.
    let nets = [("1", "GND"), ("3", "A")];
    for reference in ["U1", "U2"] {
        let nets = nets.map(|(land, net)| (land.to_string(), net.to_string()));
        assert_eq!(part(reference).nets, nets.into(), "{reference}");
    }

    let through = Via {
        at: mm(1.0, 1.0),
        size: 600_000,
        drill: 300_000,
        net: net("A"),
        ..Via::default()
    };
    // Without a hole in the file it is that of the class.
    let blind = Via {
        at: mm(5.0, 1.0),
        size: 500_000,
        drill: 500_000,
        from: Layer::Top,
        to: Layer::Inner(2),
        net: net("GND"),
    };
    let vias: Vec<&Via> = board.vias.values().collect();
    assert!(vias.len() == 2 && vias.contains(&&through) && vias.contains(&&blind));
    let tracks = board.tracks.values();
    let mut tracks: Vec<_> = tracks
        .map(|track| (track.layer, track.net.clone()))
        .collect();
    tracks.sort();
    assert_eq!(tracks, [(Layer::Top, None), (Layer::Inner(2), net("A"))]);

    let zone = |rank, clearance| {
        let mut zones = board.zones.values();
        zones
            .find(|zone| (zone.rank, zone.clearance) == (rank, clearance))
            .unwrap()
    };
    let round = zone(3, 400_000);
    assert_eq!((round.net.clone(), round.width), (net("GND"), 300_000));
    let layers = [Layer::Top, Layer::Inner(1), Layer::Bottom];
    assert_eq!(round.layers, layers.into());
    let thermal = Joint::Thermal {
        gap: 500_000,
        spoke: 600_000,
    };
    assert_eq!(round.joint, thermal);
    assert!(round.contour.corners.len() > 5);
    let solid = zone(0, 0);
    assert_eq!((solid.joint, solid.width), (Joint::Solid, 250_000));
    let hatch = Hatch {
        width: 400_000,
        gap: 900_000,
        turn: 30_000,
    };
    assert_eq!((solid.hatch, round.hatch), (Some(hatch), None));
    let apart = zone(0, 100_000);
    assert_eq!((apart.joint, &apart.net), (Joint::Apart, &None));
    assert_eq!(apart.layers.len(), 4);
    // It has a hole.
    let around = apart.contour.points();
    assert!(is_inside(mm(0.9, 0.5), &around) && !is_inside(mm(0.57, 0.12), &around));

    let keepout = board.keepouts.values().next().unwrap();
    assert_eq!(keepout.barred, [Barred::Vias, Barred::Fill].into());
    assert_eq!(keepout.layers, [Layer::Top, Layer::Inner(2)].into());
    let expected = [mm(8.0, 8.0), mm(9.0, 8.0), mm(9.0, 9.0)];
    assert_eq!(corners(&keepout.contour), expected);

    let note = "1 drawing: on the solder mask";
    let mut notes = design.notes.iter();
    assert!(notes.any(|said| said.contains(note)), "{:?}", design.notes);
}

#[test]
fn takes_over_what_is_drawn_on_a_board() {
    let dir = TempDir::new();
    let design = import_design(dir.write("a.kicad_pcb", COPPER)).unwrap();
    let board = &design.project.board;
    let outline = Contour::rectangle(mm(0.0, 0.0), mm(40.0, 20.0));
    assert_eq!(board.outline, Some(outline));
    // The one of the first footprint is above its middle, as that is turned.
    let mut cuts: Vec<_> = board.cuts.values().map(corners).collect();
    cuts.sort_by_key(Vec::len);
    let round = [mm(10.5, 9.0), mm(9.5, 9.0)];
    let triangle = [mm(20.0, 5.0), mm(22.0, 5.0), mm(22.0, 8.0)];
    assert_eq!(cuts, [round.to_vec(), triangle.to_vec()]);

    let mut parts: Vec<&Part> = board.parts.values().collect();
    parts.sort_by_key(|part| &part.reference);
    let caption = Caption {
        at: mm(0.0, -2.0),
        size: 900_000,
        turn: 0,
    };
    assert_eq!((parts[0].caption, parts[1].caption), (Some(caption), None));
    // The text of the footprint is the same on both sides.
    assert_eq!(parts[0].footprint, parts[1].footprint);
    let footprints = &design.project.libraries.footprints;
    let InkShape::Text(plus) = &footprints[0].ink[0].shape else {
        panic!("{:?}", footprints[0].ink);
    };
    assert_eq!(
        (footprints.len(), plus.at, plus.turn),
        (1, mm(2.0, 1.0), 90_000)
    );

    let drawn = |plane: Plane| {
        let mut drawings = board.drawings.values();
        drawings.find(|drawing| drawing.plane == plane).unwrap()
    };
    let text = Text {
        text: "Rev".into(),
        at: mm(5.0, 15.0),
        // It is mirrored first, so that it leads down to the left, and is read
        // from there.
        align: Align::Right,
        size: 1_000_000,
        turn: 45_000,
    };
    let ink = &drawn(Plane::Ink(Side::Bottom)).ink;
    assert_eq!((&ink.shape, ink.width), (&InkShape::Text(text), 200_000));
    assert_eq!(drawn(Plane::Note).ink.width, 100_000);
    let copper = drawn(Plane::Copper(Layer::Inner(1)));
    assert_eq!((copper.net.as_deref(), copper.ink.width), (Some("A"), 0));
    assert_eq!(board.drawings.len(), 3);
}

#[test]
fn takes_over_the_dimensions_of_a_board() {
    let dir = TempDir::new();
    let dimension = |kind: &str, layer: &str, ends: &str, more: &str| {
        format!(
            "(dimension (type {kind}) (layer \"{layer}\") (pts {ends}) {more} \
             (gr_text \"says\" (at 1 1) (layer \"{layer}\") (effects (font (size 1.5 1.5) (thickness 0.3)))) \
             (style (thickness 0.2) (arrow_length 1.27)))"
        )
    };
    let format = "(format (prefix \"\") (suffix \"\") (units 3) (units_format 1) (precision 4))";
    let items = [
        dimension(
            "aligned",
            "Dwgs.User",
            "(xy 0 0) (xy 10 0)",
            &format!("(height -5) {format}"),
        ),
        dimension(
            "orthogonal",
            "F.SilkS",
            "(xy 0 0) (xy 20 8)",
            "(height 3) (orientation 0)",
        ),
        dimension(
            "orthogonal",
            "F.SilkS",
            "(xy 0 0) (xy 20 8)",
            "(height 3) (orientation 1)",
        ),
        dimension(
            "radial",
            "B.SilkS",
            "(xy 5 5) (xy 9 5)",
            "(leader_length 2)",
        ),
    ];
    let board = |items: &str| {
        let text = format!("(kicad_pcb (version 20240108) {items})");
        import_design(dir.write("a.kicad_pcb", &text)).unwrap()
    };
    let design = board(&items.concat());
    let mut known: Vec<Dimension> = design.project.board.dimensions.into_values().collect();
    known.sort_by_key(|own| own.length());
    let expected = |plane, measure, from, to, away| Dimension {
        plane,
        measure,
        from,
        to,
        away,
        size: 1_500_000,
        width: 200_000,
    };
    let (origin, corner) = (mm(0.0, 0.0), mm(20.0, 8.0));
    let print = Plane::Ink(Side::Top);
    let round = Plane::Ink(Side::Bottom);
    let wanted = [
        expected(
            round,
            Measure::Radius,
            mm(5.0, 5.0),
            mm(9.0, 5.0),
            2_000_000,
        ),
        expected(print, Measure::Upright, origin, corner, 3_000_000),
        expected(
            Plane::Note,
            Measure::Direct,
            origin,
            mm(10.0, 0.0),
            -5_000_000,
        ),
        expected(print, Measure::Level, origin, corner, 3_000_000),
    ];
    assert_eq!(known, wanted);

    // What says something of its own, or is no size, is only drawn.
    let own = "(height 2) (format (override_value \"wide\"))";
    let items = [
        dimension("aligned", "Dwgs.User", "(xy 0 0) (xy 10 0)", own),
        dimension("leader", "Dwgs.User", "(xy 0 0) (xy 10 0)", ""),
        dimension("center", "Dwgs.User", "(xy 0 0) (xy 3 0)", ""),
        dimension("aligned", "F.Cu", "(xy 0 0) (xy 10 0)", "(height 2)"),
        "(dimension 40 (width 0.1) (layer Dwgs.User) (gr_text \"40 mm\" (at 20 0) (layer Dwgs.User) \
         (effects (font (size 1 1) (thickness 0.15)))) (feature1 (pts (xy 0 0) (xy 0 5))) \
         (crossbar (pts (xy 0 5) (xy 40 5))))"
            .to_string(),
    ];
    let design = board(&items.concat());
    let board = &design.project.board;
    assert_eq!(board.dimensions.len(), 0);
    let texts = board
        .drawings
        .values()
        .filter_map(|own| match &own.ink.shape {
            InkShape::Text(text) => Some(text.text.as_str()),
            _ => None,
        });
    let mut texts: Vec<&str> = texts.collect();
    texts.sort();
    assert_eq!(texts, ["10", "40 mm", "says", "says"]);
    let on_copper = |own: &&Drawing| own.plane == Plane::Copper(Layer::Top);
    assert!(board.drawings.values().filter(on_copper).count() > 3);
    let cross = InkShape::Line {
        from: mm(0.0, -3.0),
        to: mm(0.0, 3.0),
    };
    assert!(board.drawings.values().any(|own| own.ink.shape == cross));
    let across = InkShape::Line {
        from: mm(0.0, 5.0),
        to: mm(40.0, 5.0),
    };
    assert!(board.drawings.values().any(|own| own.ink.shape == across));
}

#[test]
fn a_text_in_a_box_on_a_board_stays() {
    let dir = TempDir::new();
    let text = "(kicad_pcb (version 20240108) (gr_text_box \"in\" (start 0 0) (end 10 5) (margins 1 1 1 1) \
        (layer \"F.SilkS\") (effects (font (size 1 1) (thickness 0.15)) (justify left top)) (border yes) \
        (stroke (width 0.1) (type solid))) (gr_text_box \"out\" (pts (xy 0 0) (xy 3 4) (xy -1 7) (xy -4 3)) \
        (angle 306.87) (layer \"F.SilkS\") (effects (font (size 1 1) (thickness 0.15))) (border no)) \
        (image (at 0 0) (layer \"F.SilkS\")))";
    let design = import_design(dir.write("a.kicad_pcb", text)).unwrap();
    let board = &design.project.board;
    let texts = board
        .drawings
        .values()
        .filter_map(|own| match &own.ink.shape {
            InkShape::Text(text) => Some((text.text.as_str(), text.at)),
            _ => None,
        });
    let texts: BTreeMap<&str, Point> = texts.collect();
    assert_eq!((texts["in"], board.drawings.len()), (mm(1.0, 1.5), 3));
    // In the middle of the one that is turned.
    let middle = texts["out"];
    assert!((middle.x + 500_000).abs() < 10_000 && (middle.y - 3_500_000).abs() < 10_000);
    let notes = design.notes.join("\n");
    assert!(notes.contains("left out 1 picture"), "{notes}");
}

#[test]
fn takes_over_the_rules_of_a_project() {
    let dir = TempDir::new();
    dir.write("a.kicad_pro", RULES);
    let path = dir.write("a.kicad_pcb", "(kicad_pcb (version 20240108))");
    let rules = import_design(&path).unwrap().project.board.rules;
    let limits = Limits {
        clearance: 120_000,
        width: 130_000,
        via: 400_000,
        drill: 210_000,
        ring: 110_000,
        hole_gap: 240_000,
        hole_clearance: 230_000,
        edge_clearance: 450_000,
        ..Limits::default()
    };
    assert_eq!(rules.limits, limits);
    let sizes = |clearance, width, via, drill| Sizes {
        clearance,
        width,
        via,
        drill,
        ..Sizes::default()
    };
    let in_pairs = |clearance, width, via, drill| Sizes {
        pair_width: Some(210_000),
        pair_gap: Some(180_000),
        ..sizes(clearance, width, via, drill)
    };
    assert_eq!(rules.defaults, in_pairs(200_000, 220_000, 650_000, 350_000));
    let classes = [
        NetClass {
            name: "Power".into(),
            nets: vec!["V*".into(), "GND".into()],
            sizes: in_pairs(250_000, 800_000, 900_000, 500_000),
        },
        NetClass {
            name: "Slow".into(),
            nets: vec!["A".into()],
            sizes: in_pairs(200_000, 300_000, 650_000, 350_000),
        },
    ];
    assert_eq!(rules.classes, classes);

    // Before KiCad 6 the classes were in the board.
    let old = r#"(kicad_pcb (version 20171130)
      (net_class Default "" (clearance 0.15) (trace_width 0.2) (via_dia 0.7) (via_drill 0.3) (diff_pair_gap 0.14) (add_net "/A"))
      (net_class Wide "" (clearance 0.3) (trace_width 1) (via_dia 0.8) (via_drill 0.4) (add_net "GND") (add_net "VCC")))"#;
    let dir = TempDir::new();
    let design = import_design(dir.write("a.kicad_pcb", old)).unwrap();
    let rules = design.project.board.rules;
    let expected = Sizes {
        pair_width: None,
        pair_gap: Some(140_000),
        ..sizes(150_000, 200_000, 700_000, 300_000)
    };
    assert_eq!(rules.defaults, expected);
    assert_eq!(rules.classes[0].nets, ["GND", "VCC"]);
    assert_eq!(rules.sizes_of(Some("GND")).width, 1_000_000);

    // A project file that says nothing useful is no reason to stop.
    dir.write("a.kicad_pro", "{");
    let design = import_design(dir.0.join("a.kicad_pcb")).unwrap();
    assert!(
        design
            .notes
            .iter()
            .any(|note| note.contains("project file"))
    );
}

/// A board with two chips of one footprint, of which pad 3 is a pad with
/// holes in it.
const CHIPS: &str = r#"(kicad_pcb (version 20240108)
  (layers (0 "F.Cu" signal) (1 "In1.Cu" signal) (31 "B.Cu" signal))
  (footprint "Mine:CHIP" (layer "F.Cu") (at 10 10) (property "Reference" "U1" (at 0 0) (layer "F.SilkS"))
    (pad "1" smd rect (at -1 0) (size 0.5 1) (layers "F.Cu"))
    (pad "2" smd rect (at 1 0) (size 0.5 1) (layers "F.Cu"))
    (pad "3" smd rect (at 0 0) (size 1 1) (layers "F.Cu"))
    (pad "3" thru_hole circle (at 0 0) (size 0.5 0.5) (drill 0.2) (layers "*.Cu"))
    (pad "4" thru_hole circle (at 0 2) (size 1 1) (drill 0.5) (layers "*.Cu")))
  (footprint "Mine:CHIP" (layer "F.Cu") (at 20 10) (property "Reference" "U2" (at 0 0) (layer "F.SilkS"))
    (pad "1" smd rect (at -1 0) (size 0.5 1) (layers "F.Cu")))
  (zone (net 0) (net_name "") (name "fine") (layers "F.Cu") (keepout (tracks allowed) (vias allowed) (pads allowed) (copperpour allowed) (footprints allowed))
    (polygon (pts (xy 0 0) (xy 5 0) (xy 5 5))))
  (zone (net 0) (net_name "") (layers "F.Cu") (keepout (tracks allowed) (vias allowed) (pads allowed) (copperpour allowed) (footprints allowed))
    (polygon (pts (xy 0 0) (xy 5 0) (xy 5 5))))
)"#;

/// Such as `(A.Reference == 'R0' || A.Reference == 'R1')`.
fn any_of(what: &str, start: &str, count: usize) -> String {
    let all = (0..count).map(|number| format!("{what} == '{start}{number}'"));
    format!("({})", all.collect::<Vec<_>>().join(" || "))
}

#[test]
fn rules_cannot_fill_the_memory() {
    let parts = any_of("A.Reference", "a-long-name-of-a-part-", 900);
    let pads = any_of("A.Pad_Number", "a-long-name-of-a-pad-", 900);
    let few = any_of("A.Pad_Number", "", 2);
    let (rules, notes) = custom_rules(&format!(
        r#"(rule many (condition "{parts} && {pads}") (constraint clearance (min 1mm)))
        (rule few (condition "A.Reference == 'U1' && {few}") (constraint clearance (min 1mm)))"#
    ));
    assert_eq!(rules.len(), 1, "{notes}");
    assert!(
        notes.contains("the rule \"many\" was left out: it has too many names"),
        "{notes}"
    );
}

#[test]
fn rules_cannot_take_forever() {
    let kinds = any_of("A.Library_Link", "*a*b*c", 900);
    let wants = "(constraint clearance (min 1mm))".repeat(1_000);
    let rule = format!(r#"(rule many (condition "{kinds}") {wants})"#);
    let (rules, notes) = custom_rules(&rule.repeat(3));
    assert!(rules.is_empty());
    assert!(notes.contains("its condition is too long"), "{notes}");
}

/// The rules that come of a text in a `.kicad_dru` file, as they are written
/// in a board, and what is said about them.
fn custom_rules(text: &str) -> (Vec<String>, String) {
    let dir = TempDir::new();
    dir.write("a.kicad_dru", &format!("(version 1)\n{text}"));
    let design = import_design(dir.write("a.kicad_pcb", CHIPS)).unwrap();
    let written = serialize_pcb(&design.project.board).unwrap();
    let rules = written.lines().map(str::trim);
    let rules = rules.filter(|line| line.starts_with("(rule "));
    (rules.map(String::from).collect(), design.notes.join("\n"))
}

#[test]
fn takes_over_rules_for_some_of_the_copper() {
    let (rules, notes) = custom_rules(
        r#"# (rule not_there)
        (rule "wide" (constraint track_width (min 0.2mm) (opt 10mil) (max 1mm)))
        (rule HV
           (layer outer)
           # Everything but others of its class.
           (condition "A.NetClass == 'HV' && B.NetClass != 'HV' && A.Type != 'Zone'")
           (constraint clearance (min 1.5mm)))
        (rule holes (condition "A.Type == 'Pad' || A.Type == 'Via'")
           (constraint hole_size (min 0.3mm) (max 0.02in)) (constraint annular_width (min 0.1mm)))
        (rule rest (condition "A.NetClass == 'Default' && A.NetName == '/a/*'")
           (constraint hole_to_hole (min 0.25mm)) (constraint hole_clearance (min 0.2mm)) (constraint edge_clearance (min 0.5mm))
           (constraint via_diameter (opt 0.6mm)))
        (rule off (severity ignore) (layer "In*.Cu") (constraint clearance (min 1mm)))"#,
    );
    // In KiCad the last rule counts, and in Nova the first.
    let expected = [
        r#"(rule "off" :layers inner1 :clearance min 0mm)"#,
        r#"(rule "rest" :nets "a/*" :classes "!*" :via usual 0.6mm :hole-gap min 0.25mm :hole-clearance min 0.2mm :edge-clearance min 0.5mm)"#,
        r#"(rule "holes" :kinds via pad hole :drill min 0.3mm max 0.508mm)"#,
        r#"(rule "holes" :kinds via pad :ring min 0.1mm)"#,
        r#"(rule "HV" :kinds track via pad drawing :classes "HV" :to-classes "!HV" :layers top bottom :clearance min 1.5mm)"#,
        r#"(rule "wide" :width min 0.2mm usual 0.254mm max 1mm)"#,
    ];
    assert_eq!(rules, expected, "{notes}");
    assert_eq!(notes, "");
}

#[test]
fn takes_over_rules_for_pairs_and_lengths() {
    let (rules, notes) = custom_rules(
        r#"(rule usb (condition "A.inDiffPair('/USB_D')")
             (constraint diff_pair_gap (min 0.1mm) (opt 0.15mm) (max 0.2mm)) (constraint diff_pair_uncoupled (max 5mm)))
           (rule all (condition "A.inDiffPair('*') && A.Type == 'Track'")
             (constraint track_width (min 0.2mm)) (constraint skew (max 0.1mm) (within_diff_pairs)))
           (rule bus (condition "A.NetName == '/DQ*'") (constraint length (min 20mm) (max 30mm)) (constraint skew (max 1mm)))"#,
    );
    let expected = [
        r#"(rule "bus" :nets "DQ*" :length min 20mm max 30mm :spread max 1mm)"#,
        r#"(rule "all" :kinds track :pairs "*" :width min 0.2mm :skew max 0.1mm)"#,
        r#"(rule "usb" :pairs "USB_D" :pair-gap min 0.1mm usual 0.15mm max 0.2mm :uncoupled max 5mm)"#,
    ];
    assert_eq!(rules, expected, "{notes}");
    assert_eq!(notes, "");
}

#[test]
fn takes_over_rules_for_pads_and_areas() {
    let (rules, notes) = custom_rules(
        r#"(rule "one pad" (condition "A.Type == 'Pad' && A.Reference == 'U1' && A.memberOfFootprint('Mine:CHIP') && A.Pad_Number == '3' && A.Pad_Type == 'Through-hole'")
             (constraint hole_size (min 0.2mm) (max 0.2mm)) (constraint annular_width (min 0.15mm)))
           (rule "between pads" (condition "A.Type == 'Pad' && B.Type == 'Pad' && A.Reference == 'U2' && B.Reference == 'U2' && A.Pad_Type == 'SMD' && B.Pad_Type == 'SMD'")
             (constraint clearance (min 0.15mm)))
           (rule "through" (condition "A.memberOfFootprint('U1') && A.Pad_Type == 'Through-hole' && A.Pad_Number != '3'")
             (constraint clearance (min 0.3mm)))
           (rule "all" (condition "A.memberOfFootprint('Mine:C*') && A.Pad_Number == '1'") (constraint clearance (min 0.3mm)))
           (rule "area" (condition "(A.NetName == '/x' && A.Type == 'Track' && A.enclosedByArea('fine'))")
             (constraint track_width (min 0.1mm)))"#,
    );
    let expected = [
        r#"(rule "area" :kinds track :nets "x" :areas "fine" :width min 0.1mm)"#,
        r#"(rule "all" :kinds pad :parts "U1.1" "U2.1" :clearance min 0.3mm)"#,
        r#"(rule "through" :kinds pad :parts "U1.4" :clearance min 0.3mm)"#,
        r#"(rule "between pads" :kinds pad :parts "U2" :to-kinds pad :to-parts "U2" :clearance min 0.15mm)"#,
        r#"(rule "one pad" :kinds pad :parts "U1.3" :drill min 0.2mm max 0.2mm :ring min 0.15mm)"#,
    ];
    assert_eq!(rules, expected, "{notes}");
    assert_eq!(
        notes,
        "areas in rules count for all copper that touches them"
    );
    // The area is there, and the one without a name is not.
    let dir = TempDir::new();
    let design = import_design(dir.write("a.kicad_pcb", CHIPS)).unwrap();
    let areas: Vec<&Keepout> = design.project.board.keepouts.values().collect();
    assert_eq!(areas.len(), 1);
    assert_eq!((&*areas[0].name, areas[0].barred.len()), ("fine", 0));
}

#[test]
fn says_which_rules_have_no_place_in_nova() {
    let (rules, notes) = custom_rules(
        r#"(rule "long" (constraint via_count (max 100)))
           (rule "thick" (condition "A.Thickness > 1mm") (constraint clearance (min 1mm)))
           (rule "mask" (layer "F.Mask") (constraint clearance (min 1mm)))
           (rule "part" (constraint clearance (min 1mm)) (constraint text_height (max 1mm)))
           (rule "odd" (condition "A.NetName == '/x' &&") (constraint clearance (min 1mm)))
           (rule "mixed" (condition "A.Reference == 'U1' && A.Pad_Type == 'SMD'") (constraint clearance (min 1mm)))"#,
    );
    assert_eq!(rules, [r#"(rule "part" :clearance min 1mm)"#]);
    let expected = [
        "the rule \"mixed\" was left out: pad 3 of U1 has a hole only in some places",
        "the rule \"odd\" was left out: its condition ends too early",
        "a part of the rule \"part\" was left out: Nova has none for `text_height`",
        "the rule \"mask\" was left out: it is for no layer of copper",
        "the rule \"thick\" was left out: Nova cannot ask for `A.Thickness`",
        "the rule \"long\" was left out: Nova has none for `via_count`",
    ];
    let mut notes: Vec<&str> = notes.lines().collect();
    notes.reverse();
    assert_eq!(notes, expected);

    let (rules, notes) = custom_rules("(rule \"open\"");
    assert!(rules.is_empty());
    assert!(
        notes.starts_with("the rules in a.kicad_dru cannot be read: line "),
        "{notes}"
    );
}

#[test]
fn an_outline_that_is_open_becomes_a_rectangle() {
    let dir = TempDir::new();
    let text = r#"(kicad_pcb (version 20240108)
      (gr_line (start 0 0) (end 40 0) (layer "Edge.Cuts"))
      (gr_line (start 40 0) (end 40 20) (layer "Edge.Cuts"))
      (gr_circle (center 5 5) (end 6 5) (layer "Edge.Cuts"))
      (gr_circle (center 90 5) (end 91 5) (layer "Edge.Cuts")))"#;
    let design = import_design(dir.write("a.kicad_pcb", text)).unwrap();
    let outline = Contour::rectangle(mm(0.0, 0.0), mm(40.0, 20.0));
    assert_eq!(design.project.board.outline, Some(outline));
    assert_eq!(design.project.board.cuts.len(), 2);
    assert!(design.notes.iter().any(|note| note.contains("not closed")));

    // Several boards can be made together. A line that is there twice counts
    // once.
    let text = r#"(kicad_pcb (version 20240108)
      (gr_rect (start 0 0) (end 40 20) (layer "Edge.Cuts"))
      (gr_rect (start 40 20) (end 0 0) (layer "Edge.Cuts"))
      (gr_rect (start 50 0) (end 60 20) (layer "Edge.Cuts")))"#;
    let design = import_design(dir.write("b.kicad_pcb", text)).unwrap();
    let outline = Contour::rectangle(mm(0.0, 0.0), mm(40.0, 20.0));
    assert_eq!(design.project.board.outline, Some(outline));
    let second = Contour::rectangle(mm(50.0, 0.0), mm(60.0, 20.0));
    assert!(design.project.board.cuts.values().eq([&second]));
    assert_eq!(design.notes, [""; 0]);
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
        let block = project.schematic.blocks.keys().next().unwrap();
        assert_eq!(placed.footprint.as_deref(), Some("TWO"));
        let part = (project.board.parts.values()).find(|part| part.reference == "R1");
        assert_eq!(
            part.unwrap().symbol,
            Some(id_in(&[*block], *symbol)),
            "{name}"
        );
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
fn a_symbol_has_the_footprint_that_its_part_has_on_the_board() {
    let dir = TempDir::new();
    let named = |name: &str| format!("(property \"Footprint\" \"{name}\")");
    let items = [
        symbol("Device:R", "R1", "", "50 50 0", &named("Mine:TWO")),
        symbol("Device:R", "R2", "", "80 50 0", &named("Mine:TWO")),
        symbol("Device:R", "R3", "", "90 50 0", &named("Mine:OTHER")),
    ];
    dir.write("a.kicad_sch", &sheet(&items.concat()));
    // The second was changed on the board; the third was not brought there yet.
    let part = |reference: &str, x: i64, pad: i64| {
        format!(
            "(footprint \"Mine:TWO\" (layer \"F.Cu\") (at {x} 50)
               (property \"Reference\" \"{reference}\" (at 0 0) (layer \"F.SilkS\"))
               (pad \"1\" smd rect (at 0 0) (size {pad} 1) (layers \"F.Cu\")))"
        )
    };
    let parts = [part("R1", 10, 1), part("R2", 20, 2), part("R3", 30, 1)];
    dir.write("a.kicad_pcb", &format!("(kicad_pcb {})", parts.concat()));
    let project = dir.import("a.kicad_sch").project;
    let names = |reference: &str| {
        let mut symbols = project.schematic.symbols.values();
        let symbol = symbols.find(|symbol| symbol.reference == reference);
        let part = (project.board.parts.values()).find(|part| part.reference == reference);
        let names = [&symbol.unwrap().footprint, &part.unwrap().footprint];
        names.map(|name| name.clone().unwrap())
    };
    assert_eq!(names("R1"), ["TWO", "TWO"]);
    assert_eq!(names("R2"), ["TWO_2", "TWO_2"]);
    assert_eq!(names("R3"), ["OTHER", "TWO"]);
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
        &child.to_str().unwrap().replace('\\', "/"),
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
    let design = dir.import("a.kicad_sch");
    let labels: Vec<_> = design.project.schematic.labels.values().collect();
    assert_eq!(labels[0].name, "{X}");
    assert!(nets(&design.project).is_empty());
}

#[test]
fn a_sheet_that_is_used_often_is_read_once() {
    let dir = TempDir::new();
    let texts = format!("(text \"{}\" (at 0 0 0))", "a".repeat(1_000_000));
    dir.write("child.kicad_sch", &sheet(&texts));
    let uses = (0..200).map(|i| sub_sheet(&format!("S{i}"), "child.kicad_sch", i, "IN", "0 0"));
    dir.write("a.kicad_sch", &sheet(&uses.collect::<String>()));
    let schematic = dir.import("a.kicad_sch").project.schematic;
    assert_eq!((schematic.sketches.len(), schematic.blocks.len()), (1, 200));
}

/// Two uses of a sheet that must become two sheets.
const APART: &str = r#"
(sheet (at 900 0) (size 1 1) (uuid "00000000-0000-0000-0000-0000000000a1")
  (property "Sheetname" "Apart1") (property "Sheetfile" "apart.kicad_sch"))
(sheet (at 900 9) (size 1 1) (uuid "00000000-0000-0000-0000-0000000000a2")
  (property "Sheetname" "Apart2") (property "Sheetfile" "apart.kicad_sch"))
"#;

/// Writes the sheet that [`APART`] uses.
fn apart(dir: &TempDir) {
    let uses = instances(&[(0xa1, "U1", 1), (0xa2, "U1", 2)]);
    let dual = symbol("Mine:Dual", "U1", "LM", "0 0 0", &uses);
    dir.write("apart.kicad_sch", &sheet(&dual));
}

#[test]
fn a_small_file_cannot_fill_the_memory() {
    let dir = TempDir::new();
    let fails = |text: &str| {
        dir.write("a.kicad_sch", text);
        let Err(error) = import_design(dir.0.join("a.kicad_sch")) else {
            panic!("nothing is wrong");
        };
        assert!(error.message.contains("too large"), "{error}");
    };
    let start = "(kicad_sch (version 20231120) (lib_symbols (symbol \"x:A\" (symbol \"A_1_1\"";
    let uses = "(symbol (lib_id \"x:A\") (at 0 0 0))".repeat(1000);
    let circles = "(circle (center 0 0) (radius 5))".repeat(3000);
    fails(&format!("{start} {circles}))) {uses})"));
    let about = format!("(property \"Description\" \"{}\")", "a".repeat(200_000));
    fails(&format!("{start}) {about})) {uses})"));
    // Units without anything in them take room too, for each use.
    let units = (2..3000).map(|unit| format!("(symbol \"A_{unit}_1\")"));
    let units: String = units.collect();
    fails(&format!("{start}) {units})) {uses})"));

    let long = "a".repeat(100_000);
    let bus = |name: &str| format!("(label \"{name}\" (at 0 0 0))");
    let alias = format!("(bus_alias \"A\" (members \"{long}\"))");
    fails(&sheet(&format!("{alias} {}", bus("{A}").repeat(2000))));
    let apart = |text: &str| {
        apart(&dir);
        sheet(&format!("{APART} {text}"))
    };
    fails(&apart(&bus("D[0..4000]").repeat(2000)));
    fails(&apart(&bus(&format!("{long}[0..4000]"))));
    fails(&apart(&bus(&format!("{long}{{{}}}", "a ".repeat(4000)))));

    // A sheet with much on it that is used often, and cannot stay one.
    let texts = format!("(text \"{}\" (at 0 0 0))", "a".repeat(1_000_000));
    dir.write("child.kicad_sch", &sheet(&texts));
    let uses = (0..200).map(|i| sub_sheet(&format!("S{i}"), "child.kicad_sch", i, "IN", "0 0"));
    let uses = apart(&uses.collect::<String>());
    fails(&uses);
    // Figures take more room than what is written about them.
    let boxes = "(rectangle (start 0 0) (end 1 1))".repeat(3000);
    dir.write("child.kicad_sch", &sheet(&boxes));
    fails(&uses);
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

    // The name of a sheet is in front of the names on it, if it is there for
    // each use.
    apart(&dir);
    dir.write("child.kicad_sch", &sheet(&many(&label)));
    let child = |name: &str| {
        let child = sub_sheet(name, "child.kicad_sch", 5, "IN", "0 0");
        format!("{APART} {child}")
    };
    fails("labels of a sheet", &sheet(&child(&long)));
    let power = "(symbol (lib_id \"power:GND\") (at 0 0 0) (property \"Value\" \"V\"))";
    let local = sheet(&power.repeat(2000)).replace("(power)", "(power local)");
    dir.write("child.kicad_sch", &local);
    fails("supplies of a sheet", &sheet(&child(&long)));
    let inner = (0..900).map(|i| sub_sheet(&format!("S{i}"), "b.kicad_sch", 6, "", "0 0"));
    let inner: String = inner.collect();
    dir.write("b.kicad_sch", &sheet(""));
    let inner = inner.replace("(pin \"\" input (at 0 0 180))", "");
    dir.write("child.kicad_sch", &sheet(&inner));
    fails("sheets of a sheet", &sheet(&child(&long.repeat(2))));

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
    // A wire leads to all of them.
    let pins = one("", "passive", &reference);
    let pins = pins.strip_suffix(')').unwrap();
    fails(
        "pins of one number",
        &format!("{pins} {})", wire("0 0", "2000 0")),
    );

    // Labels that get the name of their net.
    let links = many(&|i| format!("(hierarchical_label \"H{i}\" (at {i} 0 0))"));
    let net = format!(
        "{APART} {} (global_label \"{long}\" (at 0 0 0)) {links}",
        wire("0 0", "2000 0")
    );
    fails("labels of a net", &sheet(&net));

    // Buses that are one take the names of the first.
    let buses = many(&|i| format!("(label \"{{B{i}}}\" (at {i} 0 0))"));
    let bus = format!(
        "{APART} (bus (pts (xy 0 0) (xy 2000 0))) (label \"{{{long}}}\" (at 0 0 0)) {buses}"
    );
    fails("buses", &sheet(&bus));
}

#[test]
fn a_long_name_of_a_net_is_not_copied_without_end() {
    let dir = TempDir::new();
    let long = "a".repeat(100_000);
    let ends = "(start 1 1) (end 5 1) (width 0.25) (layer \"F.Cu\")";
    let around = "(polygon (pts (xy 0 0) (xy 1 0) (xy 1 1)))";
    let pads = "(pad \"1\" smd rect (at 3 0) (size 1 1) (layers \"F.Cu\") (net 1))";
    for (what, item) in [
        ("segment", format!("(segment {ends} (net 1))")),
        ("drawing", format!("(gr_line {ends} (net 1))")),
        ("via", "(via (at 1 1) (size 1) (drill 0.5) (net 1))".into()),
        ("zone", format!("(zone (net 1) (layer \"F.Cu\") {around})")),
        ("part", format!("(footprint \"a:A\" (at 0 0) {pads})")),
    ] {
        let items = item.repeat(1100);
        let text = format!("(kicad_pcb (version 20240108) (net 1 \"{long}\") {items})");
        let error = import_design(dir.write("a.kicad_pcb", &text)).err();
        let error = error.unwrap_or_else(|| panic!("{what}: nothing is wrong"));
        assert!(error.message.contains("too large"), "{what}: {error}");
    }

    // Many classes can have the same net, but each has it once.
    let board = dir.write("a.kicad_pcb", "(kicad_pcb (version 20240108))");
    let project = |classes: usize, listed: usize| {
        let names = |count: usize| (0..count).map(|number| format!("C{number}"));
        let classes = names(classes).map(|name| serde_json::json!({ "name": name }));
        let listed: Vec<String> = names(listed).chain(vec!["C0".into(); 1100]).collect();
        let project = serde_json::json!({ "net_settings": {
            "classes": classes.collect::<Vec<_>>(),
            "netclass_assignments": { (long.as_str()): listed },
        }});
        dir.write("a.kicad_pro", &project.to_string());
        import_design(&board)
    };
    let classes = project(1, 1).unwrap().project.board.rules.classes;
    assert!(classes[0].nets == [long.as_str()], "not once");
    let error = project(1100, 1100).expect_err("nothing is wrong");
    assert!(error.message.contains("too large"), "{error}");
}

#[test]
fn what_is_taken_over_can_be_saved_and_opened() {
    let dir = TempDir::new();
    let items = [
        symbol("Device:R", "R1", "a \\\"b\\\"\\n c", "50.8 50.8 0", ""),
        "(label \"~{RESET}\" (at 50.8 46.99 0))".into(),
        "(label \"A{slash}B\" (at 50.8 54.61 0))".into(),
    ];
    let further = sub_sheet("My: sheet/1", "b.kicad_sch", 21, "IN", "100 50");
    dir.write("a.kicad_sch", &sheet(&(items.concat() + &further)));
    dir.write("b.kicad_sch", &sheet(&items[1..].concat()));
    dir.write("a.kicad_pcb", BOARD);
    let design = dir.import("a.kicad_sch");
    let nets = connections(&design);
    assert_eq!(nets["/RESET"], ["R1.1"]);
    assert_eq!(nets["A/B"], ["R1.2"]);
    let folder = dir.0.join("taken");
    save_design(&folder, "taken", &design.project).unwrap();
    let mut opened = open_project(&folder).unwrap().project;
    let first = std::mem::take(&mut opened.schematic.sheets[0].file);
    assert_eq!(first, "taken.nva_sch");
    assert_eq!(opened.schematic, design.project.schematic);
    assert_eq!(opened.board, design.project.board);
    assert_eq!(opened.libraries, design.project.libraries);
    let copper = import_design(dir.write("b.kicad_pcb", COPPER)).unwrap();
    let folder_of_copper = dir.0.join("copper");
    save_design(&folder_of_copper, "copper", &copper.project).unwrap();
    let opened = open_project(&folder_of_copper).unwrap().project;
    assert_eq!(opened.board, copper.project.board);
    // Nothing that is there is written over.
    assert!(save_design(&folder, "taken", &design.project).is_err());
    let other = dir.0.join("other");
    let file = dir.write("other/sheets/b.nva_sch", "mine");
    let error = save_design(&other, "other", &design.project).unwrap_err();
    assert!(error.to_string().contains("already exists"), "{error}");
    assert_eq!(fs::read_to_string(file).unwrap(), "mine");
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

#[test]
fn takes_over_what_is_known_about_single_parts() {
    let dir = TempDir::new();
    let own = "(property \"Manufacturer\" \"Acme\") (property \"Quantity\" \"3\") \
               (property \"Datasheet\" \"https://a.example/b.pdf\") (property \"\" \"x\") \
               (instances (project \"a\" (path \"/00000000-0000-0000-0000-000000000001\" \
               (reference \"R2\") (unit 1) \
               (variant (name \"Pro\") (field (name \"Manufacturer\") (value \"Best\"))))))";
    let symbols = symbol("R", "R1", "1k", "0 0 0", "") + &symbol("R", "R2", "1k", "10 0 0", own);
    let design = import_design(dir.write("a.kicad_sch", &sheet(&symbols))).unwrap();
    let schematic = &design.project.schematic;
    let of = |reference: &str| {
        let mut symbols = schematic.symbols.values();
        symbols.find(|own| own.reference == reference).unwrap()
    };
    // They share a library symbol, which says nothing of it.
    assert_eq!(of("R1").lib, of("R2").lib);
    assert!(of("R1").fields.is_empty());
    let own = &of("R2").fields;
    let names: Vec<&str> = own.keys().map(String::as_str).collect();
    assert_eq!(names, ["Datasheet", "Manufacturer", "Quantity (field)"]);
    assert_eq!(own["Manufacturer"], "Acme");
    let variation = &of("R2").build.variants["Pro"];
    assert_eq!(variation.fields["Manufacturer"], "Best");
    let folder = dir.0.join("taken");
    save_design(&folder, "taken", &design.project).unwrap();
    let opened = open_project(&folder).unwrap().project;
    assert_eq!(opened.schematic.symbols, schematic.symbols);
}

#[test]
fn takes_over_what_is_not_fitted() {
    let dir = TempDir::new();
    let instance = "(instances (project \"a\" (path \"/00000000-0000-0000-0000-000000000001\" (reference \"R2\") (unit 1) \
                    (variant (name \"Lite\") (dnp yes)) \
                    (variant (name \"Pro\") (dnp no) (field (name \"Value\") (value \"10k\")) \
                    (field (name \"Footprint\") (value \"X\"))))))";
    let text = sheet(
        &(symbol("R", "R1", "1k", "0 0 0", "(dnp yes)")
            + &symbol("R", "R2", "2k", "10 0 0", instance)
            + "(sheet (at 50 50) (size 20 20) (dnp yes) \
               (property \"Sheetname\" \"In\") (property \"Sheetfile\" \"in.kicad_sch\"))"),
    );
    dir.write("in.kicad_sch", &sheet(""));
    dir.write(
        "a.kicad_pro",
        "{\"schematic\": {\"variants\": [{\"name\": \"Pro\", \"description\": \"All\"}]}}",
    );
    let design = import_design(dir.write("a.kicad_sch", &text)).unwrap();
    let schematic = &design.project.schematic;
    let of = |reference: &str| {
        let mut symbols = schematic.symbols.values();
        let symbol = symbols.find(|symbol| symbol.reference == reference);
        symbol.unwrap().build.clone()
    };
    assert!(of("R1").is_left_out);
    let second = of("R2");
    assert!(!second.is_left_out);
    assert!(second.is_left_out_in(Some("Lite")));
    assert!(!second.is_left_out_in(Some("Pro")));
    assert_eq!(second.variants["Pro"].value.as_deref(), Some("10k"));
    let variants = schematic.variants.iter();
    let variants: Vec<_> = variants
        .map(|variant| (variant.name.as_str(), variant.about.as_str()))
        .collect();
    assert_eq!(variants, [("Pro", "All"), ("Lite", "")]);
    assert!(
        schematic
            .blocks
            .values()
            .all(|block| block.build.is_left_out)
    );
    assert!(
        design.notes.iter().any(|note| note.contains("footprint")),
        "{:?}",
        design.notes
    );
}

/// An ID that ends in this number.
fn numbered(number: u32) -> Uuid {
    Uuid::from_u128(number.into())
}

#[test]
fn groups_come_along_with_all_that_is_in_them() {
    let dir = TempDir::new();
    let id = |number| format!("(uuid \"{}\")", numbered(number));
    let group = |name: &str, own: u32, members: &[u32]| {
        let members: Vec<String> = (members.iter())
            .map(|member| format!("\"{}\"", numbered(*member)))
            .collect();
        let members = members.join(" ");
        format!("(group \"{name}\" {} (members {members}))", id(own))
    };
    // The group 21 is in the group 20, and they are in each other in 23 and 24.
    let groups = [
        group("Power", 20, &[1, 21, 99]),
        group("Inner", 21, &[2, 3]),
        group("Gone", 22, &[98]),
        group("Round", 23, &[24]),
        group("Trip", 24, &[23, 4]),
    ];
    let groups = groups.concat();
    let board = format!(
        "(kicad_pcb (version 20240108)
          (segment (start 0 0) (end 5 0) (width 0.2) (layer \"F.Cu\") {})
          (via (at 5 0) (size 0.6) (drill 0.3) (layers \"F.Cu\" \"B.Cu\") {})
          (arc (start 5 0) (mid 8 3) (end 5 6) (width 0.2) (layer \"F.Cu\") {})
          (gr_line (start 0 9) (end 5 9) (layer \"F.SilkS\") (width 0.1) {})
          {groups})",
        id(1),
        id(2),
        id(3),
        id(4),
    );
    let design = import_design(dir.write("a.kicad_pcb", &board)).unwrap();
    let board = &design.project.board;
    // Those in each other are in no other one, so there is no group for them.
    assert_eq!(board.groups.len(), 1);
    let power = &board.groups[&numbered(20)];
    assert_eq!(power.name, "Power");
    // The arc is many tracks.
    assert!(board.tracks.len() > 4);
    let copper: Vec<_> = board.tracks.keys().chain(board.vias.keys()).collect();
    assert_eq!(power.members.iter().collect::<Vec<_>>().len(), copper.len());
    assert!(copper.iter().all(|id| power.members.contains(id)));

    let sheet = format!(
        "(kicad_sch (version 20231120) {} {SYMBOLS}
          (wire (pts (xy 0 0) (xy 10 0)) {})
          (label \"OUT\" (at 10 0 0) {})
          (no_connect (at 30 0) {})
          {})",
        id(40),
        id(1),
        id(2),
        id(3),
        group("Power", 20, &[1, 2]),
    );
    let design = import_design(dir.write("b.kicad_sch", &sheet)).unwrap();
    let schematic = &design.project.schematic;
    assert_eq!(schematic.labels[&numbered(2)].name, "OUT");
    let known = &schematic.groups[&numbered(20)];
    assert_eq!((known.name.as_str(), known.sheet), ("Power", FIRST_SHEET));
    assert_eq!(known.members, [1, 2].map(numbered).into());
}
