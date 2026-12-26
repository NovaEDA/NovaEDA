use std::fs;

use nova_parser::parser::sexpr::FileError;
use nova_parser::parser::sym_parser::{
    Direction, Entry, Link, LinkKind, PinKind, Shape, SymbolLibrary, parse_sym, parse_sym_str,
    save_sym, serialize_sym,
};
use nova_parser::utils::units::Point;
use uuid::Uuid;

const EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../example/files/symbol-lib.nva_sym"
);

fn example() -> SymbolLibrary {
    parse_sym(EXAMPLE).unwrap()
}

/// A library with one group holding `body`.
fn library(body: &str) -> String {
    format!("(symbols \"t\"\n  (format 1)\n  (group \"g\"\n    {body}))\n")
}

fn message(text: &str) -> String {
    match parse_sym_str(text) {
        Err(FileError::Parse(error)) => error.message,
        other => panic!("{text}: {other:?}"),
    }
}

#[test]
fn reads_the_example() {
    let library = example();
    assert_eq!(library.name, "basic");
    let Entry::Group(resistor) = &library.entries[0] else {
        panic!("not a group")
    };
    assert_eq!(resistor.info.name, "Resistor");
    assert_eq!(resistor.info.prefix.as_deref(), Some("R"));
    assert_eq!(resistor.info.tags, ["resistor", "passive"]);
    let Shape::Pin(pin) = &resistor.info.shapes[1] else {
        panic!("not a pin")
    };
    assert_eq!(
        (pin.number.as_str(), pin.kind, pin.toward),
        ("1", PinKind::Passive, Direction::Down)
    );
    assert_eq!(
        pin.at,
        Point {
            x: 0,
            y: -3_810_000
        }
    );
    assert_eq!(pin.length, 1_270_000);

    let Entry::Symbol(r0603) = &resistor.entries[0] else {
        panic!("not a symbol")
    };
    assert_eq!(r0603.footprint.as_deref(), Some("R_0603"));
    assert_eq!(
        r0603.links[2],
        Link {
            kind: LinkKind::Note,
            target: "../docs/resistor-notes.pdf".into(),
            about: Some("One folder up".into()),
        }
    );
    assert_eq!(r0603.order.as_ref().unwrap().code, "EX-R0603-330");
    assert_eq!(r0603.fields[1].value, "0.1W");
    assert!(r0603.shapes.is_empty(), "it uses the shape of its group");
}

#[test]
fn writes_the_example_back_byte_for_byte() {
    let text = fs::read_to_string(EXAMPLE).unwrap();
    assert_eq!(serialize_sym(&example()).unwrap(), text);
}

#[test]
fn reads_nested_groups_and_all_keywords() {
    let text = library(
        "(group \"SMD\"\n      (symbol \"x\"\n        (pin A1 :power-in :name \"VCC\" :at 0mm 0mm :len 0mm :toward left)\n        (pin 2 :open-drain :at 1mm 0mm :len 1mm :toward right)))",
    );
    let library = parse_sym_str(&text).unwrap();
    assert_eq!(serialize_sym(&library).unwrap(), text);
}

#[test]
fn reports_the_line_of_an_absolute_path() {
    let text = library("(symbol \"x\"\n      (link :note \"/Users/me/a.pdf\"))");
    let Err(FileError::Parse(error)) = parse_sym_str(&text) else {
        panic!("accepted")
    };
    assert_eq!(error.line, 5);
    assert!(error.message.contains("absolute"), "{error}");
}

#[test]
fn accepts_web_addresses_and_relative_paths_only() {
    for good in ["http://x.com/a.pdf", "HTTPS://x.com", "a.pdf", "../d/a.pdf"] {
        let text = library(&format!("(link :datasheet \"{good}\")"));
        assert!(parse_sym_str(&text).is_ok(), "{good}");
    }
    for bad in [
        "",
        "C:/a.pdf",
        "\\\\\\\\server\\\\a",
        "d\\\\a.pdf",
        "file:///a",
        "ftp://x",
    ] {
        let text = library(&format!("(link :datasheet \"{bad}\")"));
        assert!(parse_sym_str(&text).is_err(), "{bad}");
    }
}

