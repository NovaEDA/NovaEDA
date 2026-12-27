use std::fs;

use nova_core::{Plain, Role, Spice};
use nova_parser::parser::sch_parser::{
    Schematic, parse_sch, parse_sch_str, save_sch, serialize_sch,
};
use nova_parser::parser::sexpr::FileError;
use nova_parser::utils::units::Point;
use uuid::Uuid;

const EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../example/files/demo-sch.nva_sch"
);
const ID1: &str = "11111111-1111-4111-8111-111111111111";
const ID2: &str = "22222222-2222-4222-8222-222222222222";
const ID3: &str = "33333333-3333-4333-8333-333333333333";

fn id(text: &str) -> Uuid {
    text.parse().unwrap()
}

fn symbol(id: &str) -> String {
    format!("(symbol \"{id}\" :ref \"R1\" :value \"1k\" :at 0mm 0mm :turn 90deg)")
}

/// The unit `B` of the symbol [`ID3`].
fn unit(id: &str) -> String {
    format!("(unit \"{id}\" :symbol \"{ID3}\" :unit \"B\" :at 5mm 0mm :turn 0deg)")
}

fn wire(id: &str) -> String {
    format!("(wire \"{id}\" :from 0mm 0mm :to 1mm 0mm)")
}

fn schematic(body: &str) -> String {
    format!("(schematic\n  (format 1)\n  {body})\n")
}

#[test]
fn reads_the_example() {
    let schematic = parse_sch(EXAMPLE).unwrap();
    assert_eq!((schematic.symbols.len(), schematic.wires.len()), (2, 1));
    let r1 = &schematic.symbols[&id(ID1)];
    assert_eq!(r1.lib.as_deref(), Some("R_0603/Resistor/0603"));
    assert_eq!((r1.reference.as_str(), r1.value.as_str()), ("R1", "330"));
    assert_eq!(
        r1.at,
        Point {
            x: 25_400_000,
            y: 25_400_000
        }
    );
    assert_eq!(r1.turn, 0);
    let wire = schematic.wires.values().next().unwrap();
    assert_eq!(wire.to.y, 36_830_000);
}

#[test]
fn writes_the_example_back_byte_for_byte() {
    let text = fs::read_to_string(EXAMPLE).unwrap();
    assert_eq!(serialize_sch(&parse_sch_str(&text).unwrap()).unwrap(), text);
}

#[test]
fn writes_an_empty_schematic_like_a_new_project() {
    let text = serialize_sch(&Schematic::default()).unwrap();
    assert_eq!(text, "(schematic\n  (format 1))\n");
}

#[test]
fn saves_each_kind_in_id_order() {
    let text = schematic(&format!(
        "{} {} {}",
        wire(ID1),
        symbol(ID2),
        symbol(ID1).replace(ID1, "00000000-0000-4000-8000-000000000000")
    ));
    let saved = serialize_sch(&parse_sch_str(&text).unwrap()).unwrap();
    let positions: Vec<_> = ["00000000", "22222222", "11111111"]
        .iter()
        .map(|start| saved.find(start).unwrap())
        .collect();
    assert!(positions.is_sorted(), "symbols first, then wires: {saved}");
}

