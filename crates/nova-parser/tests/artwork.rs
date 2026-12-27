//! Taking over drawings of CAD and drawing programs.

use nova_core::{Area, Contour, Ink, InkShape, Point, is_inside};
use nova_parser::import::artwork::{Artwork, Placing, read_artwork};
use uuid::Uuid;

const MM: i64 = 1_000_000;

fn at(x: i64, y: i64) -> Point {
    Point { x, y }
}

fn read(name: &str, text: &str) -> Result<Artwork, String> {
    let file = std::env::temp_dir().join(format!("nova-{}-{name}", Uuid::new_v4()));
    std::fs::write(&file, text).unwrap();
    let read = read_artwork(&file).map_err(|error| error.message);
    std::fs::remove_file(&file).unwrap();
    read
}

/// A DXF file of these pairs, each on a line of its own here.
fn dxf(pairs: &str) -> String {
    let lines = pairs.lines().map(str::trim).filter(|line| !line.is_empty());
    let pairs = lines.map(|line| {
        let (code, value) = line.split_once(' ').unwrap();
        format!("{code}\n{value}\n")
    });
    pairs.collect()
}

/// The same with a header for millimeters around things that are drawn.
fn drawn(pairs: &str) -> String {
    let start = "0 SECTION\n2 HEADER\n9 $INSUNITS\n70 4\n0 ENDSEC\n0 SECTION\n2 ENTITIES\n";
    dxf(&format!("{start}{pairs}\n0 ENDSEC\n0 EOF"))
}

fn line(from: (f64, f64), to: (f64, f64)) -> String {
    let (a, b) = (from, to);
    format!(
        "0 LINE\n8 0\n10 {}\n20 {}\n11 {}\n21 {}\n",
        a.0, a.1, b.0, b.1
    )
}

fn svg(size: &str, inner: &str) -> String {
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" {size}>{inner}</svg>")
}

fn area(contour: &Contour) -> (Point, Point) {
    let Area { from, to } = Area::around(contour.points()).unwrap();
    (from, to)
}

/// Whether something filled is at a place.
fn is_filled(inks: &[Ink], place: Point) -> bool {
    inks.iter().any(|ink| match &ink.shape {
        InkShape::Polygon { contour, filled } => *filled && is_inside(place, &contour.points()),
        _ => false,
    })
}

#[test]
fn an_outline_of_lines_and_arcs_is_taken_over() {
    // 40 mm by 20 mm with one round corner and a hole, from the bottom left.
    let lines = [
        line((0.0, 0.0), (40.0, 0.0)),
        line((40.0, 15.0), (40.0, 0.0)),
        "0 ARC\n8 0\n10 35\n20 15\n40 5\n50 0\n51 90\n".to_string(),
        line((35.0, 20.0), (0.0, 20.0)),
        line((0.0, 20.0), (0.0, 0.0)),
        "0 CIRCLE\n8 0\n10 5\n20 5\n40 1.5\n".to_string(),
    ];
    let artwork = read("case.dxf", &drawn(&lines.concat())).unwrap();
    assert_eq!(artwork.size(), (40.0, 20.0));
    assert_eq!(artwork.layers, ["0"]);
    assert!(artwork.notes.is_empty() && !artwork.is_filled());

    // It stays where it is in its file, where `y` grows upward.
    let contours = artwork.contours(&Placing::default()).unwrap();
    assert_eq!(contours.len(), 2);
    assert_eq!(area(&contours[0]), (at(0, -20 * MM), at(40 * MM, 0)));
    assert_eq!(contours[0].corners.len(), 5);
    let round = contours[0]
        .corners
        .iter()
        .filter(|corner| corner.over.is_some());
    assert_eq!(round.count(), 1);
    let hole = Contour::circle(at(5 * MM, -5 * MM), 1_500_000);
    assert_eq!(contours[1], hole);

    // Or its top left is put somewhere.
    let placing = Placing {
        at: Some(at(MM, MM)),
        scale: 0.5,
        ..Placing::default()
    };
    let contours = artwork.contours(&placing).unwrap();
    assert_eq!(area(&contours[0]), (at(MM, MM), at(21 * MM, 11 * MM)));
}

