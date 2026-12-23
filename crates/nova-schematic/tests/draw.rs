use nova_core::{
    Direction, Entry, Id, Label, LabelKind, NoConnect, Pin, PinKind, PlacedSymbol, Point, Project,
    Shape, SymbolInfo, SymbolLibrary, Wire,
};
use nova_schematic::{Figure, Item, Layer, draw, to_pdf, to_svg};

const MM: i64 = 1_000_000;

fn at(x: i64, y: i64) -> Point {
    Point {
        x: x * MM,
        y: y * MM,
    }
}

/// `basic/P` with one pin that ends `3mm` right of the origin.
fn project() -> Project {
    let pin = Pin {
        number: "1".into(),
        kind: PinKind::Passive,
        name: Some("A".into()),
        at: at(3, 0),
        length: 2 * MM,
        toward: Direction::Left,
    };
    let symbol = SymbolInfo {
        name: "P".into(),
        shapes: vec![Shape::Pin(pin)],
        ..SymbolInfo::default()
    };
    let mut project = Project::default();
    project.libraries.symbols.push(SymbolLibrary {
        name: "basic".into(),
        entries: vec![Entry::Symbol(symbol)],
    });
    project
}

fn place(project: &mut Project, number: u128, lib: &str, turn: u32, flip: bool) {
    let symbol = PlacedSymbol {
        lib: Some(lib.into()),
        reference: "J1".into(),
        value: "in".into(),
        footprint: None,
        at: at(10, 10),
        turn,
        flip,
    };
    project
        .schematic
        .symbols
        .insert(Id::from_u128(number), symbol);
}

fn wire(project: &mut Project, number: u128, from: Point, to: Point) {
    let wire = Wire { from, to };
    project.schematic.wires.insert(Id::from_u128(number), wire);
}

fn lines<'a>(items: &'a [Item], layer: Layer) -> impl Iterator<Item = (Point, Point)> + 'a {
    items.iter().filter_map(move |item| match item.figure {
        Figure::Line { from, to } if item.layer == layer => Some((from, to)),
        _ => None,
    })
}

