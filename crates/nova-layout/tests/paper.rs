//! The board as an SVG picture and as a PDF document: both show what the files
//! for the factory have in them.

#[path = "common/full.rs"]
mod full;

use full::{MM, id, is_near_edge, is_there, project, t};
use nova_core::{
    Align, Contour, Dimension, Drawing, Ink, InkShape, Layer, Measure, Plane, Point, Project, Side,
    Text,
};
use nova_layout::fab::{Fabrication, Form, Mirror, Overlay, Paper, Scale, Sheet, on_pages};
use nova_layout::{Blob, Island};

/// What is drawn one after the other, and whether it is white.
type Drawn = Vec<(bool, Form)>;

const TOP: Overlay = Overlay::Sheet(Sheet::Copper(Layer::Top));
const BOTTOM: Overlay = Overlay::Sheet(Sheet::Copper(Layer::Bottom));
const PRINT: Overlay = Overlay::Sheet(Sheet::Ink(Side::Top));
const EDGE: Overlay = Overlay::Sheet(Sheet::Edge);

fn all(fab: &Fabrication) -> Vec<Overlay> {
    fab.overlays().into_iter().map(|(own, _)| own).collect()
}

/// A length in nanometers of one in millimeters.
fn length(text: &str) -> i64 {
    let number: f64 = text.parse().unwrap_or_else(|_| panic!("no number: {text}"));
    (number * 1e6).round() as i64
}

/// The points of numbers that take turns to be an x and a y.
fn points(text: &str) -> Vec<Point> {
    let numbers = text.split([' ', 'L']).filter(|number| !number.is_empty());
    let numbers: Vec<i64> = numbers.map(length).collect();
    let (pairs, _) = numbers.as_chunks();
    pairs.iter().map(|&[x, y]| Point { x, y }).collect()
}

/// What is inside of lines, the first of which goes around the others, and
/// what a round pen draws along them.
fn filled(mut lines: Vec<Vec<Point>>, width: i64) -> Form {
    let outline = lines.remove(0);
    match width {
        0 => Form::Area(Island {
            outline,
            holes: lines,
        }),
        width => {
            assert!(lines.is_empty());
            Form::Flash(Blob {
                core: outline,
                radius: width / 2,
            })
        }
    }
}

/// What is in the group of an SVG picture that has this name.
fn svg_forms(svg: &str, name: &str) -> Drawn {
    let read = roxmltree::Document::parse(svg).unwrap();
    let group = read
        .descendants()
        .find(|own| own.attribute("id") == Some(name));
    let mut forms = Vec::new();
    for color in group.unwrap().children().filter(|own| own.is_element()) {
        let is_white = color.attribute("fill") == Some("#ffffff");
        assert_eq!(color.attribute("fill"), color.attribute("stroke"));
        for node in color.children().filter(|own| own.is_element()) {
            let number = |name| node.attribute(name).map_or(0, length);
            let width = number("stroke-width");
            let form = match node.attribute("d") {
                None => {
                    assert_eq!(node.tag_name().name(), "circle");
                    let at = Point {
                        x: number("cx"),
                        y: number("cy"),
                    };
                    Form::Flash(Blob::dot(at, number("r")))
                }
                Some(way) if node.attribute("fill") == Some("none") => Form::Line {
                    points: points(way.strip_prefix('M').unwrap()),
                    width,
                },
                Some(way) => {
                    let lines = way.split('Z').filter(|line| !line.is_empty());
                    let lines = lines.map(|line| points(line.strip_prefix('M').unwrap()));
                    filled(lines.collect(), width)
                }
            };
            forms.push((is_white, form));
        }
    }
    forms
}

/// What operators of PDF draw.
fn pdf_forms(content: &str) -> Drawn {
    let mut forms = Vec::new();
    let (mut lines, mut width, mut is_white) = (Vec::<Vec<Point>>::new(), 0, false);
    for line in content.lines() {
        let (numbers, operator) = line.rsplit_once(' ').unwrap_or(("", line));
        match operator {
            "rg" => is_white = numbers.ends_with("1.000 1.000 1.000"),
            "w" => width = length(numbers),
            "m" => lines.push(points(numbers)),
            "l" => lines.last_mut().unwrap().extend(points(numbers)),
            "h" => {}
            "S" => {
                // A dot is all on one line.
                let mut points = match numbers.split_once(" m ") {
                    Some((first, _)) => points(first),
                    None => lines.pop().unwrap(),
                };
                assert!(lines.is_empty());
                points.dedup();
                forms.push((is_white, Form::Line { points, width }));
            }
            "f" | "f*" => forms.push((is_white, filled(std::mem::take(&mut lines), 0))),
            "B" => forms.push((is_white, filled(std::mem::take(&mut lines), width))),
            other => panic!("unknown: {other}"),
        }
    }
    forms
}

