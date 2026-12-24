//! What a board is made from: its pictures, their files, and what is read from
//! those again.

use std::collections::BTreeSet;

use nova_core::{
    Align, Area, Caption, Contour, Corner, Drawing, Footprint, Hole, Id, Ink, InkShape, Land,
    LandKind, LandShape, Layer, Part, Plane, Point, Project, Side, Size, Text, Track, Via, Zone,
};
use nova_layout::fab::{
    Content, Fabrication, Form, Plot, PlotKind, Sheet, pack, read_plot, unpack,
};

const MM: i64 = 1_000_000;

/// A point so many tenths of a millimeter from the origin.
fn t(x: i64, y: i64) -> Point {
    Point {
        x: x * MM / 10,
        y: y * MM / 10,
    }
}

fn id(number: u128) -> Id {
    Id::from_u128(number)
}

fn net(name: &str) -> Option<String> {
    Some(name.to_string())
}

fn land(number: &str, kind: LandKind, shape: LandShape, at: Point) -> Land {
    Land {
        number: number.into(),
        kind,
        shape,
        at,
        size: Size {
            width: MM,
            height: 6 * MM / 10,
        },
        ..Land::default()
    }
}

/// A board of four layers with something of every kind on it.
fn project() -> Project {
    let mut round = land("2", LandKind::Smd, LandShape::Rect, t(20, 0));
    round.corner = MM / 5;
    let mut thru = land("A,1", LandKind::Thru, LandShape::Oval, t(0, 30));
    thru.size.width = 2 * MM;
    thru.drill = Some(Size {
        width: 12 * MM / 10,
        height: 3 * MM / 10,
    });
    let mut odd = land("3", LandKind::Smd, LandShape::Polygon, t(20, 30));
    odd.outline = Contour::polygon([t(-6, -6), t(6, -6), t(0, 0), t(6, 6), t(-6, 6)]);
    let footprint = Footprint {
        name: "ODD".into(),
        lands: vec![
            land("1", LandKind::Smd, LandShape::Rect, t(0, 0)),
            round,
            thru,
            odd,
            land("4", LandKind::Back, LandShape::Circle, t(0, -20)),
        ],
        holes: vec![Hole {
            at: t(20, -20),
            drill: Size {
                width: MM,
                height: MM,
            },
            ..Hole::default()
        }],
        ink: vec![Ink {
            shape: InkShape::Line {
                from: t(-10, 0),
                to: t(30, 0),
            },
            width: MM / 5,
        }],
        ..Footprint::default()
    };
    let mut project = Project::default();
    project.libraries.footprints.push(footprint);
    let board = &mut project.board;
    board.layers = 4;
    board.rules.limits.mask = MM / 20;
    board.rules.making.paste = MM / 25;
    let mut outline = Contour::rectangle(t(0, 0), t(300, 200));
    outline.corners[0].over = Some(t(150, -20));
    board.outline = Some(outline);
    board.cuts.insert(id(90), Contour::circle(t(270, 100), MM));
    for (number, at, turn, side) in [
        (1, t(50, 50), 0, Side::Top),
        (2, t(120, 60), 30_000, Side::Top),
        (3, t(60, 130), 90_000, Side::Bottom),
    ] {
        let part = Part {
            symbol: Some(id(100 + number)),
            footprint: net("ODD"),
            reference: format!("U{number}"),
            at,
            turn,
            side,
            caption: Some(Caption {
                at: t(5, -40),
                size: MM,
                turn: 0,
            }),
            nets: [("1", "GND"), ("A,1", "IN*OUT")]
                .map(|(land, net)| (land.to_string(), net.to_string()))
                .into(),
        };
        board.parts.insert(id(number), part);
    }
    let track = Track {
        from: t(50, 50),
        to: t(120, 90),
        width: MM / 4,
        layer: Layer::Top,
        net: net("GND"),
    };
    board.tracks.insert(id(10), track);
    let via = |at, from, to| Via {
        at,
        size: 6 * MM / 10,
        drill: 3 * MM / 10,
        from,
        to,
        net: net("GND"),
    };
    board
        .vias
        .insert(id(20), via(t(120, 90), Layer::Top, Layer::Bottom));
    board
        .vias
        .insert(id(21), via(t(150, 90), Layer::Top, Layer::Inner(1)));
    board
        .vias
        .insert(id(22), via(t(160, 90), Layer::Inner(1), Layer::Inner(2)));
    let zone = Zone {
        net: net("GND"),
        layers: BTreeSet::from([Layer::Top, Layer::Inner(1)]),
        contour: Contour::rectangle(t(5, 5), t(290, 195)),
        clearance: 200_000,
        width: 250_000,
        ..Zone::default()
    };
    board.zones.insert(id(30), zone);
    let hole = Hole {
        at: t(200, 150),
        drill: Size {
            width: 3 * MM,
            height: 3 * MM,
        },
        ..Hole::default()
    };
    board.holes.insert(id(40), hole);
    let text = |says: &str, at| {
        InkShape::Text(Text {
            text: says.into(),
            at,
            align: Align::Left,
            size: MM,
            turn: 0,
        })
    };
    let filled = InkShape::Polygon {
        contour: Contour::rectangle(t(200, 20), t(240, 40)),
        filled: true,
    };
    let drawings = [
        (Plane::Ink(Side::Top), text("Rev 1", t(180, 60))),
        (Plane::Ink(Side::Bottom), text("Back", t(180, 60))),
        (Plane::Copper(Layer::Bottom), text("Cu", t(180, 90))),
        (Plane::Ink(Side::Top), filled),
        (Plane::Note, text("Note", t(180, 120))),
    ];
    for (number, (plane, shape)) in drawings.into_iter().enumerate() {
        let drawing = Drawing {
            plane,
            net: None,
            ink: Ink {
                shape,
                width: MM / 5,
            },
        };
        board.drawings.insert(id(50 + number as u128), drawing);
    }
    project
}

