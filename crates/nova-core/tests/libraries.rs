use nova_core::{Entry, Footprint, Libraries, Module, ModuleLibrary, SymbolInfo, SymbolLibrary};

/// A library named `name` with one symbol, described as `about`.
fn library(name: &str, symbol: &str, about: &str) -> SymbolLibrary {
    let info = SymbolInfo {
        name: symbol.into(),
        about: Some(about.into()),
        ..SymbolInfo::default()
    };
    SymbolLibrary {
        name: name.into(),
        entries: vec![Entry::Symbol(info)],
    }
}

fn libraries() -> Libraries {
    let module = Module {
        name: "R_0603".into(),
        symbols: library("basic", "R", "from a module"),
        footprint: Footprint {
            name: "R_0603".into(),
            about: None,
            lands: Vec::new(),
            ink: Vec::new(),
            keepout: None,
            solid: None,
        },
    };
    Libraries {
        symbols: vec![library("mine", "LED", "from a symbol library")],
        footprints: Vec::new(),
        modules: ModuleLibrary {
            modules: vec![module],
        },
    }
}

fn about(name: &str) -> Option<String> {
    libraries().symbol(name)?.about
}

#[test]
fn finds_a_symbol_by_the_name_a_schematic_gives() {
    assert_eq!(about("mine/LED").as_deref(), Some("from a symbol library"));
    assert_eq!(about("R_0603/R").as_deref(), Some("from a module"));
}

#[test]
fn finds_nothing_for_a_name_no_library_has() {
    for name in ["mine", "mine/", "mine/LED/x", "basic/R", "other/LED", ""] {
        assert_eq!(libraries().symbol(name), None, "{name:?}");
    }
}