/// The streams of a document, in their order.
fn streams(pdf: &str) -> Vec<&str> {
    let starts = pdf.split(">>\nstream\n").skip(1);
    starts
        .map(|rest| rest.split_once("endstream").unwrap().0)
        .collect()
}

/// What is to be seen of a picture that the board is made from.
fn expected(fab: &Fabrication, sheet: Sheet) -> Drawn {
    let picture = fab.pictures.iter().find(|own| own.sheet == sheet).unwrap();
    let pieces = picture.pieces.iter();
    let mut forms: Drawn = pieces.map(|own| (own.is_clear, own.form.clone())).collect();
    let layers = [Layer::Top, Layer::Inner(1), Layer::Inner(2), Layer::Bottom];
    for drilling in &fab.drillings {
        let through = &layers[drilling.from..=drilling.to];
        let is_through = through.iter().any(|layer| Sheet::Copper(*layer) == sheet);
        for bore in &drilling.bores {
            if is_through {
                forms.push((true, Form::Flash(bore.blob.clone())));
            }
            if sheet == Sheet::Edge && !drilling.is_plated {
                let contour = Contour::circle(bore.blob.middle(), bore.blob.radius);
                let width = MM / 10;
                forms.push((false, Form::Around { contour, width }));
            }
        }
    }
    forms
}

fn assert_same(name: &str, drawn: &Drawn, wanted: &Drawn) {
    let own = |forms: &Drawn| -> Vec<(bool, Form)> { forms.clone() };
    let (drawn, wanted) = (own(drawn), own(wanted));
    let drawn: Vec<(bool, &Form)> = drawn.iter().map(|(is, form)| (*is, form)).collect();
    let wanted: Vec<(bool, &Form)> = wanted.iter().map(|(is, form)| (*is, form)).collect();
    let mut on = 0;
    for x in (-100_000..30_500_000).step_by(170_003) {
        for y in (-2_500_000..20_500_000).step_by(130_007) {
            let point = Point { x, y };
            let is = is_there(&wanted, point);
            on += usize::from(is);
            assert!(
                is_there(&drawn, point) == is || is_near_edge(&wanted, point),
                "{name}: {point:?} is {is}"
            );
        }
    }
    assert!(on > 3, "{name}: {on}");
}

#[test]
fn both_show_what_the_board_is_made_from() {
    let project = project();
    let fab = Fabrication::new(&project);
    let overlays: Vec<Overlay> = fab
        .pictures
        .iter()
        .map(|picture| Overlay::Sheet(picture.sheet))
        .collect();
    let svg = fab.svg(&overlays, &Paper::default());
    let together = fab.pdf(&[(String::new(), overlays.clone())], &Paper::default());
    let together = together.unwrap();
    let films = streams(&together);
    assert_eq!(films.len(), overlays.len() + 1);
    // From the lowest to the highest, as the page puts them on each other.
    let read = roxmltree::Document::parse(&svg).unwrap();
    let names: Vec<&str> = read
        .descendants()
        .filter_map(|own| own.attribute("id"))
        .collect();
    assert_eq!(
        names,
        [
            "paste-bottom",
            "print-bottom",
            "mask-bottom",
            "copper-bottom",
            "copper-inner2",
            "copper-inner1",
            "copper-top",
            "mask-top",
            "print-top",
            "paste-top",
            "outline",
        ]
    );
    for overlay in overlays {
        let Overlay::Sheet(sheet) = overlay else {
            unreachable!()
        };
        let name = overlay.to_string();
        let wanted = expected(&fab, sheet);
        assert_same(&name, &svg_forms(&svg, &name), &wanted);
        let place = names.iter().position(|own| *own == name).unwrap();
        assert_same(&name, &pdf_forms(films[place + 1]), &wanted);
    }
}