/// The file whose name ends like this.
fn file<'f>(files: &'f [(String, String)], end: &str) -> &'f str {
    let mut found = files.iter().filter(|(name, _)| name.ends_with(end));
    let (_, text) = found.next().unwrap_or_else(|| panic!("no file {end}"));
    text
}

/// Whether there is something at a point, as the last piece there says.
fn is_there(plot: &[(bool, &Form)], point: Point) -> bool {
    let mut over = plot.iter().rev().filter(|(_, form)| form.has(point));
    over.next().is_some_and(|(is_clear, _)| !is_clear)
}

/// How far a point is from every edge, at least.
fn is_near_edge(plot: &[(bool, &Form)], point: Point) -> bool {
    let is = is_there(plot, point);
    let around = [
        (-1, 0),
        (1, 0),
        (0, -1),
        (0, 1),
        (-1, -1),
        (1, 1),
        (-1, 1),
        (1, -1),
    ];
    around.iter().any(|(x, y)| {
        let beside = Point {
            x: point.x + x * 6_000,
            y: point.y + y * 6_000,
        };
        is_there(plot, beside) != is
    })
}

/// Whether a file is a picture or about holes, and not a list.
fn is_drawn(content: Content) -> bool {
    matches!(content, Content::Sheet(_) | Content::Holes)
}

#[test]
fn what_is_read_from_the_files_is_what_was_drawn() {
    let project = project();
    let fab = Fabrication::new(&project);
    let sheets: Vec<Sheet> = fab.pictures.iter().map(|picture| picture.sheet).collect();
    let copper = [Layer::Top, Layer::Inner(1), Layer::Inner(2), Layer::Bottom];
    let mut wanted: Vec<Sheet> = copper.map(Sheet::Copper).to_vec();
    for of in [Sheet::Mask, Sheet::Paste, Sheet::Ink] {
        wanted.extend([of(Side::Top), of(Side::Bottom)]);
    }
    wanted.push(Sheet::Edge);
    assert_eq!(sheets, wanted);
    let files = fab.files("demo", is_drawn);
    for (picture, (name, text)) in fab.pictures.iter().zip(&files) {
        let plot = read_plot(name, text).unwrap();
        assert_eq!(plot.kind, PlotKind::Sheet(picture.sheet), "{name}");
        assert_eq!(plot.notes, [] as [&str; 0], "{name}");
        let own: Vec<(bool, &Form)> = (picture.pieces.iter())
            .map(|piece| (piece.is_clear, &piece.form))
            .collect();
        let read: Vec<(bool, &Form)> = (plot.pieces.iter())
            .map(|piece| (piece.is_clear, &piece.form))
            .collect();
        let mut on = 0;
        for x in (-100_000..30_500_000).step_by(170_003) {
            for y in (-2_500_000..20_500_000).step_by(130_007) {
                let point = Point { x, y };
                let is = is_there(&own, point);
                on += usize::from(is);
                assert!(
                    is_there(&read, point) == is || is_near_edge(&own, point),
                    "{name}: {point:?} is {is}"
                );
            }
        }
        assert!(on > 3, "{name}: {on}");
    }
}