#[test]
fn rejects_mistakes() {
    let pin = |n: &str| format!("(pin {n} :passive :at 0mm 0mm :len 1mm :toward up)");
    for (body, expected) in [
        ("(blob)".to_string(), "unknown"),
        ("(circle :at 0mm 0mm)".into(), "needs `:radius`"),
        (
            "(symbol \"a\" :colour \"red\")".into(),
            "unexpected `:colour`",
        ),
        ("(symbol \"a\" (symbol \"b\"))".into(), "unknown"),
        ("(symbol \"a\")\n    (group \"a\")".into(), "used twice"),
        ("(symbol \"a/b\")".into(), "name"),
        ("(symbol \"\")".into(), "name"),
        (format!("{}\n    {}", pin("1"), pin("1")), "pin 1"),
        (
            "(field \"a\" \"1\")\n    (field \"a\" \"2\")".into(),
            "twice",
        ),
        ("(tags \"a\")\n    (tags \"b\")".into(), "only once"),
        ("(order :maker \"m\")".into(), "needs `:code`"),
        ("(link \"a.pdf\")".into(), "needs `:datasheet` or `:note`"),
        (
            "(pin 1 :at 0mm 0mm :len 1mm :toward up)".into(),
            "needs one of",
        ),
        (
            pin("1").replace(":passive", ":passive :input"),
            "unexpected `:",
        ),
        (pin("1").replace("up", "north"), "up, down, left, right"),
        (pin("1").replace("1mm", "-1mm"), "negative"),
        (pin("1").replace("0mm 0mm", "0mm"), "takes 2"),
        (pin("1").replace("0mm 0mm", "0 0"), "length"),
        (pin("\"1\""), "without quotes"),
        ("(unit \"\")".into(), "must not be empty"),
        ("(unit \"A\")\n    (unit \"A\")".into(), "given twice"),
        ("(unit \"A\" (tags \"b\"))".into(), "unknown"),
        ("(unit \"A\" :about \"b\")".into(), "unexpected"),
        // A number is there once in the whole part.
        (
            format!("{}\n    (unit \"A\" {})", pin("1"), pin("1")),
            "pin 1",
        ),
    ] {
        let found = message(&library(&body));
        assert!(found.contains(expected), "{body}: {found}");
    }
    assert!(message("(footprint \"a\" (format 1))").contains("expected `(symbols"));
    assert!(message("(symbols \"a\")").contains("(format 1)"));
    // A newer version is reported as such, even with unknown content.
    assert!(matches!(
        parse_sym_str("(symbols \"a\" (format 2) (hologram))"),
        Err(FileError::UnsupportedVersion(v)) if v == "2"
    ));
}

#[test]
fn never_saves_what_cannot_be_read_back() {
    let dir = std::env::temp_dir().join(format!("nova-{}", Uuid::new_v4()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("lib.nva_sym");

    let mut library = example();
    save_sym(&path, &library).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert_eq!(parse_sym(&path).unwrap(), library);

    let Entry::Group(group) = &mut library.entries[0] else {
        panic!("not a group")
    };
    for bad_number in ["1 :input", "", "1)", ":at"] {
        let Shape::Pin(pin) = &mut group.info.shapes[1] else {
            panic!("not a pin")
        };
        pin.number = bad_number.into();
        let copy = SymbolLibrary {
            name: "basic".into(),
            entries: vec![Entry::Group(group.clone())],
        };
        assert!(
            matches!(save_sym(&path, &copy), Err(FileError::Invalid(_))),
            "{bad_number:?}"
        );
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), saved, "file unchanged");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn resolves_the_example() {
    let library = example();

    let r0603 = library.resolve("Resistor/0603").unwrap();
    assert_eq!(r0603.name, "0603");
    assert_eq!(r0603.prefix.as_deref(), Some("R"));
    assert_eq!(r0603.tags, ["resistor", "passive"]);
    assert_eq!(r0603.shapes.len(), 3, "the box and pins of the group");
    assert_eq!(r0603.links.len(), 3);
    assert_eq!(r0603.fields.len(), 2);

    let led = library.resolve("Diode/LED").unwrap();
    assert_eq!(led.prefix.as_deref(), Some("D"));
    assert_eq!(led.tags, ["diode"]);
    assert_eq!(led.shapes.len(), 6, "its own shapes");

    assert_eq!(library, example(), "the library itself is not changed");
}

#[test]
fn inherits_by_the_rules() {
    let text = r#"(symbols "t" (format 1)
      (group "a" :prefix "A" :about "outer" :footprint "F_A"
        (tags "one" "two")
        (link :note "outer.pdf")
        (order :maker "m" :code "c")
        (field "tolerance" "5%")
        (field "power" "0.1W")
        (box :from 0mm 0mm :to 1mm 1mm)
        (group "b" :prefix "B"
          (tags "three" "one")
          (symbol "plain"
            (link :note "own.pdf")
            (link :note "outer.pdf")
            (field "tolerance" "1%")
            (field "color" "red"))
          (symbol "drawn" :footprint "F_OWN"
            (stroke :from 0mm 0mm :to 2mm 0mm)))))"#;
    let library = parse_sym_str(text).unwrap();

    let plain = library.resolve("a/b/plain").unwrap();
    assert_eq!(plain.prefix.as_deref(), Some("B"), "nearest prefix");
    assert_eq!(plain.footprint.as_deref(), Some("F_A"));
    assert_eq!(plain.about, None, "a description is not inherited");
    assert_eq!(plain.order, None, "an order code is not inherited");
    assert_eq!(plain.tags, ["one", "two", "three"]);
    let targets: Vec<_> = plain.links.iter().map(|l| l.target.as_str()).collect();
    assert_eq!(targets, ["own.pdf", "outer.pdf"]);
    let fields: Vec<_> = plain
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f.value.as_str()))
        .collect();
    assert_eq!(
        fields,
        [("tolerance", "1%"), ("power", "0.1W"), ("color", "red")]
    );
    assert!(
        matches!(plain.shapes[..], [Shape::Box { .. }]),
        "from the nearest group that has shapes"
    );

    let drawn = library.resolve("a/b/drawn").unwrap();
    assert_eq!(drawn.footprint.as_deref(), Some("F_OWN"));
    assert!(matches!(drawn.shapes[..], [Shape::Stroke { .. }]));
}