#[test]
fn a_page_with_one_layer_needs_no_films() {
    let project = project();
    let fab = Fabrication::new(&project);
    let pages = on_pages(&[TOP, PRINT, EDGE], false);
    let pages: Vec<_> = pages
        .into_iter()
        .map(|own| ("Demo".to_string(), own))
        .collect();
    let pdf = fab.pdf(&pages, &Paper::default()).unwrap();
    assert!(pdf.is_ascii());
    assert!(!pdf.contains("/Transparency") && !pdf.contains(" gs "));
    assert_eq!(pdf.matches("/Type /Page ").count(), 2);
    assert_eq!(pdf.matches("(Demo, 1:1) Tj").count(), 2, "{pdf}");
    // The copper, its holes and the edge are drawn right on the page.
    let page = streams(&pdf)[0];
    let start = page.find(" cm 1 J 1 j\n").unwrap() + " cm 1 J 1 j\n".len();
    let forms = pdf_forms(&page[start..page.find("Q\n").unwrap()]);
    let Overlay::Sheet(sheet) = TOP else {
        unreachable!()
    };
    let mut wanted = expected(&fab, sheet);
    wanted.extend(expected(&fab, Sheet::Edge));
    assert_same("top", &forms, &wanted);
}

/// How the page or the picture moves things: the numbers of its matrix.
fn matrix(text: &str) -> Vec<f64> {
    text.split_whitespace()
        .map(|number| number.parse().unwrap())
        .collect()
}

#[test]
fn a_document_shows_the_true_size_in_its_middle() {
    let project = project();
    let fab = Fabrication::new(&project);
    let of = |mirror, scale| {
        let paper = Paper {
            mirror,
            scale,
            ..Paper::default()
        };
        let pages = [
            ("A".to_string(), vec![TOP]),
            ("B".to_string(), vec![BOTTOM]),
        ];
        let pdf = fab.pdf(&pages, &paper).unwrap();
        let pages = streams(&pdf).into_iter();
        let pages: Vec<Vec<f64>> = pages
            .map(|page| matrix(&page[2..page.find(" cm").unwrap()]))
            .collect();
        (pdf.contains("/MediaBox [0 0 841.89 595.28]"), pages)
    };
    let point = 72.0 / 25.4;
    let (is_flat, pages) = of(Mirror::None, Scale::Times(1.0));
    assert!(is_flat);
    assert_eq!(pages[0], pages[1]);
    let [right, _, _, up, x, _] = pages[0][..] else {
        panic!("{pages:?}");
    };
    assert!((right - point).abs() < 1e-5 && (up + point).abs() < 1e-5);
    // The board is 30 mm wide, and nothing of it goes beyond by much.
    let middle = x + 15.0 * right;
    assert!((middle - 841.89 / 2.0).abs() < 2.0, "{middle}");

    let (_, pages) = of(Mirror::Back, Scale::Times(2.0));
    assert!((pages[0][0] - 2.0 * point).abs() < 1e-5, "{pages:?}");
    assert!((pages[1][0] + 2.0 * point).abs() < 1e-5, "{pages:?}");
    // What was on the left is as far from the middle on the right.
    let half = 841.89 / 2.0;
    assert!((pages[0][4] - half + pages[1][4] - half).abs() < 0.01);

    let (_, pages) = of(Mirror::All, Scale::Fit);
    assert!(pages[0][0] < -7.0 * point, "{pages:?}");
    assert_eq!(pages[0], pages[1]);
}

#[test]
fn a_picture_can_be_seen_from_the_back_and_in_black() {
    let project = project();
    let fab = Fabrication::new(&project);
    let paper = |mirror, is_black| Paper {
        mirror,
        is_black,
        ..Paper::default()
    };
    let turned = |overlays: &[Overlay], mirror| {
        let svg = fab.svg(overlays, &paper(mirror, false));
        svg.contains("transform=\"matrix(-1 0 0 1 ")
    };
    assert!(!turned(&[BOTTOM], Mirror::None));
    assert!(turned(&[BOTTOM, EDGE], Mirror::Back));
    assert!(!turned(&[TOP, BOTTOM], Mirror::Back));
    assert!(!turned(&[EDGE], Mirror::Back));
    assert!(turned(&[EDGE], Mirror::All));

    let svg = fab.svg(&all(&fab), &paper(Mirror::None, true));
    let read = roxmltree::Document::parse(&svg).unwrap();
    let mut colors: Vec<&str> = read
        .descendants()
        .filter_map(|own| own.attribute("stroke"))
        .collect();
    colors.sort_unstable();
    colors.dedup();
    assert_eq!(colors, ["#000000", "#ffffff"]);
}

