use nova_core::{Align, Point, Text};
use nova_parser::import::kicad::import_kicad_sym_str;
use nova_parser::parser::sym_parser::{
    Direction, Entry, LinkKind, Pin, PinKind, Shape, SymbolInfo, serialize_sym,
};

/// Written as KiCad 8 writes its libraries.
const LIBRARY: &str = r##"(kicad_symbol_lib
	(version 20231120)
	(generator "kicad_symbol_editor")
	(symbol "R"
		(pin_numbers hide)
		(pin_names (offset 0))
		(in_bom yes)
		(property "Reference" "R" (at 2.032 0 90) (effects (font (size 1.27 1.27))))
		(property "Value" "R" (at 0 0 90))
		(property "Footprint" "Resistor_SMD:R_0603" (at 0 0 0))
		(property "Datasheet" "https://example.com/r.pdf" (at 0 0 0))
		(property "Description" "Resistor" (at 0 0 0))
		(property "ki_keywords" "res resistor res" (at 0 0 0))
		(property "ki_fp_filters" "R_*" (at 0 0 0))
		(property "Tolerance" "1%" (at 0 0 0))
		(symbol "R_0_1"
			(rectangle (start -1.016 -2.54) (end 1.016 2.54)
				(stroke (width 0.254) (type default)) (fill (type none))))
		(symbol "R_1_1"
			(pin passive line (at 0 3.81 270) (length 1.27)
				(name "~" (effects (font (size 1.27 1.27))))
				(number "1" (effects (font (size 1.27 1.27)))))
			(pin passive line (at 0 -3.81 90) (length 1.27)
				(name "~") (number "2"))))
	(symbol "R/Small"
		(extends "R")
		(property "Description" "Small resistor" (at 0 0 0)))
	(symbol "Dual"
		(property "Reference" "U" (at 0 0 0))
		(property "Datasheet" "~" (at 0 0 0))
		(symbol "Dual_0_1"
			(polyline (pts (xy -2.54 2.54) (xy 2.54 0) (xy -2.54 -2.54) (xy -2.54 2.54)) (fill (type outline))))
		(symbol "Dual_1_1"
			(pin input line (at -5.08 0 0) (length 2.54) (name "~{RESET}") (number "1"))
			(pin open_collector line (at 5.08 0 180) (length 2.54) (name "OUT") (number "2")))
		(symbol "Dual_1_2"
			(pin input line (at 0 0 0) (length 2.54) (name "other") (number "9")))
		(symbol "Dual_2_1"
			(pin input line (at -5.08 0 0) (length 2.54) (name "IN") (number "3"))
			(pin no_connect line (at 5.08 0 180) (length 2.54) (name "NC") (number "4")))
		(symbol "Dual_3_1"
			(pin power_in line (at 0 5.08 270) (length 2.54) (hide yes) (name "VCC") (number "8"))))
	(symbol "Curves"
		(property "Reference" "X" (at 0 0 0))
		(symbol "Curves_1_1"
			(circle (center 0 0) (radius 2.54))
			(arc (start -2.54 0) (mid 0 2.54) (end 2.54 0))
			(bezier (pts (xy 0 0) (xy 1 1) (xy 2 1) (xy 3 0)))
			(circle (center 1 0) (radius 0.5) (fill (type outline)))
			(polyline (pts (xy 0 0) (xy 1 1) (xy 2 0)))
			(text "hello" (at 1 2 900) (effects (font (size 1.27 1.27)) (justify right)))
			(pin passive line (at 0 0 0) (length 0) (name "A") (number "1"))))
	(symbol "VCC"
		(power)
		(property "Reference" "#PWR" (at 0 0 0))
		(symbol "VCC_1_1"
			(pin power_in line (at 0 0 90) (length 0) (name "VCC") (number "1")))))
"##;

const MM: i64 = 1_000_000;