#[test]
fn pads_are_open_and_have_paste_on_their_side() {
    let project = project();
    let fab = Fabrication::new(&project);
    let has = |sheet: Sheet, point: Point| {
        let picture = fab.pictures.iter().find(|own| own.sheet == sheet).unwrap();
        let pieces: Vec<_> = (picture.pieces.iter())
            .map(|piece| (piece.is_clear, &piece.form))
            .collect();
        is_there(&pieces, point)
    };
    let (top, bottom) = (Side::Top, Side::Bottom);
    // The first pad of U1 is 1 mm wide, and the mask 0.05 mm wider on each side.
    let beside = |point: Point, x: i64| Point {
        x: point.x + x,
        ..point
    };
    let pad = t(50, 50);
    assert!(has(Sheet::Mask(top), beside(pad, 540_000)));
    assert!(!has(Sheet::Mask(top), beside(pad, 560_000)));
    assert!(!has(Sheet::Mask(bottom), pad));
    assert!(has(Sheet::Paste(top), beside(pad, 450_000)));
    assert!(!has(Sheet::Paste(top), beside(pad, 470_000)));
    // So is the paste of a pad of any form.
    let odd = t(70, 80);
    assert!(has(Sheet::Paste(top), beside(odd, -550_000)));
    assert!(!has(Sheet::Paste(top), beside(odd, -570_000)));
    // One with a hole is open on both sides and gets none.
    let thru = t(50, 80);
    assert!(has(Sheet::Mask(top), thru) && has(Sheet::Mask(bottom), thru));
    assert!(!has(Sheet::Paste(top), thru) && !has(Sheet::Paste(bottom), thru));
    // That on the other side of the part.
    let back = t(50, 30);
    assert!(has(Sheet::Mask(bottom), back) && has(Sheet::Paste(bottom), back));
    assert!(!has(Sheet::Mask(top), back));
    // Holes are open, vias only if it is said.
    assert!(has(Sheet::Mask(top), t(200, 150)));
    assert!(!has(Sheet::Mask(top), t(120, 90)));
    // Nothing is printed on pads.
    assert!(has(Sheet::Ink(top), t(60, 50)) && !has(Sheet::Ink(top), pad));

    let mut open = project.clone();
    open.board.rules.making.open_vias = true;
    let fab = Fabrication::new(&open);
    let mask = |side: Side| {
        let sheet = Sheet::Mask(side);
        let picture = fab.pictures.iter().find(|own| own.sheet == sheet).unwrap();
        let has = |at: Point| picture.pieces.iter().any(|piece| piece.form.has(at));
        [t(120, 90), t(150, 90), t(160, 90)].map(has)
    };
    assert_eq!(mask(top), [true, true, false]);
    assert_eq!(mask(bottom), [true, false, false]);
}

