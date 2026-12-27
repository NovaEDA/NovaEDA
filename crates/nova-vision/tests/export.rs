//! The board as a STEP file, as it is read again.

mod common;

use std::collections::{BTreeSet, HashSet};
use std::f32::consts::PI;
use std::time::SystemTime;

use common::project;
use nova_core::{Contour, Corner, Hole, Id, Land, LandKind, Point, Project, Side, Size, Via};
use nova_layout::{StepBoard, StepOptions, board_step};
use nova_vision::{Mesh, Model};

const MM: i64 = 1_000_000;

fn at(x: i64, y: i64) -> Point {
    Point {
        x: x * MM / 10,
        y: y * MM / 10,
    }
}

fn hole(at: Point, width: i64, height: i64) -> Hole {
    let (width, height) = (width * MM / 10, height * MM / 10);
    Hole {
        at,
        drill: Size { width, height },
        ..Hole::default()
    }
}

fn step(project: &Project, options: StepOptions, models: &[(String, Vec<u8>)]) -> StepBoard {
    let made = SystemTime::UNIX_EPOCH;
    let model_of = |name: &str| (name == "R" && !models.is_empty()).then_some(0);
    board_step(project, &BTreeSet::new(), options, made, models, model_of).unwrap()
}

/// Reads a file, all of whose faces have to be there and whose records have to
/// be known.
fn read(board: &StepBoard) -> Mesh {
    let lines = board.text.lines().filter(|line| line.starts_with('#'));
    let mut known = HashSet::new();
    let mut named = HashSet::new();
    for line in lines {
        let (number, record) = line.split_once('=').unwrap();
        assert!(known.insert(number.to_string()), "{number} is there twice");
        for part in record.split('#').skip(1) {
            let digits = part.find(|sign: char| !sign.is_ascii_digit()).unwrap();
            named.insert(format!("#{}", &part[..digits]));
        }
    }
    assert!(named.is_subset(&known));
    let model = Model::read("board.step", board.text.as_bytes()).unwrap();
    assert_eq!(model.left_out, 0);
    model.mesh
}