#[test]
fn small_gaps_are_closed_and_wide_ones_are_told() {
    let frame = |gap: f64| {
        let lines = [
            line((0.0, 0.0), (10.0, 0.0)),
            line((10.0, gap), (10.0, 10.0)),
            line((0.0, 10.0), (10.0, 10.0)),
            line((0.0, 10.0), (0.0, 0.0)),
        ];
        read("frame.dxf", &drawn(&lines.concat())).unwrap()
    };
    let contours = frame(0.08).contours(&Placing::default()).unwrap();
    assert_eq!(area(&contours[0]), (at(0, -10 * MM), at(10 * MM, 0)));
    let message = frame(0.5).contours(&Placing::default()).unwrap_err();
    assert!(message.contains("10.000, 0.000"), "{message}");
    assert!(message.contains("10.000, -0.500"), "{message}");
}

#[test]
fn bent_lines_blocks_and_layers_of_a_dxf_file_are_read() {
    let text = dxf("0 SECTION\n2 HEADER\n9 $INSUNITS\n70 1\n0 ENDSEC
        0 SECTION\n2 TABLES\n0 TABLE\n2 LAYER
        0 LAYER\n2 Edge\n70 0\n62 7\n0 LAYER\n2 Sizes\n70 0\n62 -3\n0 ENDTAB\n0 ENDSEC
        0 SECTION\n2 BLOCKS\n0 BLOCK\n8 0\n2 SLOT\n70 0\n10 1\n20 0
        0 LWPOLYLINE\n8 0\n90 4\n70 1
        10 0\n20 0\n10 2\n20 0\n42 1\n10 2\n20 1\n10 0\n20 1\n42 1
        0 ENDBLK\n0 ENDSEC
        0 SECTION\n2 ENTITIES
        0 INSERT\n8 Edge\n2 SLOT\n10 10\n20 10\n50 90
        0 LINE\n8 Sizes\n10 0\n20 0\n11 99\n21 99
        0 MTEXT\n8 Edge\n10 0\n20 0\n1 hello
        0 ENDSEC\n0 EOF");
    let artwork = read("slot.dxf", &text).unwrap();
    assert_eq!(artwork.layers, ["Edge"]);
    assert_eq!(artwork.notes.len(), 2, "{:?}", artwork.notes);
    // A slot of 3 in by 1 in, turned upright, whose base is at 10 in.
    let (width, height) = artwork.size();
    assert!((width - 25.4).abs() < 1e-6 && (height - 76.2).abs() < 1e-6);
    let contours = artwork.contours(&Placing::default()).unwrap();
    let (from, to) = area(&contours[0]);
    let inch = 25_400_000;
    assert_eq!((from.x, to.x), (9 * inch, 10 * inch));
    assert_eq!((from.y, to.y), (-23 * inch / 2, -17 * inch / 2));
    let round = contours[0]
        .corners
        .iter()
        .filter(|corner| corner.over.is_some());
    assert_eq!(round.count(), 2);
}

#[test]
fn a_spline_is_the_curve_that_it_says() {
    // With these knots it is one curve with two control points.
    let spline = "0 SPLINE\n8 0\n70 8\n71 3\n72 8\n73 4
        40 0\n40 0\n40 0\n40 0\n40 1\n40 1\n40 1\n40 1
        10 0\n20 0\n10 0\n20 8\n10 8\n20 8\n10 8\n20 0\n";
    let artwork = read("curve.dxf", &drawn(spline)).unwrap();
    let (width, height) = artwork.size();
    assert!((width - 8.0).abs() < 1e-9 && (height - 6.0).abs() < 1e-9);
    let inks = artwork.inks(&Placing::default()).unwrap();
    assert!(inks.len() > 10);
    let ends = inks.iter().map(|ink| match ink.shape {
        InkShape::Line { from, to } => (from, to),
        _ => panic!("{ink:?}"),
    });
    let ends: Vec<(Point, Point)> = ends.collect();
    assert!(ends.windows(2).all(|two| two[0].1 == two[1].0));
    assert_eq!(
        (ends[0].0, ends[ends.len() - 1].1),
        (at(0, 0), at(8 * MM, 0))
    );
    // Each is as wide as is asked for if the file does not say it.
    assert!(inks.iter().all(|ink| ink.width == 150_000));
}

#[test]
fn a_drawing_of_lines_can_be_filled() {
    let circle = |radius: f64| format!("0 CIRCLE\n8 0\n10 0\n20 0\n40 {radius}\n");
    let text = drawn(&[circle(5.0), circle(3.0), circle(1.0)].concat());
    let artwork = read("target.dxf", &text).unwrap();
    let outlined = artwork.inks(&Placing::default()).unwrap();
    assert_eq!(outlined.len(), 3);
    assert!(!is_filled(&outlined, at(0, 0)));
    let placing = Placing {
        fill: true,
        ..Placing::default()
    };
    let filled = artwork.inks(&placing).unwrap();
    let places = [0, 2, 4, 6].map(|x| is_filled(&filled, at(x * MM, 0)));
    assert_eq!(places, [true, false, true, false]);
}

#[test]
fn a_logo_keeps_its_holes_and_white_is_cut_out() {
    // A black disc with a white ring on it, in whose middle it is seen again.
    let inner = r##"
        <style>/* colors */ .dark { fill: #112233 } .light { fill: white }</style>
        <rect width="100" height="50" fill="#fff"/>
        <rect width="100" height="50" fill-opacity="0" fill="red"/>
        <g transform="translate(50 25)">
          <circle class="dark" r="20" clip-path="url(#cut)"/>
          <path class="light" fill-rule="evenodd"
            d="M-10-10h20v20h-20zM-5-5v10h10v-10z"/>
        </g>
        <text x="5" y="5">Nova</text>"##;
    let size = r#"width="50mm" height="25mm" viewBox="0 0 100 50""#;
    let artwork = read("logo.svg", &svg(size, inner)).unwrap();
    assert_eq!(artwork.size(), (50.0, 25.0));
    assert!(artwork.is_filled());
    assert_eq!(artwork.notes.len(), 2, "{:?}", artwork.notes);

    let inks = artwork.inks(&Placing::default()).unwrap();
    // From the middle to the right: disc, ring, disc and nothing.
    let places = [0, 4, 7, 11].map(|x| is_filled(&inks, at((25 + x) * MM, 12_500_000)));
    assert_eq!(places, [true, false, true, false]);
    assert_eq!(inks.len(), 2);
}

#[test]
fn what_is_only_white_is_drawn_too() {
    let text = svg("", r#"<path fill="white" d="M0 0H96V96z"/>"#);
    let artwork = read("light.svg", &text).unwrap();
    let inks = artwork.inks(&Placing::default()).unwrap();
    assert_eq!(inks.len(), 1);
    // Without a size, 96 steps are an inch.
    assert!((artwork.size().0 - 25.4).abs() < 1e-9);
}

#[test]
fn paths_are_read_as_programs_shorten_them() {
    let size = r#"width="100mm" height="100mm" viewBox="0 0 100 100""#;
    let look = r#"fill="none" stroke="black" stroke-width=".5""#;
    let of = |d: &str| {
        let text = svg(size, &format!(r#"<path {look} d="{d}"/>"#));
        read("path.svg", &text).unwrap()
    };
    // Half a circle, with the flags right before the next number.
    let arc = of("M10 50a20 20 0 0140 0");
    let inks = arc.inks(&Placing::default()).unwrap();
    let shape = InkShape::Arc {
        from: at(10 * MM, 50 * MM),
        over: at(30 * MM, 30 * MM),
        to: at(50 * MM, 50 * MM),
    };
    let width = 500_000;
    assert_eq!(inks, [Ink { shape, width }]);

    // Numbers without spaces, and spots that go on without a letter.
    let line = of("m1.5.5 2-1,3 4L10-1e1");
    assert_eq!(line.size(), (8.5, 13.5));
    // A smooth curve goes on as the one before ends.
    let wave = of("M0 50C0 30 20 30 20 50S40 70 40 50");
    let (width, height) = wave.size();
    assert!((width - 40.0).abs() < 1e-9 && (height - 30.0).abs() < 0.02);
    // A line without a length between two arcs, as some programs write it.
    let disc = of("M10 0A10 10 0 1 1 0 10H0A10 10 0 0 1 10 0z");
    let contours = disc.contours(&Placing::default()).unwrap();
    assert!(
        contours[0]
            .corners
            .iter()
            .all(|corner| corner.over.is_some())
    );
    // The larger part of a small circle that is made to fit.
    let grown = of("M10 10A1 1 0 1 1 30 10");
    assert!((grown.size().1 - 10.0).abs() < 1e-6);
}

#[test]
fn rounded_boxes_stay_round_and_ellipses_become_lines() {
    let size = r#"width="100mm" height="100mm" viewBox="0 0 100 100""#;
    let inner = r#"<rect x="10" y="10" width="40" height="20" rx="5"/>"#;
    let board = read("board.svg", &svg(size, inner)).unwrap();
    let contours = board.contours(&Placing::default()).unwrap();
    let round = contours[0]
        .corners
        .iter()
        .filter(|corner| corner.over.is_some());
    assert_eq!((contours[0].corners.len(), round.count()), (8, 4));

    let inner = format!(r#"<g transform="scale(2 1)">{inner}</g>"#);
    let wide = read("wide.svg", &svg(size, &inner)).unwrap();
    assert_eq!(wide.size(), (80.0, 20.0));
    let contours = wide.contours(&Placing::default()).unwrap();
    assert!(
        contours[0]
            .corners
            .iter()
            .all(|corner| corner.over.is_none())
    );
    assert!(contours[0].corners.len() > 40);
}

#[test]
fn what_is_for_the_back_is_mirrored() {
    let size = r#"width="100mm" height="100mm" viewBox="0 0 100 100""#;
    let inner = r#"<path d="M0 0H10L0 10z"/>"#;
    let artwork = read("corner.svg", &svg(size, inner)).unwrap();
    let placing = Placing {
        at: Some(at(5 * MM, 5 * MM)),
        is_mirrored: true,
        ..Placing::default()
    };
    let inks = artwork.inks(&placing).unwrap();
    let points = inks[0].shape.points();
    let corners = [(15, 5), (5, 5), (15, 15)].map(|(x, y)| at(x * MM, y * MM));
    assert_eq!(points, corners);
}

#[test]
fn layers_can_be_left_out() {
    let circle = |layer: &str, x: i64| format!("0 CIRCLE\n8 {layer}\n10 {x}\n20 0\n40 1\n");
    let text = drawn(&[circle("Edge", 0), circle("Sizes", 50)].concat());
    let artwork = read("two.dxf", &text).unwrap();
    assert_eq!(artwork.layers, ["Edge", "Sizes"]);
    let without = [1].into();
    assert_eq!(artwork.size(), (52.0, 2.0));
    assert_eq!(artwork.size_without(&without), (2.0, 2.0));
    let mut placing = Placing {
        without,
        ..Placing::default()
    };
    assert_eq!(artwork.contours(&placing).unwrap().len(), 1);
    placing.without = [0, 1].into();
    assert!(artwork.contours(&placing).is_err());
}

#[test]
fn many_lines_that_meet_in_one_place_are_no_trouble() {
    let star = (0..20_000).map(|ray| line((f64::from(ray), 9.0), (0.0, 0.0)));
    let artwork = read("star.dxf", &drawn(&star.collect::<String>())).unwrap();
    let start = std::time::Instant::now();
    assert!(artwork.contours(&Placing::default()).is_err());
    assert!(start.elapsed().as_secs() < 20);
}

#[test]
fn files_that_would_never_end_are_refused() {
    // Each block has ten of the next one, which would be 10^12 lines.
    let mut text = String::from("0 SECTION\n2 BLOCKS\n");
    for block in 0..12 {
        text += &format!("0 BLOCK\n2 B{block}\n10 0\n20 0\n");
        for _ in 0..10 {
            text += &format!("0 INSERT\n2 B{}\n10 0\n20 0\n", block + 1);
        }
        text += "0 ENDBLK\n";
    }
    text += "0 ENDSEC\n0 SECTION\n2 ENTITIES\n0 INSERT\n2 B0\n10 0\n20 0\n0 ENDSEC\n0 EOF";
    let message = read("bomb.dxf", &dxf(&text)).unwrap_err();
    assert!(message.contains("too often"), "{message}");

    // A block of nothing that is used in rows, again and again.
    let nothing = "0 TEXT\n8 0\n1 a\n".repeat(1_000);
    let text = format!(
        "0 SECTION\n2 BLOCKS\n0 BLOCK\n2 A\n{nothing}0 ENDBLK\n0 ENDSEC
        0 SECTION\n2 ENTITIES\n0 INSERT\n2 A\n70 9999\n71 9999\n0 ENDSEC\n0 EOF"
    );
    let message = read("rows.dxf", &dxf(&text)).unwrap_err();
    assert!(message.contains("too often"), "{message}");

    // Curves that would be of far more pieces than the file is long.
    let bend = "c1e6 1e6 -1e6 1e6 1 0".repeat(5_000);
    let text = svg("", &format!(r#"<path d="M0 0{bend}"/>"#));
    let artwork = read("curves.svg", &text).unwrap();
    let message = artwork.inks(&Placing::default()).unwrap_err();
    assert!(message.contains("too many"), "{message}");

    // Short names for long texts.
    let text = format!(
        "<!DOCTYPE svg [<!ENTITY a '{}'>]><svg>{}</svg>",
        "x".repeat(100_000),
        "&a;".repeat(10_000)
    );
    assert!(read("names.svg", &text).is_err());

    // A hidden line of many corners in a block that is used in rows.
    let corners = "0 VERTEX\n10 1\n20 1\n".repeat(1_000);
    let text = format!(
        "0 SECTION\n2 BLOCKS\n0 BLOCK\n2 A\n0 POLYLINE\n60 1\n{corners}0 SEQEND\n0 ENDBLK\n0 ENDSEC
        0 SECTION\n2 ENTITIES\n0 INSERT\n2 A\n70 9999\n71 9999\n0 ENDSEC\n0 EOF"
    );
    let message = read("corners.dxf", &dxf(&text)).unwrap_err();
    assert!(message.contains("too often"), "{message}");

    // The same with numbers that are long instead of many.
    let digits = "0".repeat(100_000);
    let text = format!(
        "0 SECTION\n2 BLOCKS\n0 BLOCK\n2 A\n0 CIRCLE\n60 1\n40 1.{digits}\n0 ENDBLK\n0 ENDSEC
        0 SECTION\n2 ENTITIES\n0 INSERT\n2 A\n70 9999\n71 9999\n0 ENDSEC\n0 EOF"
    );
    let message = read("digits.dxf", &dxf(&text)).unwrap_err();
    assert!(message.contains("too often"), "{message}");

    // A long name of a layer, which counts for all that is put on it.
    let name = "L".repeat(1_000_000);
    let nothing = "0 TEXT\n8 0\n".repeat(1_000);
    let text = format!(
        "0 SECTION\n2 BLOCKS\n0 BLOCK\n2 A\n{nothing}0 ENDBLK\n0 ENDSEC
        0 SECTION\n2 ENTITIES\n0 INSERT\n8 {name}\n2 A\n0 ENDSEC\n0 EOF"
    );
    let message = read("layer.dxf", &dxf(&text)).unwrap_err();
    assert!(message.contains("too often"), "{message}");

    // A long line that is hidden, and many remarks, both used often.
    let uses = r##"<use href="#a"/>"##.repeat(5_000);
    let long = format!(
        r#"<path id="a" visibility="hidden" d="M0 0{}"/>"#,
        "h1".repeat(20_000)
    );
    let remarks = format!(r#"<g id="a">{}</g>"#, "<!-- -->".repeat(2_000));
    let named = format!(r#"<style>g{{}}</style><{} id="a"/>"#, "x".repeat(40_000));
    let files = [
        ("long.svg", long),
        ("remarks.svg", remarks),
        ("named.svg", named),
    ];
    for (name, inner) in files {
        let message = read(name, &svg("", &(inner + &uses))).unwrap_err();
        assert!(message.contains("too often"), "{message}");
    }

    // A long style for many names, which is kept once.
    let names = ".a,".repeat(100_000);
    let style = format!("<style>{names}.b{{x:{}}}</style>", "y".repeat(1_000_000));
    let inner = format!(r#"{style}<path class="b" d="M0 0h9v9z"/>"#);
    assert!(read("style.svg", &svg("", &inner)).is_ok());

    // A group that is in itself.
    let inner = r##"<g id="a"><path d="M0 0h1"/><use href="#a"/></g>"##;
    let message = read("loop.svg", &svg("", inner)).unwrap_err();
    assert!(message.contains("too deep"), "{message}");
}

#[test]
fn what_is_no_drawing_is_told() {
    for (name, text, says) in [
        ("a.dxf", "hello\nworld\n", "not a DXF file"),
        ("a.dxf", "AutoCAD Binary DXF\r\n", "binary"),
        ("a.svg", "<html/>", "not an SVG file"),
        ("a.svg", "<svg", "root node"),
        ("a.png", "", "a .dxf or .svg file"),
        ("a.svg", "<svg/>", "nothing in it"),
        (
            "a.svg",
            r#"<svg><text>a</text></svg>"#,
            "convert it to paths",
        ),
        (
            "a.svg",
            r#"<svg><path d="M0 0L1e99 0"/></svg>"#,
            "larger than any",
        ),
    ] {
        let message = read(name, text).unwrap_err();
        assert!(message.contains(says), "{name}: {message}");
    }
    let nan = drawn("0 LINE\n8 0\n10 x\n20 0\n11 1\n21 1");
    assert!(read("a.dxf", &nan).is_err());

    // Too large for a board, or no size at all.
    let artwork = read("a.svg", &svg("", r#"<path d="M0 0H9V9z"/>"#)).unwrap();
    for scale in [1e9, 0.0, -1.0, f64::NAN, f64::INFINITY] {
        let placing = Placing {
            scale,
            ..Placing::default()
        };
        assert!(artwork.inks(&placing).is_err(), "{scale}");
        assert!(artwork.contours(&placing).is_err(), "{scale}");
    }
}