#[test]
fn a_gerber_file_says_what_is_on_it() {
    let files = Fabrication::new(&project()).files("demo", is_drawn);
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    let wanted = [
        "demo-copper-top.gtl",
        "demo-copper-inner1.g1",
        "demo-copper-inner2.g2",
        "demo-copper-bottom.gbl",
        "demo-mask-top.gts",
        "demo-mask-bottom.gbs",
        "demo-paste-top.gtp",
        "demo-paste-bottom.gbp",
        "demo-print-top.gto",
        "demo-print-bottom.gbo",
        "demo-outline.gko",
        "demo-plated.drl",
        "demo-plated-1-2.drl",
        "demo-plated-2-3.drl",
        "demo-unplated.drl",
    ];
    assert_eq!(names, wanted);

    let top = file(&files, ".gtl");
    for part in [
        "%TF.GenerationSoftware,Nova,Nova Layout,",
        "%TF.SameCoordinates,Original*%\n",
        "%TF.Part,Single*%\n",
        "%TF.FileFunction,Copper,L1,Top*%\n",
        "%TF.FilePolarity,Positive*%\n",
        "%FSLAX46Y46*%\n%MOMM*%\n",
        "%TA.AperFunction,ComponentPad*%\n",
        "%TA.AperFunction,SMDPad,CuDef*%\n",
        "%TA.AperFunction,ViaPad*%\n",
        "%TA.AperFunction,Conductor*%\n",
        "R,1X0.6*%\n",
        "C,0.25*%\n",
        "O,2X0.6*%\n",
        "%TO.N,GND*%\n",
        "%TO.P,U1,1*%\n",
        // What means something in the file itself is written by its number.
        "%TO.P,U1,A\\u002C1*%\n",
        "%TO.N,IN\\u002AOUT*%\n",
        "G36*\n",
        "X5000000Y-5000000D03*\n",
        "X5000000Y-5000000D02*\nX12000000Y-9000000D01*\n",
    ] {
        assert!(top.contains(part), "{part}");
    }
    assert!(top.ends_with("M02*\n"));
    assert!(file(&files, ".g1").contains("%TF.FileFunction,Copper,L2,Inr*%\n"));
    assert!(file(&files, ".gbl").contains("%TF.FileFunction,Copper,L4,Bot*%\n"));
    let mask = file(&files, ".gts");
    assert!(mask.contains("%TF.FileFunction,Soldermask,Top*%\n%TF.FilePolarity,Negative*%\n"));
    assert!(file(&files, ".gbp").contains("%TF.FileFunction,Paste,Bot*%\n"));
    let print = file(&files, ".gto");
    assert!(print.contains("%TF.FileFunction,Legend,Top*%\n"));
    // What is printed first, and then what is taken away at the pads.
    assert_eq!(print.matches("%LPC*%\n").count(), 1);
    let edge = file(&files, ".gko");
    assert!(edge.contains("%TF.FileFunction,Profile,NP*%\n"));
    // The upper side leads over a point above it, to the right.
    assert!(edge.contains("G75*\n") && edge.contains("G02*\nX30000000Y0I15000000J-"));
    // Nothing changes from one time to the next.
    assert_eq!(files, Fabrication::new(&project()).files("demo", is_drawn));
}

#[test]
fn a_drill_file_lists_its_tools_and_places() {
    let files = Fabrication::new(&project()).files("demo", is_drawn);
    let plated = file(&files, "-plated.drl");
    for part in [
        "M48\n",
        "; #@! TF.FileFunction,Plated,1,4,PTH\n",
        "FMAT,2\nMETRIC\n",
        "; #@! TA.AperFunction,Plated,PTH,ViaDrill\nT1C0.300\n",
        "; #@! TA.AperFunction,Plated,PTH,ComponentDrill\nT2C0.300\n",
        "%\nG90\nG05\nT1\nX12.0Y-9.0\nT2\n",
        // A slot is milled from end to end.
        "G00X4.55Y-8.0\nM15\nG01X5.45Y-8.0\nM16\nG05\n",
    ] {
        assert!(plated.contains(part), "{part}\n{plated}");
    }
    assert!(plated.ends_with("T0\nM30\n"));
    let blind = file(&files, "-1-2.drl");
    assert!(blind.contains("; #@! TF.FileFunction,Plated,1,2,Blind\n"));
    assert!(blind.contains("X15.0Y-9.0\n"));
    let buried = file(&files, "-2-3.drl");
    assert!(buried.contains("; #@! TF.FileFunction,Plated,2,3,Buried\n"));
    let unplated = file(&files, "-unplated.drl");
    assert!(unplated.contains("; #@! TF.FileFunction,NonPlated,1,4,NPTH\n"));
    assert!(unplated.contains("T1C1.000\n") && unplated.contains("T2C3.000\n"));

    let read = |end: &str| read_plot(end, file(&files, end)).unwrap();
    let Plot { kind, pieces, .. } = read("-plated.drl");
    let through = PlotKind::Drill {
        is_plated: Some(true),
        span: Some((1, 4)),
    };
    assert_eq!((kind, pieces.len()), (through, 4));
    let slot = pieces
        .iter()
        .find(|piece| piece.form.has(t(50, 80)))
        .unwrap();
    assert!(slot.form.has(t(55, 80)) && !slot.form.has(t(57, 80)));
    let area = |end: &str| {
        let plot = read(end);
        let areas = plot.pieces.iter().filter_map(|piece| piece.form.area());
        Area::around(areas.flat_map(|area| [area.from, area.to])).unwrap()
    };
    let dot = |at: Point, radius: i64| Area {
        from: Point {
            x: at.x - radius,
            y: at.y - radius,
        },
        to: Point {
            x: at.x + radius,
            y: at.y + radius,
        },
    };
    assert_eq!(area("-1-2.drl"), dot(t(150, 90), 150_000));
}

