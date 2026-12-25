//! What a board is made from: its pictures, their files, and what is read from
//! those again.

#[path = "common/full.rs"]
mod full;

use full::{MM, id, is_near_edge, is_there, net, project, t};
use nova_core::{Area, Contour, Corner, Layer, Point, Project, Side};
use nova_layout::fab::{
    Content, Fabrication, Form, Plot, PlotKind, Sheet, pack, read_plot, unpack,
};

/// The file whose name ends like this.
fn file<'f>(files: &'f [(String, String)], end: &str) -> &'f str {
    let mut found = files.iter().filter(|(name, _)| name.ends_with(end));
    let (_, text) = found.next().unwrap_or_else(|| panic!("no file {end}"));
    text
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

#[test]
fn what_a_file_draws_is_put_together() {
    let text = "%FSLAX46Y46*%\n%MOMM*%\n%ADD10C,2*%\n%ADD11C,1*%\nD10*\nX0Y0D02*\nX4000000D01*\n\
        X0Y0D03*\n%LPC*%\nD11*\nX0Y0D03*\n%LPD*%\nD10*\nX9000000Y0D03*\nM02*\n";
    let plot = read_plot("a.gtl", text).unwrap();
    let islands = plot.islands().unwrap();
    assert_eq!(islands.len(), 2, "{islands:?}");
    let holes: usize = islands.iter().map(|island| island.holes.len()).sum();
    assert_eq!(holes, 1);
    let mut widths: Vec<i64> = (islands.iter())
        .map(|island| {
            let across = island.outline.iter().map(|point| point.x);
            (across.clone().max().unwrap() - across.min().unwrap()) / 10_000
        })
        .collect();
    widths.sort_unstable();
    assert_eq!(widths, [200, 600]);
}
