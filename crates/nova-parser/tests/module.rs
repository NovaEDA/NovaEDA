use std::fs;

use nova_parser::parser::mod_parser::{
    ModError, ModuleLibrary, parse_mod, parse_mod_str, save_mod, serialize_mod,
};
use nova_parser::parser::sch_parser::parse_sch;
use nova_parser::parser::sym_parser::Entry;
use uuid::Uuid;

const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../example/files");

fn example_text() -> String {
    fs::read_to_string(format!("{EXAMPLES}/chips.nva_mod")).unwrap()
}

fn example() -> ModuleLibrary {
    parse_mod(format!("{EXAMPLES}/chips.nva_mod")).unwrap()
}

fn problems(text: &str) -> Vec<String> {
    match parse_mod_str(text) {
        Err(ModError::Modules(problems)) => problems,
        other => panic!("{other:?}"),
    }
}

#[test]
fn reads_the_example() {
    let library = example();
    assert_eq!(library.modules.len(), 1);
    let module = &library.modules[0];
    assert_eq!(module.name, "R_0603");
    assert_eq!(module.symbols.name, "basic");
    assert_eq!(module.footprint.name, "R_0603");
    assert_eq!(module.footprint.lands.len(), 2);
}

#[test]
fn writes_the_example_back_byte_for_byte() {
    let text = example_text();
    assert_eq!(serialize_mod(&parse_mod_str(&text).unwrap()).unwrap(), text);
}

#[test]
fn writes_an_empty_library() {
    let text = serialize_mod(&ModuleLibrary::default()).unwrap();
    assert_eq!(
        text,
        "{\n  \"format_version\": \"1.0.0\",\n  \"modules\": []\n}\n"
    );
    assert!(parse_mod_str(&text).unwrap().modules.is_empty());
}

#[test]
fn finds_the_symbols_a_schematic_names() {
    let library = example();
    let schematic = parse_sch(format!("{EXAMPLES}/demo-sch.nva_sch")).unwrap();
    assert!(!schematic.symbols.is_empty());
    for symbol in schematic.symbols.values() {
        let (module, info) = library.resolve(symbol.lib.as_deref().unwrap()).unwrap();
        assert_eq!(module.name, "R_0603");
        assert_eq!(info.name, "0603");
        // Taken over from the group.
        assert_eq!(info.prefix.as_deref(), Some("R"));
    }
}

#[test]
fn finds_nothing_for_other_names() {
    let library = example();
    for name in [
        "",
        "R_0603",
        "R_0603/",
        "R_0603/Resistor",
        "R_0603/Resistor/0402",
        "R_0402/Resistor/0603",
        "Resistor/0603",
    ] {
        assert!(library.resolve(name).is_none(), "{name}");
    }
}

#[test]
fn reports_every_broken_module() {
    let mut value: serde_json::Value = serde_json::from_str(&example_text()).unwrap();
    let mut second = value["modules"][0].clone();
    second["name"] = "other".into();
    value["modules"].as_array_mut().unwrap().push(second);
    value["modules"][0]["fp"][3] = "(land".into();

    let found = problems(&value.to_string());
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(
        found[0].starts_with("module \"R_0603\": `fp`: line"),
        "{found:?}"
    );
    assert!(found[1].contains("is named \"R_0603\""), "{found:?}");
    assert!(found[2].contains("Resistor/0603"), "{found:?}");
}

#[test]
fn rejects_names_a_reference_cannot_hold() {
    for name in ["", "a/b"] {
        let found = problems(&example_text().replace("R_0603", name));
        assert!(
            found.iter().any(|p| p.contains("empty or contain `/`")),
            "{name:?}: {found:?}"
        );
    }
}

#[test]
fn tells_the_kinds_of_errors_apart() {
    let broken = parse_mod_str("{\n  \"modules\": [");
    assert!(
        matches!(&broken, Err(ModError::Parse(e)) if e.line == 2),
        "{broken:?}"
    );

    let newer = example_text().replace("\"1.0.0\"", "\"2.0.0\"");
    // A newer format may add fields; its version explains more than they do.
    let changed = newer.replace("\"modules\"", "\"extra\": 1,\n  \"modules\"");
    for text in [newer, changed] {
        let result = parse_mod_str(&text);
        assert!(
            matches!(&result, Err(ModError::UnsupportedVersion(v)) if v == "2.0.0"),
            "{result:?}"
        );
    }
    let missing = parse_mod(format!("{EXAMPLES}/nothing.nva_mod"));
    assert!(matches!(missing, Err(ModError::Io(_))), "{missing:?}");
}

#[test]
fn saves_only_what_can_be_read_back() {
    let path = std::env::temp_dir().join(format!("nova-{}.nva_mod", Uuid::new_v4()));
    let mut library = example();
    save_mod(&path, &library).unwrap();
    assert_eq!(parse_mod(&path).unwrap(), library);

    library.modules[0].footprint.name = "R_0402".into();
    let result = save_mod(&path, &library);
    assert!(matches!(result, Err(ModError::Invalid(_))), "{result:?}");
    assert_eq!(fs::read_to_string(&path).unwrap(), example_text());
    fs::remove_file(path).unwrap();
}

#[test]
fn a_symbol_may_take_the_footprint_from_its_group() {
    let own = r#" :footprint \"R_0603\""#;
    let group = r#":about \"Resistors\""#;
    let text = example_text();

    let inherited = text
        .replace(own, "")
        .replace(group, &format!("{group}{own}"));
    assert!(parse_mod_str(&inherited).is_ok());

    // The symbol's own value wins over the group's.
    let other = own.replace("R_0603", "R_0402");
    let overridden = text.replace(group, &format!("{group}{other}"));
    assert!(parse_mod_str(&overridden).is_ok());

    let wrong = inherited.replace(
        r#":about \"1608 metric\""#,
        &format!(r#":about \"1608 metric\"{other}"#),
    );
    let found = problems(&wrong);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("symbol Resistor/0603"), "{found:?}");
}

#[test]
fn keeps_file_order_with_many_modules() {
    // Enough text for several threads to read it.
    let mut library = example();
    let one = library.modules.remove(0);
    for n in 0..200 {
        let mut module = one.clone();
        module.name = format!("R_{n}");
        module.footprint.name = module.name.clone();
        let Entry::Group(group) = &mut module.symbols.entries[0] else {
            panic!("the example has a group");
        };
        let Entry::Symbol(symbol) = &mut group.entries[0] else {
            panic!("the group has a symbol");
        };
        symbol.footprint = Some(module.name.clone());
        library.modules.push(module);
    }
    let text = serialize_mod(&library).unwrap();
    assert_eq!(parse_mod_str(&text).unwrap(), library);

    // Every module is now broken in two ways.
    let broken = text.replace(r#""name": "R_"#, r#""name": "m"#);
    let found = problems(&broken);
    assert_eq!(found.len(), 400);
    for (at, problem) in found.iter().enumerate() {
        let start = format!("module \"m{}\": ", at / 2);
        assert!(problem.starts_with(&start), "{at}: {problem}");
    }
}