#[test]
fn what_cannot_be_made_is_said() {
    let mut project = project();
    project.board.outline = None;
    project.board.cuts.clear();
    let part = project.board.parts.get_mut(&id(1)).unwrap();
    part.footprint = net("GONE");
    part.reference = "U\u{4e00}".into();
    let fab = Fabrication::new(&project);
    let notes = fab.notes.join("\n");
    for note in ["no outline", "footprint GONE", "\"U\u{4e00}\""] {
        assert!(notes.contains(note), "{notes}");
    }
    assert!(
        fab.files("a", is_drawn)
            .iter()
            .all(|(name, _)| !name.contains("outline"))
    );
    // Nothing at all is no problem.
    let project = Project::default();
    let empty = Fabrication::new(&project);
    assert!(
        empty
            .files("a", is_drawn)
            .iter()
            .all(|(_, text)| text.ends_with("M02*\n"))
    );
}

/// The pieces of a Gerber file with this in it.
fn gerber(body: &str) -> Plot {
    let text = format!("%FSLAX24Y24*%\n%MOIN*%\n{body}\nM02*\n");
    read_plot("a.gbr", &text).unwrap()
}

fn has(plot: &Plot, x: f64, y: f64) -> bool {
    let pieces: Vec<_> = (plot.pieces.iter())
        .map(|piece| (piece.is_clear, &piece.form))
        .collect();
    let inch = |value: f64| (value * 25_400_000.0).round() as i64;
    let point = Point {
        x: inch(x),
        y: -inch(y),
    };
    is_there(&pieces, point)
}