#[test]
fn rejects_mistakes() {
    for (body, expected) in [
        (format!("{} {}", symbol(ID1), symbol(ID1)), "used twice"),
        (format!("{} {}", symbol(ID1), wire(ID1)), "used twice"),
        (symbol("R1"), "UUID"),
        (symbol(ID1).replace(":ref \"R1\"", ""), "needs `:ref`"),
        (symbol(ID1).replace("90deg", "360deg"), "angle"),
        (symbol(ID1).replace("\"1k\"", "1k"), "quotes"),
        (wire(ID1).replace(":to", ":too"), "needs `:to`"),
        (unit(ID1).replace(":unit \"B\"", ""), "needs `:unit`"),
        (unit(ID1).replace("\"B\"", "\"\""), "must not be empty"),
        (unit(ID1).replace(ID3, "U1"), "UUID"),
        (
            unit(ID1).replace("0deg", "0deg :fit no"),
            "unexpected `:fit`",
        ),
        (
            symbol(ID1).replace(":ref", ":unit \"\" :ref"),
            "must not be empty",
        ),
        (
            wire(ID1).replace("1mm 0mm", "1mm 0mm :width 1mm"),
            "unexpected `:width`",
        ),
        ("(coil \"a\")".into(), "unknown"),
    ] {
        match parse_sch_str(&schematic(&body)) {
            Err(FileError::Parse(error)) => {
                assert_eq!(error.line, 3, "{body}: {error}");
                assert!(error.message.contains(expected), "{body}: {error}");
            }
            other => panic!("{body}: {other:?}"),
        }
    }
    assert!(parse_sch_str("(board (format 1))").is_err());
    assert!(matches!(
        parse_sch_str("(schematic (format 9))"),
        Err(FileError::UnsupportedVersion(_))
    ));
}

#[test]
fn saves_and_reloads() {
    let path = std::env::temp_dir().join(format!("nova-{}.nva_sch", Uuid::new_v4()));
    let schematic = parse_sch(EXAMPLE).unwrap();
    save_sch(&path, &schematic).unwrap();
    assert_eq!(parse_sch(&path).unwrap(), schematic);
    fs::remove_file(path).unwrap();
}

const DRAWINGS: &str = concat!(
    r#"(drawing "11111111-1111-4111-8111-111111111111" :from 0mm 0mm :to 5mm 0mm)"#,
    "\n  ",
    r#"(drawing "22222222-2222-4222-8222-222222222222" :circle :at 5mm 5mm :radius 2mm :filled :width 0.3mm)"#,
    "\n  ",
    r#"(drawing "33333333-3333-4333-8333-333333333333" :text "Input stage" :at 5mm 5mm :size 2mm :align left)"#,
);

#[test]
fn texts_and_figures_come_back_as_they_were() {
    let text = schematic(DRAWINGS);
    let read = parse_sch_str(&text).unwrap();
    let widths: Vec<i64> = read.sketches.values().map(|it| it.ink.width).collect();
    // One without a width is as wide as the other lines.
    assert_eq!(widths, [0, 300_000, 0]);
    assert_eq!(serialize_sch(&read).unwrap(), text);
}