#[test]
fn resolves_only_symbol_paths() {
    let library = example();
    for path in [
        "",
        "0603",
        "Resistor",
        "Resistor/",
        "Resistor/9999",
        "Resistor/0603/x",
        "/Resistor/0603",
        "Resistor//0603",
        "basic/Resistor/0603",
    ] {
        assert_eq!(library.resolve(path), None, "{path:?}");
    }
}

#[test]
fn resolves_every_symbol_in_file_order() {
    let library = example();
    let all = library.resolve_all();
    let paths: Vec<_> = all.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "Resistor/0603",
            "Resistor/0402",
            "Capacitor/0603",
            "Capacitor/0402",
            "Diode/LED"
        ]
    );
    for (path, symbol) in &all {
        assert_eq!(library.resolve(path).as_ref(), Some(symbol), "{path}");
    }
}

#[test]
fn reads_and_writes_every_figure() {
    let text = r#"(symbols "test"
  (format 1)
  (symbol "drawn"
    (box :from 0mm 0mm :to 1mm 1mm)
    (stroke :from 0mm 0mm :to 1mm 1mm)
    (arc :from 1mm 0mm :over 0mm 1mm :to -1mm 0mm)
    (circle :at 0mm 0mm :radius 1mm)
    (circle :at 0mm 0mm :radius 0.2mm :filled)
    (polygon :points 0mm 0mm 1mm 0mm 0mm 1mm :filled)
    (text "+" :at 1mm 2mm :size 1.27mm)
    (text "IN" :at 1mm 2mm :size 1.27mm :turn 90deg :align right)))
"#;
    let library = parse_sym_str(text).unwrap();
    assert_eq!(serialize_sym(&library).unwrap(), text);
    let symbol = library.resolve("drawn").unwrap();
    let is_filled = |index: usize| match &symbol.shapes[index] {
        Shape::Circle { filled, .. } | Shape::Polygon { filled, .. } => *filled,
        other => panic!("{other:?}"),
    };
    assert_eq!([3, 4, 5].map(is_filled), [false, true, true]);
    let mistake = text.replace(":radius 1mm", ":radius 0mm");
    assert!(message(&mistake).contains("more than zero"));
}

#[test]
fn a_symbol_takes_over_what_its_group_is_in_a_simulation() {
    let body = "(spice :pins \"2\" \"1\")\n    \
                (symbol \"4148\"\n      (spice :model \"1N4148\"))\n    \
                (symbol \"Array\"\n      (spice :model \"Four\" :pins \"1\" \"2\" \"3\"))";
    let text = library(body);
    let read = parse_sym_str(&text).unwrap();
    assert_eq!(serialize_sym(&read).unwrap(), text);
    let spice = |path: &str| read.resolve(path).unwrap().spice.to_string();
    assert_eq!(spice("g/4148"), "model 1N4148, pins 2 1");
    assert_eq!(spice("g/Array"), "model Four, pins 1 2 3");
    let twice = library("(spice :as none)\n    (spice :as none)");
    assert!(message(&twice).contains("only once"), "{}", message(&twice));
}

#[test]
fn a_part_can_be_drawn_in_units() {
    let pin = |n: &str| format!("(pin {n} :input :at 0mm 0mm :len 1mm :toward up)");
    let gate = |name: &str, n: &str| format!("(unit \"{name}\"\n        {})", pin(n));
    let text = library(&format!(
        "(group \"Gates\"\n    (stroke :from 0mm 0mm :to 1mm 0mm)\n    {}\n    {}\n    (symbol \"00\"))",
        gate("A", "1"),
        gate("B", "2"),
    ));
    let read = parse_sym_str(&text).unwrap();
    let (_, gates) = read.resolve_all().remove(0);
    let units: Vec<_> = (gates.units.iter())
        .map(|unit| (unit.name.as_str(), unit.shapes.len()))
        .collect();
    assert_eq!(units, [("A", 1), ("B", 1)]);
    assert_eq!(gates.shapes.len(), 1);
    let written = serialize_sym(&read).unwrap();
    assert_eq!(parse_sym_str(&written).unwrap(), read);
    assert!(written.contains("(unit \"A\""), "{written}");
}
