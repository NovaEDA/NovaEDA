use nova_core::{
    Direction, Entry, FindingKind, Footprint, Group, Land, LandKind, LandShape, Libraries, Module,
    ModuleLibrary, Pin, PinKind, PlaceError, Point, Shape, Size, SymbolInfo, SymbolLibrary,
    check_libraries,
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
            ..Footprint::default()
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

#[test]
fn finds_a_footprint_in_its_own_file_before_that_of_a_module() {
    let mut libraries = libraries();
    let about = |libraries: &Libraries| Some(libraries.footprint("R_0603")?.about.clone());
    assert_eq!(about(&libraries), Some(None));
    let own = |name: &str| Footprint {
        name: name.into(),
        about: Some("from a file".into()),
        ..Footprint::default()
    };
    libraries.footprints = vec![own("SOT-23"), own("R_0603")];
    assert_eq!(about(&libraries), Some(Some("from a file".into())));
    assert_eq!(libraries.footprint("R_0402"), None);
    let names = libraries.all_footprints().map(|footprint| &*footprint.name);
    assert_eq!(names.collect::<Vec<_>>(), ["SOT-23", "R_0603", "R_0603"]);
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
        size: Size {
            width: 1,
            height: 1,
        },
        ..Land::default()
    });
    Footprint {
        name: name.into(),
        lands: lands.collect(),
        ..Footprint::default()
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

/// `mine` with the group `Resistor`, which has a prefix, a tag and a line, and
/// in it the symbols `0603`, with nothing of its own, and `0402`.
fn grouped() -> SymbolLibrary {
    let named = |name: &str| SymbolInfo {
        name: name.into(),
        ..SymbolInfo::default()
    };
    let group = Group {
        info: SymbolInfo {
            prefix: Some("R".into()),
            tags: vec!["resistor".into()],
            shapes: vec![line(1)],
            ..named("Resistor")
        },
        entries: vec![
            Entry::Symbol(named("0603")),
            Entry::Symbol(SymbolInfo {
                prefix: Some("RN".into()),
                ..named("0402")
            }),
        ],
    };
    SymbolLibrary {
        name: "mine".into(),
        entries: vec![Entry::Group(group), Entry::Symbol(named("LED"))],
    }
}

fn line(length: i64) -> Shape {
    Shape::Stroke {
        from: Point::default(),
        to: Point { x: length, y: 0 },
    }
}

#[test]
fn a_symbol_is_found_as_the_library_says_it() {
    let library = grouped();
    let symbol = library.get("Resistor/0603").unwrap();
    assert_eq!((symbol.name.as_str(), &symbol.prefix), ("0603", &None));
    assert!(library.get("LED").is_some());
    // A group is not a symbol.
    assert!(library.get("Resistor").is_none());
    assert!(library.get("Resistor/0805").is_none());
    assert!(library.get("LED/0603").is_none());
}

#[test]
fn what_a_group_hands_down_is_known_before_the_symbol_is_there() {
    let library = grouped();
    let handed_down = library.inherited("Resistor");
    assert_eq!(handed_down.prefix.as_deref(), Some("R"));
    assert_eq!(handed_down.shapes, [line(1)]);
    assert_eq!(handed_down.name, "");
    // A group that is yet to be made adds nothing to those around it.
    assert_eq!(library.inherited("Resistor/Thin"), handed_down);
    assert_eq!(library.inherited(""), SymbolInfo::default());
    assert_eq!(library.inherited("Diode"), SymbolInfo::default());

    let symbol = library.get("Resistor/0402").unwrap();
    let whole = symbol.taking_over(&handed_down);
    assert_eq!(Some(whole), library.resolve("Resistor/0402"));
}

#[test]
fn a_symbol_is_replaced_or_added_with_its_groups() {
    let mut library = grouped();
    let symbol = |name: &str| SymbolInfo {
        name: name.into(),
        about: Some("new".into()),
        ..SymbolInfo::default()
    };
    library.put("Resistor", symbol("0603")).unwrap();
    library.put("Resistor", symbol("0805")).unwrap();
    library.put("Sensor/Light", symbol("LDR")).unwrap();
    library.put("", symbol("Lamp")).unwrap();
    let paths: Vec<String> = (library.resolve_all().into_iter())
        .map(|(path, _)| path)
        .collect();
    let expected = [
        "Resistor/0603",
        "Resistor/0402",
        "Resistor/0805",
        "LED",
        "Sensor/Light/LDR",
        "Lamp",
    ];
    assert_eq!(paths, expected);
    let about = |path: &str| library.get(path).unwrap().about.clone();
    assert_eq!(about("Resistor/0603").as_deref(), Some("new"));
    assert_eq!(about("Resistor/0402"), None);
}

#[test]
fn a_symbol_with_no_place_changes_nothing() {
    let mut library = grouped();
    let before = library.clone();
    let mut error = |group: &str, name: &str| {
        let symbol = SymbolInfo {
            name: name.into(),
            ..SymbolInfo::default()
        };
        library.put(group, symbol).unwrap_err()
    };
    assert_eq!(error("", ""), PlaceError::BadName(String::new()));
    assert_eq!(error("", "a/b"), PlaceError::BadName("a/b".into()));
    assert_eq!(error("New//Group", "R"), PlaceError::BadName(String::new()));
    assert_eq!(error("New/LED", ""), PlaceError::BadName(String::new()));
    assert_eq!(error("LED", "R"), PlaceError::IsSymbol("LED".into()));
    assert_eq!(
        error("", "Resistor"),
        PlaceError::IsGroup("Resistor".into())
    );
    assert_eq!(library, before);
}