#[test]
fn gerber_files_of_others_are_read() {
    // Coordinates that stay as they are, and commands without a new one.
    let plot = gerber("%ADD10C,0.1*%\nG54D10*\nG01X10000Y10000D02*\nX20000D01*\nY20000*\nD03*");
    assert!(has(&plot, 1.5, 1.0) && has(&plot, 2.0, 1.5) && !has(&plot, 1.5, 1.5));
    assert!(has(&plot, 2.0, 2.04) && !has(&plot, 2.0, 2.06));

    // A pad with a hole, one of a polygon, and one that is taken away.
    let plot = gerber(
        "%ADD10R,0.2X0.1X0.05*%%ADD11P,0.2X4*%\nD10*\nX0Y0D03*\nD11*\nX10000D03*\n%LPC*%X10000D03*",
    );
    assert!(has(&plot, 0.09, 0.0) && !has(&plot, 0.0, 0.0) && !has(&plot, 0.0, 0.06));
    assert!(!has(&plot, 1.0, 0.0));
    let plot = gerber("%ADD11P,0.2X4*%\nD11*\nX10000Y0D03*");
    assert!(has(&plot, 1.09, 0.0) && !has(&plot, 1.06, 0.06));

    // Macros with sums, variables, turns and what is taken away.
    let plot = gerber(
        "%AMBOX*0 A box with a hole*$3=$1x0.5*21,1,$1,$2+0.1,0,0,90*1,0,$3,0,0*%\n\
         %ADD12BOX,0.2X0.3*%\nD12*\nX0Y0D03*",
    );
    assert!(has(&plot, 0.19, 0.09) && !has(&plot, 0.0, 0.11) && !has(&plot, 0.04, 0.0));
    let plot = gerber(
        "%AMTHERM*7,0,0,0.4,0.2,0.05,0*%%AMTRI*4,1,3,0,0,0.2,0,0,0.2,0,0,0*%\n\
         %ADD12THERM*%%ADD13TRI*%\nD12*\nX0Y0D03*\nD13*\nX10000D03*",
    );
    assert!(has(&plot, 0.11, 0.11) && !has(&plot, 0.15, 0.0) && !has(&plot, 0.0, 0.0));
    assert!(has(&plot, 1.05, 0.05) && !has(&plot, 1.15, 0.15));

    // Arcs in one quarter, and a whole circle.
    let plot = gerber("%ADD10C,0.02*%D10*\nG74*\nX10000Y0D02*\nG03X0Y10000I10000J0D01*");
    assert!(has(&plot, 0.707, 0.707) && !has(&plot, -0.707, 0.707));
    let plot = gerber("%ADD10C,0.02*%D10*\nG75*\nX10000Y0D02*\nG02X10000Y0I-10000J0D01*");
    assert!(has(&plot, -0.707, 0.707) && has(&plot, 0.0, -1.0) && !has(&plot, 0.0, 0.0));

    // Areas, one after the other, with a round side.
    let plot = gerber(
        "G36*\nG01X0Y0D02*\nX10000D01*\nG75*G03X0Y0I-5000J0D01*\nG01X20000Y0D02*\nX30000D01*\nY10000D01*\nX20000Y0D01*\nG37*",
    );
    assert!(has(&plot, 0.5, 0.4) && !has(&plot, 0.5, 0.6) && !has(&plot, 1.5, 0.1));
    assert!(has(&plot, 2.9, 0.5));

    // Something again and again, in rows and columns.
    let plot = gerber("%ADD10C,0.1*%D10*\n%SRX3Y2I1.0J0.5*%\nX0Y0D03*\n%SR*%\nX0Y-10000D03*");
    assert_eq!(plot.pieces.len(), 7);
    assert!(has(&plot, 2.0, 0.5) && has(&plot, 0.0, -1.0));

    // A block of its own, turned.
    let plot = gerber("%ADD10C,0.1*%\n%ABD20*%D10*\nX10000Y0D03*\n%AB*%\nD20*\n%LR90*%\nX0Y0D03*");
    assert!(has(&plot, 0.0, 1.0) && !has(&plot, 1.0, 0.0));

    // Relative numbers with their zeros at the end, in millimeters.
    let text = "%FSTIX33Y33*%\n%MOMM*%\n%ADD10C,1*%\nD10*\nX001Y0D03*\nX001D03*\nM02*\n";
    let plot = read_plot("a.gbr", text).unwrap();
    let places: Vec<i64> = (plot.pieces.iter())
        .map(|piece| piece.form.area().unwrap().from.x)
        .collect();
    assert_eq!(places, [500_000, 1_500_000]);
}

