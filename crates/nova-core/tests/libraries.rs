use nova_core::{
    Direction, Entry, FindingKind, Footprint, Land, LandKind, LandShape, Libraries, Module,
    ModuleLibrary, Pin, PinKind, Point, Shape, Size, SymbolInfo, SymbolLibrary, check_libraries,
};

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

/// A library with one symbol, `mine/A`, that has these pins and footprint.
fn part(footprint: Option<&str>, pins: &[&str]) -> SymbolLibrary {
    let pins = pins.iter().map(|number| {
        Shape::Pin(Pin {
            number: number.to_string(),
            kind: PinKind::Passive,
            name: None,
            at: Point::default(),
            length: 0,
            toward: Direction::Down,
        })
    });
    let info = SymbolInfo {
        name: "A".into(),
        footprint: footprint.map(str::to_string),
        shapes: pins.collect(),
        ..SymbolInfo::default()
    };
    SymbolLibrary {
        name: "mine".into(),
        entries: vec![Entry::Symbol(info)],
    }
}

fn footprint(name: &str, lands: &[&str]) -> Footprint {
    let lands = lands.iter().map(|number| Land {
        number: number.to_string(),
        kind: LandKind::Smd,
        shape: LandShape::Rect,
        at: Point::default(),
        size: Size {
            width: 1,
            height: 1,
        },
        drill: None,
    });
    Footprint {
        name: name.into(),
        about: None,
        lands: lands.collect(),
        ink: Vec::new(),
        keepout: None,
        solid: None,
    }
}

fn findings(libraries: &Libraries) -> Vec<(FindingKind, String)> {
    (check_libraries(libraries).into_iter())
        .map(|finding| (finding.kind, finding.message))
        .collect()
}

#[test]
fn reports_pins_and_lands_that_do_not_go_together() {
    // Several lands may share a number, for a pad made of several pieces.
    let libraries = Libraries {
        symbols: vec![part(Some("F"), &["1", "3"])],
        footprints: vec![footprint("F", &["1", "2", "2"])],
        modules: ModuleLibrary::default(),
    };
    assert_eq!(
        findings(&libraries),
        [
            (
                FindingKind::PinWithoutLand,
                "mine/A: pin 3 has no land on footprint \"F\"".to_string()
            ),
            (
                FindingKind::LandWithoutPin,
                "mine/A: land 2 of footprint \"F\" has no pin".to_string()
            ),
        ]
    );
}

#[test]
fn reports_a_footprint_that_no_library_has() {
    let libraries = Libraries {
        symbols: vec![part(Some("G"), &["1"])],
        ..Libraries::default()
    };
    assert_eq!(
        findings(&libraries),
        [(
            FindingKind::MissingFootprint,
            "mine/A: no footprint \"G\" in the libraries".to_string()
        )]
    );
}

#[test]
fn a_symbol_may_use_the_footprint_of_a_module_or_none() {
    let module = Module {
        name: "F".into(),
        symbols: part(Some("F"), &["1"]),
        footprint: footprint("F", &["1"]),
    };
    let libraries = Libraries {
        symbols: vec![part(Some("F"), &["1"]), part(None, &["1"])],
        footprints: Vec::new(),
        modules: ModuleLibrary {
            modules: vec![module],
        },
    };
    assert_eq!(findings(&libraries), []);
}
