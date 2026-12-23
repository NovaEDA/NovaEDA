use nova_core::{Entry, Libraries, Point, Shape, SymbolInfo, check_libraries};
use nova_parser::parser::sym_parser::{parse_sym_str, serialize_sym};
use nova_schematic::DEFAULT_SYMBOLS;

/// Pins are on this grid, which the editor snaps to.
const GRID: i64 = 1_270_000;

fn symbols() -> Vec<(String, SymbolInfo)> {
    let library = parse_sym_str(DEFAULT_SYMBOLS).unwrap();
    let mut found = Vec::new();
    let mut groups = vec![(String::new(), &library.entries)];
    while let Some((path, entries)) = groups.pop() {
        for entry in entries {
            match entry {
                Entry::Group(group) => {
                    groups.push((format!("{path}{}/", group.info.name), &group.entries));
                }
                Entry::Symbol(symbol) => {
                    let path = format!("{path}{}", symbol.name);
                    let resolved = library.resolve(&path).unwrap();
                    found.push((path, resolved));
                }
            }
        }
    }
    found
}

#[test]
fn the_default_symbols_have_what_a_circuit_needs() {
    let symbols = symbols();
    let paths: Vec<_> = symbols.iter().map(|(path, _)| path.as_str()).collect();
    for wanted in [
        "Passive/R",
        "Passive/C",
        "Passive/L",
        "Diode/LED",
        "Transistor/NPN",
        "Connector/Conn_01x02",
        "Power/Battery",
    ] {
        assert!(
            paths.contains(&wanted),
            "{wanted} is missing from {paths:?}"
        );
    }
}

#[test]
fn every_default_symbol_can_be_numbered_and_wired() {
    for (path, symbol) in symbols() {
        assert!(symbol.prefix.is_some(), "{path} has no prefix");
        // A footprint the project does not have would be reported.
        assert!(symbol.footprint.is_none(), "{path} names a footprint");
        let ends: Vec<Point> = (symbol.shapes.iter())
            .filter_map(|shape| match shape {
                Shape::Pin(pin) => Some(pin.at),
                _ => None,
            })
            .collect();
        assert!(!ends.is_empty(), "{path} has no pins");
        for end in ends {
            assert_eq!((end.x % GRID, end.y % GRID), (0, 0), "{path} {end:?}");
        }
    }
}

#[test]
fn the_default_library_is_as_nova_writes_it() {
    let library = parse_sym_str(DEFAULT_SYMBOLS).unwrap();
    assert_eq!(serialize_sym(&library).unwrap(), DEFAULT_SYMBOLS);
    let libraries = Libraries {
        symbols: vec![library],
        ..Libraries::default()
    };
    assert_eq!(check_libraries(&libraries), []);
}