#[test]
fn drill_files_of_others_are_read() {
    let read = |text: &str| read_plot("a.drl", text).unwrap();
    let places = |plot: &Plot| -> Vec<(i64, i64, i64)> {
        let pieces = plot.pieces.iter().map(|piece| {
            let area = piece.form.area().unwrap();
            let middle = |a: i64, b: i64| (a + b) / 2;
            (
                middle(area.from.x, area.to.x),
                middle(area.from.y, area.to.y),
                area.to.y - area.from.y,
            )
        });
        pieces.collect()
    };
    let plot = read("M48\nINCH,TZ\nT01C0.0400\n%\nT01\nX010000Y-005000\nX+015000\nM30\n");
    let inch = 25_400_000;
    let wanted = [
        (inch, inch / 2, inch / 25),
        (inch * 3 / 2, inch / 2, inch / 25),
    ];
    assert_eq!(places(&plot), wanted);
    let plot = read("M48\nINCH,LZ\nT01C0.0400\n%\nT01\nX01Y005\nM30\n");
    assert_eq!(places(&plot), [(inch, -inch / 2, inch / 25)]);
    let plot = read(
        "M48\nMETRIC,LZ\n;FILE_FORMAT=4:4\n;TYPE=NON_PLATED\nT1F00S00C1.0\n%\nG05\nG90\nT1\nX0010Y0020\nR02X001\nM30\n",
    );
    let mm = |x: i64, y: i64| (x * MM, y * MM, MM);
    assert_eq!(places(&plot), [mm(10, -20), mm(20, -20), mm(30, -20)]);
    let unplated = PlotKind::Drill {
        is_plated: Some(false),
        span: None,
    };
    assert_eq!(plot.kind, unplated);
    let plot = read("M48\nMETRIC\nT1C1.0\n%\nT1\nX1.0Y0.0G85X5.0Y0.0\nM30\n");
    assert!(plot.pieces[0].form.has(t(30, 0)) && plot.pieces.len() == 1);
}

#[test]
fn files_that_make_no_sense_are_refused() {
    for (text, why) in [
        ("", "neither"),
        ("hello", "neither"),
        ("%FSLAX24Y24*%\nD10*\nX0Y0D03*\nM02*", "D10"),
        ("%FSLAX24Y24*%\n%ADD10BOX*%\nM02*", "BOX"),
        ("%FSLAX24Y24*%\n%ADD10C,x*%\nM02*", "ADD10C,x"),
        ("%ADD10C,1*%\nD10*\nX0Y0D03*\nM02*", "how its numbers"),
        ("%FSLAX24Y24*%\n%AMA*1,1,(1*%%ADD10A*%\nM02*", "1,1,(1"),
        (
            "%FSLAX24Y24*%\n%ADD10C,1*%D10*%SRX99999Y99999I1J1*%X0Y0D03*%SR*%M02*",
            "too much",
        ),
        ("M48\nMETRIC\n%\nT7\nX1.0Y1.0\nM30", "T7"),
    ] {
        let error = read_plot("a", text).unwrap_err().to_string();
        assert!(error.contains(why), "{text}: {error}");
    }
}

#[test]
fn files_are_packed_into_one() {
    let long = "Nova ".repeat(5_000);
    let files = [
        ("a/one.txt".to_string(), b"one".to_vec()),
        ("two.txt".to_string(), long.clone().into_bytes()),
        ("empty".to_string(), Vec::new()),
    ];
    let packed = pack(&files);
    assert!(packed.starts_with(b"PK\x03\x04") && packed.len() < 1_000);
    assert_eq!(unpack(&packed).unwrap(), files);
    assert_eq!(pack(&files), packed);
    assert!(unpack(b"PK\x03\x04 no").is_err() && unpack(b"").is_err());
    let mut broken = packed.clone();
    broken[40] ^= 1;
    assert!(unpack(&broken).is_err());
}

#[test]
fn corners_are_kept_round() {
    let mut project = Project::default();
    let mut outline = Contour::rectangle(t(0, 0), t(100, 100));
    let half = Point {
        x: 10_707_107,
        y: 0,
    };
    outline.corners.insert(
        1,
        Corner {
            at: t(100, 0),
            over: Some(half),
        },
    );
    outline.corners[2].at = t(110, 10);
    project.board.outline = Some(outline);
    let files = Fabrication::new(&project).files("a", is_drawn);
    assert_eq!(file(&files, ".gko").matches("G02*").count(), 1);
}