#[test]
fn a_drawing_cannot_be_nothing() {
    for (wrong, says) in [
        (r#":from 0mm 0mm :to 5mm 0mm :width 0mm"#, "more than"),
        (r#":circle :at 0mm 0mm :radius 0mm"#, "more than"),
        (r#":text "A" :at 0mm 0mm"#, ":size"),
        (r#":from 0mm 0mm"#, ":to"),
        (r#":from 0mm 0mm :to 1mm 0mm :side top"#, ":side"),
    ] {
        let text = schematic(&format!("(drawing \"{ID1}\" {wrong})"));
        let error = parse_sch_str(&text).unwrap_err().to_string();
        assert!(error.contains(says), "{wrong}: {error}");
    }
}

#[test]
fn says_what_is_built_in_variants() {
    let text = format!(
        "(schematic\n  (format 1)\n  \
         (symbol \"{ID1}\" :ref \"R1\" :value \"1k\" :at 0mm 0mm :turn 90deg :fit no\n    \
         (variant \"Lite\" :fit yes)\n    \
         (variant \"Pro\" :value \"10k\" :lib \"basic/R\"))\n  \
         (block \"{ID2}\" :sheet \"a.nva_sch\" :at 0mm 0mm :size 5mm 5mm\n    \
         (variant \"Lite\" :fit no)))\n"
    );
    let schematic = parse_sch_str(&text).unwrap();
    let built = &schematic.symbols[&id(ID1)].build;
    assert!(built.is_left_out);
    assert_eq!(built.variants["Lite"].is_fitted, Some(true));
    assert_eq!(built.variants["Pro"].value.as_deref(), Some("10k"));
    assert_eq!(built.variants["Pro"].lib.as_deref(), Some("basic/R"));
    let block = &schematic.blocks[&id(ID2)].build;
    assert!(!block.is_left_out);
    assert!(block.is_left_out_in(Some("Lite")));
    assert_eq!(serialize_sch(&schematic).unwrap(), text);

    for (old, new, expected) in [
        (":fit yes", ":fit maybe", "`yes` or `no`"),
        (":fit no\n", ":fit yes\n", "only ever `no`"),
        (" :fit yes", "", "nothing is different in the variant"),
        ("\"Lite\" :fit yes", "\"Pro\" :fit yes", "is there twice"),
        ("\"Lite\" :fit yes", "\"\" :fit yes", "must not be empty"),
        (
            "(variant \"Lite\" :fit no)",
            "(variant \"Lite\" :value \"1\")",
            "unexpected",
        ),
    ] {
        assert!(text.contains(old), "{old}");
        let error = parse_sch_str(&text.replace(old, new))
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{new}: {error}");
    }
}

#[test]
fn says_what_is_known_about_parts() {
    let text = format!(
        "(schematic\n  (format 1)\n  \
         (symbol \"{ID1}\" :ref \"R1\" :value \"1k\" :at 0mm 0mm :turn 0deg\n    \
         (field \"Manufacturer\" \"Acme \\\"A\\\"\")\n    \
         (field \"Tolerance\" \"\")\n    \
         (variant \"Pro\" :value \"10k\" (field \"Part number\" \"A10\"))))\n"
    );
    let schematic = parse_sch_str(&text).unwrap();
    let symbol = &schematic.symbols[&id(ID1)];
    assert_eq!(symbol.fields["Manufacturer"], "Acme \"A\"");
    assert_eq!(symbol.fields["Tolerance"], "");
    assert_eq!(symbol.build.variants["Pro"].fields["Part number"], "A10");
    let written = serialize_sch(&schematic).unwrap();
    assert_eq!(parse_sch_str(&written).unwrap(), schematic);
    let on_one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(on_one_line(&written), on_one_line(&text));

    for (old, new, expected) in [
        ("\"Tolerance\"", "\"Manufacturer\"", "is there twice"),
        ("\"Tolerance\"", "\"Value\"", "cannot be called \"Value\""),
        ("\"Tolerance\"", "\" \"", "cannot be called"),
        ("\"Part number\" \"A10\"", "\"Part number\"", "the text"),
        ("\"A10\"", "\"A10\" \"B\"", "unexpected value"),
        ("(field \"Part", "(note \"Part", "unknown entry `note`"),
    ] {
        assert!(text.contains(old), "{old}");
        let error = parse_sch_str(&text.replace(old, new))
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{new}: {error}");
    }
}

#[test]
fn says_which_pins_have_changed_places() {
    let text = format!(
        "(schematic\n  (format 1)\n  \
         (symbol \"{ID1}\" :ref \"U1\" :value \"\" :at 0mm 0mm :turn 0deg\n    \
         (swap \"1\" \"2\")\n    \
         (swap \"3\" \"10\" \"4\")))\n"
    );
    let schematic = parse_sch_str(&text).unwrap();
    let swaps = &schematic.symbols[&id(ID1)].swaps;
    assert_eq!(
        ["1", "2", "3", "10", "4", "5"].map(|place| swaps.at(place)),
        ["2", "1", "10", "4", "3", "5"]
    );
    assert_eq!(serialize_sch(&schematic).unwrap(), text);

    for wrong in [
        "(swap)",
        "(swap \"1\")",
        "(swap \"3\" \"3\")",
        "(swap \"5\" \"4\")",
    ] {
        let text = text.replace("(swap \"1\" \"2\")", wrong);
        let error = parse_sch_str(&text).unwrap_err().to_string();
        assert!(error.contains("two pins or more"), "{wrong}: {error}");
    }
    let odd = text.replace("\"1\" \"2\"", "\"1\" 2");
    assert!(parse_sch_str(&odd).is_err());
}

#[test]
fn says_what_symbols_are_in_a_simulation() {
    let part = |id: &str, rest: &str| {
        format!("(symbol \"{id}\" :ref \"D1\" :value \"x\" :at 0mm 0mm :turn 0deg\n    {rest})")
    };
    let text = format!(
        "(schematic\n  (format 1)\n  {}\n  {}\n  {})\n",
        part(
            ID1,
            "(spice :model \"1N4148\" :value \"area=2\" :pins \"2\" \"1\")\n    \
             (variant \"Lite\" :fit no)"
        ),
        part(ID2, "(spice :as none)"),
        part(ID3, "(spice :as resistor :value \"10k\")"),
    );
    let read = parse_sch_str(&text).unwrap();
    let spice = |of: &str| read.symbols[&id(of)].spice.clone();
    let expected = Spice {
        role: Role::Model("1N4148".into()),
        value: Some("area=2".into()),
        pins: vec!["2".into(), "1".into()],
    };
    assert_eq!(spice(ID1), expected);
    assert_eq!(
        spice(ID1).to_string(),
        "model 1N4148, value area=2, pins 2 1"
    );
    assert_eq!(spice(ID2).role, Role::Nothing);
    assert_eq!(spice(ID3).role, Role::Plain(Plain::Resistor));
    assert_eq!(read.symbols[&id(ID1)].build.variants.len(), 1);
    assert_eq!(serialize_sch(&read).unwrap(), text);

    for (wrong, says) in [
        ("(spice)", "says nothing"),
        ("(spice :as lamp)", "is one of resistor"),
        ("(spice :as none :model \"x\")", "do not go together"),
        ("(spice :model \"\")", "must not be empty"),
        ("(spice :pins)", "needs the numbers"),
        ("(spice :pins \"\")", "must not be empty"),
        ("(spice :as none) (spice :as none)", "only once"),
        ("(spice :as none :lamp 1)", ":lamp"),
    ] {
        let text = schematic(&part(ID1, wrong));
        let error = parse_sch_str(&text).unwrap_err().to_string();
        assert!(error.contains(says), "{wrong}: {error}");
    }
}

#[test]
fn units_of_a_part_come_back_as_they_were() {
    let flipped = unit(ID2).replace("0deg", "270deg :flip yes");
    let symbol = symbol(ID3).replace(":ref", ":unit \"A\" :ref");
    let text = format!(
        "(schematic\n  (format 1)\n  {symbol}\n  {}\n  {flipped})\n",
        unit(ID1)
    );
    let read = parse_sch_str(&text).unwrap();
    assert_eq!(read.symbols[&id(ID3)].unit.as_deref(), Some("A"));
    let [first, second] = [ID1, ID2].map(|number| &read.units[&id(number)]);
    assert_eq!((first.symbol, first.unit.as_str()), (id(ID3), "B"));
    assert_eq!((first.at.x, first.turn, first.flip), (5_000_000, 0, false));
    assert_eq!((second.turn, second.flip), (270_000, true));
    assert_eq!(serialize_sch(&read).unwrap(), text);
}

#[test]
fn groups_are_read_and_written() {
    let group = format!("(group \"{ID2}\" \"Power \\\"5 V\\\"\" :of \"{ID1}\" \"{ID3}\")");
    let empty = format!("(group \"{ID3}\" \"\")");
    let text = schematic(&format!("{}\n  {group}\n  {empty}", wire(ID1)));
    let read = parse_sch_str(&text).unwrap();
    let known = &read.groups[&id(ID2)];
    assert_eq!(known.name, "Power \"5 V\"");
    assert_eq!(known.members, [id(ID1), id(ID3)].into());
    assert!(read.groups[&id(ID3)].members.is_empty());
    assert_eq!(serialize_sch(&read).unwrap(), text);

    let wrong = schematic(&format!("(group \"{ID2}\" :of \"{ID1}\")"));
    assert!(parse_sch_str(&wrong).is_err());
}