fn texts(items: &[Item]) -> Vec<&str> {
    (items.iter())
        .filter_map(|item| match &item.figure {
            Figure::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn dots(items: &[Item]) -> Vec<Point> {
    (items.iter())
        .filter_map(|item| match item.figure {
            Figure::Circle { center, .. } if item.layer == Layer::Junction => Some(center),
            _ => None,
        })
        .collect()
}

#[test]
fn a_wire_is_a_line_that_knows_its_wire() {
    let mut project = project();
    wire(&mut project, 5, at(0, 0), at(4, 0));
    let items = draw(&project).items;
    assert_eq!(
        lines(&items, Layer::Wire).collect::<Vec<_>>(),
        [(at(0, 0), at(4, 0))]
    );
    assert_eq!(items[0].id, Some(Id::from_u128(5)));
}

#[test]
fn pins_follow_the_turn_and_flip_of_their_symbol() {
    for (turn, flip, end, body) in [
        (0, false, at(13, 10), at(11, 10)),
        (90_000, false, at(10, 7), at(10, 9)),
        (0, true, at(7, 10), at(9, 10)),
        (90_000, true, at(10, 13), at(10, 11)),
    ] {
        let mut project = project();
        place(&mut project, 1, "basic/P", turn, flip);
        let items = draw(&project).items;
        let pins: Vec<_> = lines(&items, Layer::Pin).collect();
        assert_eq!(pins, [(end, body)], "{turn} {flip}");
    }
}

#[test]
fn a_symbol_shows_its_reference_value_and_pins() {
    let mut project = project();
    place(&mut project, 1, "basic/P", 0, false);
    let items = draw(&project).items;
    assert_eq!(texts(&items), ["1", "A", "J1", "in"]);
    assert!(items.iter().all(|item| item.id == Some(Id::from_u128(1))));
}

#[test]
fn a_symbol_that_no_library_has_is_still_drawn() {
    let mut project = project();
    place(&mut project, 1, "gone/X", 0, false);
    let items = draw(&project).items;
    assert!(lines(&items, Layer::Symbol).count() >= 4);
    assert_eq!(texts(&items), ["gone/X", "J1", "in"]);
}

#[test]
fn a_dot_marks_three_ends_that_meet_but_not_a_corner() {
    let mut project = project();
    wire(&mut project, 1, at(0, 0), at(4, 0));
    wire(&mut project, 2, at(4, 0), at(4, 4));
    assert_eq!(dots(&draw(&project).items), []);
    wire(&mut project, 3, at(4, 0), at(8, 0));
    assert_eq!(dots(&draw(&project).items), [at(4, 0)]);
}

#[test]
fn a_dot_marks_a_wire_that_ends_on_the_middle_of_another() {
    let mut project = project();
    wire(&mut project, 1, at(0, 0), at(8, 0));
    wire(&mut project, 2, at(4, 0), at(4, 4));
    // Two wires that only cross get none.
    wire(&mut project, 3, at(6, -2), at(6, 2));
    assert_eq!(dots(&draw(&project).items), [at(4, 0)]);
}

#[test]
fn labels_and_marks_are_drawn_by_their_kind() {
    let mut project = project();
    for (number, name, kind, x) in [
        (1, "VCC", LabelKind::Power, 0),
        (2, "GND", LabelKind::Ground, 10),
        (3, "OUT", LabelKind::Signal, 20),
    ] {
        let label = Label {
            name: name.into(),
            kind,
            at: at(x, 0),
        };
        project
            .schematic
            .labels
            .insert(Id::from_u128(number), label);
    }
    let mark = NoConnect { at: at(30, 0) };
    project.schematic.no_connects.insert(Id::from_u128(4), mark);
    let drawing = draw(&project);
    assert_eq!(texts(&drawing.items), ["VCC", "GND", "OUT"]);
    // The stem and bar of a supply, and the stem and three bars of ground.
    assert_eq!(lines(&drawing.items, Layer::Power).count(), 6);
    assert_eq!(lines(&drawing.items, Layer::NoConnect).count(), 2);
    let (low, high) = drawing.bounds_of(Id::from_u128(2)).unwrap();
    assert!(low.x < 10 * MM && high.x > 10 * MM && high.y > 2 * MM);
    assert_eq!(drawing.bounds_of(Id::from_u128(9)), None);
}

#[test]
fn svg_holds_the_drawing_and_escapes_names() {
    let mut project = project();
    wire(&mut project, 1, at(0, 0), at(4, 0));
    let label = Label {
        name: "a<b&c".into(),
        kind: LabelKind::Signal,
        at: at(0, 0),
    };
    project.schematic.labels.insert(Id::from_u128(2), label);
    let svg = to_svg(&draw(&project));
    assert!(
        svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""),
        "{svg}"
    );
    assert!(svg.contains("x1=\"0\" y1=\"0\" x2=\"4\" y2=\"0\""), "{svg}");
    assert!(svg.contains(">a&lt;b&amp;c</text>"), "{svg}");
    assert!(svg.ends_with("</svg>\n"));
    assert!(to_svg(&draw(&Project::default())).contains("viewBox"));
}

#[test]
fn pdf_offsets_point_at_the_objects() {
    let mut project = project();
    place(&mut project, 1, "basic/P", 0, false);
    let pdf = to_pdf(&draw(&project));
    assert!(pdf.starts_with("%PDF-1.4\n"));
    assert!(pdf.ends_with("%%EOF\n"));
    let start: usize = (pdf.lines().rev().nth(1).unwrap()).parse().unwrap();
    assert!(pdf[start..].starts_with("xref\n0 6\n"), "{pdf}");
    let offsets =
        (pdf[start..].lines().skip(3).take(5)).map(|line| line[..10].parse::<usize>().unwrap());
    for (number, offset) in offsets.enumerate() {
        let expected = format!("{} 0 obj", number + 1);
        assert!(pdf[offset..].starts_with(&expected), "{expected}");
    }
    assert!(pdf.contains("(J1) Tj"), "{pdf}");
}

#[test]
fn pdf_says_a_color_only_where_it_changes() {
    let mut project = Project::default();
    for number in 0..3 {
        let wire = Wire {
            from: at(0, number),
            to: at(5, number),
        };
        let id = Id::from_u128(number as u128);
        project.schematic.wires.insert(id, wire);
    }
    let label = Label {
        name: "A".into(),
        kind: LabelKind::Signal,
        at: at(0, 0),
    };
    project.schematic.labels.insert(Id::from_u128(9), label);
    let drawing = draw(&project);
    assert_ne!(Layer::Wire.color(), Layer::Label.color());

    let pdf = to_pdf(&drawing);
    assert_eq!(pdf.matches(" l S\n").count(), 3);
    assert_eq!(pdf.matches(" RG ").count(), 2, "{pdf}");
}

#[test]
fn pdf_marks_what_its_font_lacks() {
    let mut project = project();
    let label = Label {
        name: "4.7kΩ (1µF) \u{d55c}".into(),
        kind: LabelKind::Signal,
        at: at(0, 0),
    };
    project.schematic.labels.insert(Id::from_u128(1), label);
    let pdf = to_pdf(&draw(&project));
    assert!(pdf.contains("(4.7kOhm \\(1\\265F\\) ?) Tj"), "{pdf}");
    assert!(pdf.is_ascii());
}