#[test]
fn a_small_file_cannot_ask_for_too_much() {
    let head = "%FSLAX46Y46*%\n%MOMM*%\n%ADD10C,0.1*%\nD10*\n";
    // Nothing, however often it is repeated, is nothing.
    let nothing = "%SRX4000000000Y4000000000I0J0*%\n%SR*%\nM02*\n";
    let plot = read_plot("a.gtl", &format!("{head}{nothing}")).unwrap();
    assert!(plot.pieces.is_empty());

    // Each tool is ten times the one before it.
    let mut text = head.to_string();
    let mut before = 10;
    for tool in 11..40 {
        text += &format!("%ABD{tool}*%\nD{before}*\n");
        text += &"X0Y0D03*\n".repeat(10);
        text += "%AB*%\n";
        before = tool;
    }
    let error = read_plot("a.gtl", &(text + "M02*\n")).unwrap_err();
    assert!(error.what.contains("too much"), "{error}");

    // Many tools that are each below the limit.
    let mut text = format!("{head}%ABD11*%\nD10*\n");
    text += &"X0Y0D03*\n".repeat(1000);
    text += "%AB*%\n%ABD12*%\nD11*\n";
    text += &"X0Y0D03*\n".repeat(1000);
    text += "%AB*%\n";
    for tool in 13..60 {
        text += &format!("%ABD{tool}*%\nD12*\nX0Y0D03*\n%AB*%\n");
    }
    let error = read_plot("a.gtl", &(text + "M02*\n")).unwrap_err();
    assert!(error.what.contains("too much"), "{error}");

    // None of something, but very often.
    for count in ["X4000000000Y0", "X0Y4000000000"] {
        let own = format!("%SR{count}I0J0*%\nX0Y0D03*\n%SR*%\nM02*\n");
        let error = read_plot("a.gtl", &format!("{head}{own}")).unwrap_err();
        assert!(error.what.contains(count), "{error}");
    }

    // A form with holes that is made again and again.
    let mut text = format!("{head}%AMRINGS*");
    for number in 0..400 {
        text += &format!("1,1,1.0,{number},0*1,0,0.5,{number},0*");
    }
    text += "%\n";
    for tool in 11..2000 {
        text += &format!("%ADD{tool}RINGS*%\n");
    }
    let error = read_plot("a.gtl", &(text + "M02*\n")).unwrap_err();
    assert!(error.what.contains("too much"), "{error}");

    // One line without an end, of which every way is a whole turn.
    let mut text = format!("{head}G75*\nG02*\nX0Y0D02*\n");
    text += &"X0Y0I900000000J0D01*\n".repeat(200_000);
    let error = read_plot("a.gtl", &(text + "M02*\n")).unwrap_err();
    assert!(error.what.contains("too much"), "{error}");

    for count in ["9223372036854775807", "4611686018427387904", "1e300"] {
        let own = format!("%AMBOX*4,1,{count},0,0,1,0,1,1,0,0,0*%\n%ADD11BOX*%\nM02*\n");
        let error = read_plot("a.gtl", &format!("{head}{own}")).unwrap_err();
        assert!(error.what.contains("BOX"), "{error}");
    }
}

#[test]
fn the_files_that_are_wanted_are_made() {
    let project = project();
    let fab = Fabrication::new(&project);
    let names = |is_wanted: &dyn Fn(Content) -> bool| -> Vec<String> {
        let files = fab.files("demo", is_wanted).into_iter();
        files.map(|(name, _)| name).collect()
    };
    let top = Content::Sheet(Sheet::Copper(Layer::Top));
    assert_eq!(names(&|content| content == top), ["demo-copper-top.gtl"]);
    let lists = names(&|content| !is_drawn(content));
    assert_eq!(lists, ["demo-bom.csv", "demo-positions.csv"]);
    assert_eq!(names(&|_| true).len(), names(&is_drawn).len() + 2);
    assert_eq!(fab.contents().first(), Some(&top));

    // As in the Gerber files `y` grows upward.
    let files = fab.files("demo", |content| content == Content::Positions);
    let line = files[0].1.lines().find(|line| line.starts_with("U1"));
    let at = project
        .board
        .parts
        .values()
        .find(|part| part.reference == "U1");
    let up = at.unwrap().at.y / -1_000_000;
    assert!(line.unwrap().contains(&format!(",{up},")), "{line:?}");
}

#[test]
fn the_name_of_a_project_does_not_lead_to_another_folder() {
    let project = project();
    let fab = Fabrication::new(&project);
    for (name, start) in [
        ("../../etc/x", "______etc_x-"),
        ("a b\\c:d", "a b_c_d-"),
        ("", "board-"),
        ("..", "__-"),
    ] {
        for (file, _) in fab.files(name, |_| true) {
            assert!(file.starts_with(start), "{file}");
        }
    }
}