/// Notes on a board: a text beside it and how wide it is.
fn with_notes() -> Project {
    let mut project = project();
    project.name = "A < B".to_string();
    let text = InkShape::Text(Text {
        at: t(400, 100),
        text: "Rev 1".into(),
        size: MM,
        turn: 0,
        align: Align::Left,
    });
    let drawing = Drawing {
        plane: Plane::Note,
        net: None,
        ink: Ink {
            shape: text,
            width: MM / 10,
        },
    };
    project.board.drawings.insert(id(500), drawing);
    let dimension = Dimension {
        plane: Plane::Note,
        measure: Measure::Level,
        from: t(0, 200),
        to: t(300, 200),
        away: 5 * MM,
        size: MM,
        width: MM / 10,
    };
    project.board.dimensions.insert(id(501), dimension);
    project
}

#[test]
fn notes_are_shown_if_they_are_asked_for() {
    let project = with_notes();
    let fab = Fabrication::new(&project);
    assert_eq!(fab.overlays().last(), Some(&(Overlay::Notes, true)));
    let width = |svg: &str| -> f64 {
        let (_, rest) = svg.split_once("width=\"").unwrap();
        rest.split_once("mm\"").unwrap().0.parse().unwrap()
    };
    let without = fab.svg(&[TOP, EDGE], &Paper::default());
    let with = fab.svg(&[Overlay::Notes, EDGE], &Paper::default());
    // All layers have the same frame, and with the notes there is more in it.
    assert_eq!(width(&without), width(&fab.svg(&[EDGE], &Paper::default())));
    assert!(width(&without) < 35.0, "{}", width(&without));
    assert!(width(&with) > 41.0, "{}", width(&with));
    assert!(with.contains("<title>A &lt; B</title>"));
    let forms = svg_forms(&with, "notes");
    let has = |point: Point| forms.iter().any(|(_, form)| form.has(point));
    assert!(has(t(150, 250)) && has(t(401, 100)), "{forms:?}");

    let mut project = full::project();
    (project.board.drawings).retain(|_, drawing| drawing.plane != Plane::Note);
    let overlays = Fabrication::new(&project).overlays();
    assert_eq!(overlays.last(), Some(&(Overlay::Notes, false)));
}

#[test]
fn an_empty_board_gives_empty_pages() {
    let project = Project::default();
    let fab = Fabrication::new(&project);
    assert!(fab.overlays().iter().all(|(_, is_any)| !is_any));
    let svg = fab.svg(&all(&fab), &Paper::default());
    roxmltree::Document::parse(&svg).unwrap();
    for scale in [Scale::Fit, Scale::Times(1.0)] {
        let paper = Paper {
            scale,
            ..Paper::default()
        };
        let pdf = fab
            .pdf(&[("Empty".to_string(), all(&fab))], &paper)
            .unwrap();
        assert!(!pdf.contains("NaN") && !pdf.contains("inf"), "{pdf}");
    }
}

#[test]
fn an_outline_alone_has_a_page() {
    assert_eq!(on_pages(&[EDGE], false), [[EDGE]]);
    assert_eq!(on_pages(&[TOP, EDGE], true), [[TOP, EDGE]]);
    assert_eq!(on_pages(&[TOP, BOTTOM], false), [[TOP], [BOTTOM]]);
}

/// Writes the pictures into the folder that `NOVA_PICTURES` names, to look at.
#[test]
fn pictures_to_look_at() {
    let Some(folder) = std::env::var_os("NOVA_PICTURES") else {
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    let project = with_notes();
    let fab = Fabrication::new(&project);
    let paper = |mirror, scale| Paper {
        mirror,
        scale,
        ..Paper::default()
    };
    let write = |name: &str, text: String| std::fs::write(folder.join(name), text).unwrap();
    write("board.svg", fab.svg(&all(&fab), &Paper::default()));
    let page = [("Demo".to_string(), all(&fab))];
    let pdf = fab.pdf(&page, &paper(Mirror::None, Scale::Fit)).unwrap();
    write("board-together.pdf", pdf);
    let pages = on_pages(&all(&fab), false).into_iter();
    let pages: Vec<_> = pages.map(|own| (own[0].to_string(), own)).collect();
    let pdf = fab.pdf(&pages, &paper(Mirror::Back, Scale::Fit)).unwrap();
    write("board-pages.pdf", pdf);
}