/// How much is inside of a surface. It is only right if there is no gap in it
/// and if it faces outward everywhere.
fn volume(mesh: &Mesh) -> f32 {
    let origin = mesh.corners[0].place;
    let pieces = mesh.triangles.iter().map(|corners| {
        let corners = corners.map(|corner| mesh.corners[corner as usize]);
        let [a, b, c] = corners.map(|corner| {
            let [x, y, z] = corner.place;
            [x - origin[0], y - origin[1], z - origin[2]]
        });
        let cross = |a: [f32; 3], b: [f32; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let dot = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
        dot(a, cross(b, c)) / 6.0
    });
    pieces.sum()
}

fn assert_near(value: f32, wanted: f32, by: f32) {
    assert!((value - wanted).abs() <= by, "{value} and not {wanted}");
}

fn assert_bounds(mesh: &Mesh, from: [f32; 3], to: [f32; 3]) {
    let bounds = mesh.bounds().unwrap();
    let pairs = bounds.from.iter().zip(from);
    for (value, wanted) in pairs.chain(bounds.to.iter().zip(to)) {
        assert!((value - wanted).abs() < 2e-3, "{bounds:?}");
    }
}

/// A model of 2 mm by 1 mm that is half as high, beside its origin.
fn brick() -> (String, Vec<u8>) {
    let mut project = Project {
        name: "It's a \u{b5} \\ brick".into(),
        ..Project::default()
    };
    project.board.outline = Some(Contour::rectangle(at(0, 0), at(20, -10)));
    project.board.rules.making.thickness = MM / 2;
    let brick = step(&project, StepOptions::default(), &[]);
    ("brick.step".into(), brick.text.into_bytes())
}

#[test]
fn a_board_is_where_the_design_has_it_and_as_thick() {
    let board = step(&project(), StepOptions::default(), &[]);
    let mesh = read(&board);
    // Up is more, as in Gerber files.
    assert_bounds(&mesh, [100.0, -120.0, 0.0], [140.0, -100.0, 1.6]);
    assert_near(volume(&mesh), (800.0 - PI * 4.0) * 1.6, 0.2);
    let options = StepOptions {
        is_centered: true,
        ..StepOptions::default()
    };
    let mesh = read(&step(&project(), options, &[]));
    assert_bounds(&mesh, [-20.0, -10.0, 0.0], [20.0, 10.0, 1.6]);
}

#[test]
fn round_edges_and_holes_are_round() {
    let mut project = project();
    let round = |x, y, over: Option<(i64, i64)>| Corner {
        at: at(x, y),
        over: over.map(|(x, y)| at(x, y)),
    };
    // One corner is round, and there is a round bite into the lower edge.
    project.board.outline = Some(Contour {
        corners: vec![
            round(0, 0, None),
            round(300, 0, Some((370, 30))),
            round(400, 100, None),
            round(400, 200, None),
            round(250, 200, Some((200, 150))),
            round(150, 200, None),
            round(0, 200, None),
        ],
    });
    project.board.holes = [
        hole(at(100, 100), 20, 20),
        hole(at(200, 60), 60, 20),
        hole(at(300, 100), 10, 40),
    ]
    .into_iter()
    .enumerate()
    .map(|(number, hole)| (Id::from_u128(number as u128), hole))
    .collect();
    let round = Contour::circle(at(60, 60), 2 * MM);
    project.board.cuts.insert(Id::from_u128(9), round);
    let board = step(&project, StepOptions::default(), &[]);
    let count = |what: &str| board.text.matches(what).count();
    // Two of the outline, one of the round hole, two each of the long ones and
    // two halves of the cut.
    assert_eq!(count("=CYLINDRICAL_SURFACE("), 2 + 1 + 4 + 2);
    assert_eq!(count("=PLANE("), 2 + 5 + 4);
    assert_eq!(count("=MANIFOLD_SOLID_BREP("), 1);
    let mesh = read(&board);
    assert_bounds(&mesh, [0.0, -20.0, 0.0], [40.0, 0.0, 1.6]);
    let arc = nova_core::Arc::through(at(300, 0), at(370, 30), at(400, 100)).unwrap();
    let (radius, sweep) = (arc.radius as f32 / 1e6, arc.sweep as f32);
    let outside = 50.0 - radius * radius * (sweep - sweep.sin()) / 2.0;
    let holes = PI + (8.0 + PI) + (3.0 + PI / 4.0) + PI * 4.0;
    let size = 800.0 - outside - PI * 25.0 / 2.0 - holes;
    // The mesh is made of straight pieces.
    assert_near(volume(&mesh), size * 1.6, 1.5);
}

#[test]
fn holes_that_meet_the_edge_or_each_other_are_cut_out_all_the_same() {
    let mut project = project();
    let board = &mut project.board;
    board.outline = Some(Contour::rectangle(at(0, 0), at(200, 100)));
    // Half of one is outside. Two others overlap by half of their width.
    board.holes = [
        hole(at(100, 0), 20, 20),
        hole(at(50, 50), 20, 20),
        hole(at(60, 50), 20, 20),
        hole(at(150, 50), 20, 20),
    ]
    .into_iter()
    .enumerate()
    .map(|(number, hole)| (Id::from_u128(number as u128), hole))
    .collect();
    let step = step(&project, StepOptions::default(), &[]);
    // Only the one that is by itself stays as it was.
    assert_eq!(step.text.matches("=CYLINDRICAL_SURFACE(").count(), 1);
    let common = 2.0 * (PI / 3.0) - 3.0_f32.sqrt() / 2.0;
    let size = 200.0 - PI / 2.0 - (2.0 * PI - common) - PI;
    assert_near(volume(&read(&step)), size * 1.6, 0.1);
}

#[test]
fn a_board_can_have_several_pieces() {
    let mut project = project();
    let board = &mut project.board;
    board.holes.clear();
    board.outline = Some(Contour::rectangle(at(0, 0), at(100, 100)));
    let more = [
        // A window, with a piece in it, and a piece beside it all.
        Contour::rectangle(at(20, 20), at(80, 80)),
        Contour::rectangle(at(40, 40), at(60, 60)),
        Contour::rectangle(at(200, 0), at(250, 100)),
    ];
    let more = more.into_iter().enumerate();
    board.cuts = more
        .map(|(number, contour)| (Id::from_u128(number as u128), contour))
        .collect();
    let step = step(&project, StepOptions::default(), &[]);
    assert_eq!(step.text.matches("=MANIFOLD_SOLID_BREP(").count(), 3);
    let size = 100.0 - 36.0 + 4.0 + 50.0;
    assert_near(volume(&read(&step)), size * 1.6, 0.01);
}

#[test]
fn vias_are_not_there_and_holes_of_lands_are() {
    let mut project = project();
    let board = &mut project.board;
    board.holes.clear();
    let via = Via {
        at: at(1050, 1050),
        ..Via::default()
    };
    board.vias.insert(Id::from_u128(50), via);
    let step = |project: &Project| step(project, StepOptions::default(), &[]);
    let without = step(&project).text;
    assert_eq!(without.matches("=CYLINDRICAL_SURFACE(").count(), 0);
    let size = Size {
        width: MM,
        height: MM,
    };
    project.libraries.footprints[0].lands.push(Land {
        number: "3".into(),
        kind: LandKind::Thru,
        size,
        drill: Some(size),
        ..Land::default()
    });
    // One in each of the two parts.
    let with = step(&project).text;
    assert_eq!(with.matches("=CYLINDRICAL_SURFACE(").count(), 2);
}

#[test]
fn parts_have_their_model_on_their_side_and_turned() {
    let mut project = project();
    let board = &mut project.board;
    board.holes.clear();
    let models = [brick()];
    let with = |project: &Project| step(project, StepOptions::default(), &models);
    let both = with(&project);
    assert_eq!((both.parts, &both.notes), (2, &Vec::new()));
    // The model is there once for all, beside the board.
    assert_eq!(both.text.matches("=MANIFOLD_SOLID_BREP(").count(), 2);
    assert!(both.text.contains("'It''s a \\X2\\00B5\\X0\\ \\\\ brick'"));
    let mesh = read(&both);
    assert_bounds(&mesh, [100.0, -120.0, -0.5], [140.0, -100.0, 2.1]);
    assert_near(volume(&mesh), 800.0 * 1.6 + 2.0, 0.05);

    // Each by itself, with nothing else that high or low.
    let part = |side: Side| {
        let mut project = project.clone();
        let is_there = |part: &nova_core::Part| part.side == side;
        project.board.parts.retain(|_, part| is_there(part));
        let mesh = read(&with(&project));
        let is_away = |[_, _, z]: [f32; 3]| !(-0.01..1.61).contains(&z);
        let places = mesh.corners.iter().map(|corner| corner.place);
        let places: Vec<_> = places.filter(|place| is_away(*place)).collect();
        nova_vision::Bounds::around(places).unwrap()
    };
    // At 110, 105 and turned to the left by a quarter: what is to the right of
    // the origin of the model is above it, and what is above is to the left.
    let front = part(Side::Top);
    assert_eq!(front.from.map(f32::round), [109.0, -105.0, 2.0]);
    assert_eq!(front.to.map(f32::round), [110.0, -103.0, 2.0]);
    // At 130, 115 on the back: mirrored as it is seen from the front.
    let back = part(Side::Bottom);
    assert_eq!(back.from.map(f32::round), [128.0, -115.0, -1.0]);
    assert_eq!(back.to.map(f32::round), [130.0, -114.0, -1.0]);
}

#[test]
fn parts_without_a_model_are_left_out_or_boxes() {
    let project = project();
    let without = step(&project, StepOptions::default(), &[]);
    assert_eq!(without.parts, 0);
    assert_eq!(
        without.notes,
        ["Parts without a STEP model are left out: R1, R2"]
    );
    assert_bounds(&read(&without), [100.0, -120.0, 0.0], [140.0, -100.0, 1.6]);
    let options = StepOptions {
        with_boxes: true,
        ..StepOptions::default()
    };
    let with = step(&project, options, &[]);
    assert_eq!((with.parts, with.notes.len()), (2, 1));
    // One box for both, of 5 mm by 2 mm and 0.8 mm high.
    assert_eq!(with.text.matches("=MANIFOLD_SOLID_BREP(").count(), 2);
    let mesh = read(&with);
    assert_bounds(&mesh, [100.0, -120.0, -0.8], [140.0, -100.0, 2.4]);
    assert_near(
        volume(&mesh),
        (800.0 - PI * 4.0) * 1.6 + 2.0 * 5.0 * 2.0 * 0.8,
        0.2,
    );
}

#[test]
fn parts_that_are_left_out_are_not_there() {
    let project = project();
    let left_out = BTreeSet::from([Id::from_u128(1)]);
    let (options, made) = (StepOptions::default(), SystemTime::UNIX_EPOCH);
    let models = [brick()];
    let step = board_step(&project, &left_out, options, made, &models, |_| Some(0)).unwrap();
    assert_eq!(step.parts, 1);
    assert!(!step.text.contains("'R1'") && step.text.contains("'R2'"));
}

#[test]
fn a_file_that_is_no_model_is_told_about() {
    let project = project();
    let good = String::from_utf8(brick().1).unwrap();
    for (text, wanted) in [
        ("solid part".to_string(), "this is not a STEP file"),
        (
            "ISO-10303-21;DATA;#1=A();".into(),
            "there is no product in it",
        ),
        ("ISO-10303-21;DATA;#1='".into(), "there is no product in it"),
        // One whose shape has nothing in it.
        (
            good.replace("=SHAPE_REPRESENTATION('',(", "=SHAPE_REPRESENTATION('',$,("),
            "",
        ),
        (
            good.replace("=SHAPE_REPRESENTATION('',(", "=SHAPE_REPRESENTATION('',"),
            "it has no shape that can be put on a board",
        ),
    ] {
        let models = [("a.step".to_string(), text.into_bytes())];
        let step = step(&project, StepOptions::default(), &models);
        if wanted.is_empty() {
            continue;
        }
        assert_eq!(step.notes[0], format!("a.step: {wanted}"));
        assert_eq!(step.parts, 0);
        read(&step);
    }
}

#[test]
fn records_that_are_of_no_use_are_not_taken_over() {
    let (name, text) = brick();
    let text = String::from_utf8(text).unwrap();
    let mut lines = text.lines();
    let product = lines.find(|line| line.contains("=PRODUCT(")).unwrap();
    let (product, _) = product.split_once('=').unwrap();
    let more = format!(
        "DATA;\n#90001 = PERSON('a;b','#1',$,$,$,$); /* #2=GONE(); */\n\
         #90002 = SHAPE_REPRESENTATION_RELATIONSHIP('','',#90003,#90003);\n\
         #90004 = PRODUCT_RELATED_PRODUCT_CATEGORY ( 'caf~ /* ', 'x''y;' , ( {product} ) );"
    );
    let mut bytes = text.replace("DATA;\n", &more).into_bytes();
    // Older than Unicode.
    let place = bytes.iter().position(|byte| *byte == b'~').unwrap();
    bytes[place] = 0xe9;
    let step = step(&project(), StepOptions::default(), &[(name, bytes)]);
    for gone in ["PERSON", "GONE", "=SHAPE_REPRESENTATION_RELATIONSHIP"] {
        assert!(!step.text.contains(gone), "{gone}");
    }
    let wanted = "=PRODUCT_RELATED_PRODUCT_CATEGORY('caf\\X2\\00E9\\X0\\ /* ','x''y;',(#";
    assert!(step.text.contains(wanted));
    assert_eq!(step.parts, 2);
    read(&step);
}

#[test]
fn a_footprint_that_no_library_has_is_told_about() {
    let mut project = project();
    project.libraries.footprints.clear();
    let step = step(&project, StepOptions::default(), &[brick()]);
    assert_eq!(step.notes, ["No library has the footprint R of R1, R2"]);
    assert_eq!(step.parts, 0);
}

#[test]
fn a_board_needs_an_outline() {
    let mut project = project();
    project.board.outline = None;
    let (options, made) = (StepOptions::default(), SystemTime::UNIX_EPOCH);
    let made = board_step(&project, &BTreeSet::new(), options, made, &[], |_| None);
    assert_eq!(made, Err("The board has no outline".to_string()));
}