fn symbol<'a>(entries: &'a [Entry], name: &str) -> &'a SymbolInfo {
    entries
        .iter()
        .find_map(|entry| match entry {
            Entry::Symbol(symbol) if symbol.name == name => Some(symbol),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no symbol {name}"))
}

fn pins(symbol: &SymbolInfo) -> Vec<&Pin> {
    (symbol.shapes.iter())
        .filter_map(|shape| match shape {
            Shape::Pin(pin) => Some(pin),
            _ => None,
        })
        .collect()
}

#[test]
fn takes_over_the_drawing_and_properties() {
    let imported = import_kicad_sym_str(LIBRARY, "kicad").unwrap();
    assert_eq!(imported.library.name, "kicad");
    let resistor = symbol(&imported.library.entries, "R");
    assert_eq!(resistor.prefix.as_deref(), Some("R"));
    assert_eq!(resistor.about.as_deref(), Some("Resistor"));
    assert_eq!(resistor.tags, ["res", "resistor"]);
    // Nova has no footprint of that name yet, so it is only kept as a note.
    assert_eq!(resistor.footprint, None);
    let fields: Vec<_> = (resistor.fields.iter())
        .map(|field| (field.name.as_str(), field.value.as_str()))
        .collect();
    assert_eq!(
        fields,
        [
            ("kicad-footprint", "Resistor_SMD:R_0603"),
            ("Tolerance", "1%")
        ]
    );
    assert_eq!(resistor.links[0].kind, LinkKind::Datasheet);
    assert_eq!(resistor.links[0].target, "https://example.com/r.pdf");

    // `y` grows upward in KiCad and downward in Nova.
    let Shape::Box { from, to } = resistor.shapes[0] else {
        panic!("{:?}", resistor.shapes[0]);
    };
    assert_eq!((from.y, to.y), (2_540_000, -2_540_000));
    let first = pins(resistor)[0];
    assert_eq!((first.at.y, first.toward), (-3_810_000, Direction::Down));
    assert_eq!(first.name, None);
    assert_eq!(first.length, 1_270_000);
}

#[test]
fn a_derived_symbol_has_the_drawing_of_its_parent() {
    let imported = import_kicad_sym_str(LIBRARY, "kicad").unwrap();
    let parent = symbol(&imported.library.entries, "R");
    let small = symbol(&imported.library.entries, "R_Small");
    assert_eq!(small.shapes, parent.shapes);
    assert_eq!(small.about.as_deref(), Some("Small resistor"));
    assert_eq!(small.prefix.as_deref(), Some("R"));
}

#[test]
fn the_units_of_a_part_are_units() {
    let imported = import_kicad_sym_str(LIBRARY, "kicad").unwrap();
    let dual = symbol(&imported.library.entries, "Dual");
    let found: Vec<_> = dual.pins().collect();
    let numbers: Vec<_> = (dual.pins_by_unit())
        .map(|(unit, pin)| (unit.unwrap(), pin.number.as_str()))
        .collect();
    // The other drawing style of unit 1 is left out.
    assert_eq!(
        numbers,
        [("A", "1"), ("A", "2"), ("B", "3"), ("B", "4"), ("C", "8")]
    );
    assert_eq!(found[0].name.as_deref(), Some("/RESET"));
    let kinds: Vec<_> = found.iter().map(|pin| pin.kind).collect();
    assert_eq!(
        kinds,
        [
            PinKind::Input,
            PinKind::OpenDrain,
            PinKind::Input,
            PinKind::Unconnected,
            PinKind::PowerIn
        ]
    );
    // Each is drawn around its own origin.
    assert_eq!(found[2].at, found[0].at);
    // The shared drawing is there once.
    assert!(matches!(
        dual.shapes[..],
        [Shape::Polygon { filled: true, .. }]
    ));
    assert!(dual.links.is_empty());
}

#[test]
fn a_pin_of_several_units_is_in_the_first_one() {
    let pin =
        |number: &str| format!("(pin input line (at 0 0 0) (length 1) (number \"{number}\"))");
    let units = [
        format!("(symbol \"X_0_1\" {})", pin("7")),
        format!("(symbol \"X_1_1\" (unit_name \"IO\") {})", pin("1")),
        format!(
            "(symbol \"X_2_1\" (unit_name \"IO\") {}{})",
            pin("1"),
            pin("2")
        ),
        format!("(symbol \"X_4_1\" {})", pin("4")),
    ];
    let text = format!("(kicad_symbol_lib (symbol \"X\" {}))", units.concat());
    let imported = import_kicad_sym_str(&text, "kicad").unwrap();
    let info = symbol(&imported.library.entries, "X");
    let pins = info.pins_by_unit();
    let pins: Vec<_> = pins
        .map(|(unit, pin)| (unit.unwrap(), pin.number.as_str()))
        .collect();
    assert_eq!(pins, [("IO", "7"), ("IO", "1"), ("IO_2", "2"), ("D", "4")]);
}

#[test]
fn takes_over_curves_and_texts() {
    let imported = import_kicad_sym_str(LIBRARY, "kicad").unwrap();
    let curves = symbol(&imported.library.entries, "Curves");
    let at = |x: i64, y: i64| Point { x, y };
    let radius = 254 * MM / 100;
    let (strokes, others): (Vec<_>, Vec<_>) =
        (curves.shapes.iter()).partition(|shape| matches!(shape, Shape::Stroke { .. }));
    // Only the curve with control points is in straight pieces.
    assert_eq!(strokes.len(), 8 + 2);
    let circle = |at, radius, filled| Shape::Circle { at, radius, filled };
    let text = Text {
        text: "hello".into(),
        at: at(MM, -2 * MM),
        align: Align::Right,
        size: 127 * MM / 100,
        turn: 90_000,
    };
    let expected = [
        circle(at(0, 0), radius, false),
        // Its middle point is above the center.
        Shape::Arc {
            from: at(-radius, 0),
            over: at(0, -radius),
            to: at(radius, 0),
        },
        circle(at(MM, 0), MM / 2, true),
        Shape::Text(text),
    ];
    assert!(others.iter().copied().take(4).eq(&expected), "{others:?}");
}

#[test]
fn leaves_power_symbols_to_labels_and_writes_a_valid_library() {
    let imported = import_kicad_sym_str(LIBRARY, "kicad").unwrap();
    assert_eq!(imported.skipped, ["VCC"]);
    assert_eq!(imported.library.entries.len(), 4);
    serialize_sym(&imported.library).unwrap();
}

#[test]
fn refuses_what_is_not_a_kicad_library() {
    for text in [
        "(symbols \"a\" (format 1))",
        "(kicad_symbol_lib (symbol \"A\" (extends \"B\")))",
        "(kicad_symbol_lib (symbol \"A\" (symbol \"A_1_1\" (rectangle (start x 0) (end 0 0)))))",
    ] {
        assert!(import_kicad_sym_str(text, "a").is_err(), "{text}");
    }
    assert!(import_kicad_sym_str("(kicad_symbol_lib)", "a/b").is_err());
}

#[test]
fn pins_written_as_one_have_a_limit() {
    let library = |number: &str| {
        let text = format!(
            "(kicad_symbol_lib (symbol \"A\" (property \"Reference\" \"U\") (symbol \"A_1_1\" \
             (pin passive line (at 0 0 0) (length 1) (name \"N\") (number \"{number}\")))))"
        );
        let library = import_kicad_sym_str(&text, "test").unwrap().library;
        let Entry::Symbol(symbol) = &library.entries[0] else {
            panic!("not a symbol");
        };
        symbol.shapes.len()
    };
    assert_eq!(library("[1-3,A7-A8,9]"), 6);
    // No part has so many, whether in one range or in several.
    assert_eq!(library("[1-20000]"), 1);
    assert_eq!(library("[1-9000,10001-19000,20001-29000]"), 1);
    let long = "A".repeat(5000);
    assert_eq!(library(&format!("[{long}1-{long}9999]")), 1);

    let pin = "(pin passive line (at 0 0 0) (length 1) (name \"N\") (number \"[1-9999]\"))";
    let text = format!(
        "(kicad_symbol_lib (symbol \"A\" (property \"Reference\" \"U\") (symbol \"A_1_1\" {})))",
        pin.repeat(200)
    );
    let message = import_kicad_sym_str(&text, "test").unwrap_err().to_string();
    assert!(message.contains("too large"), "{message}");
}
