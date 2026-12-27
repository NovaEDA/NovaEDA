//! The copper of a board: how zones are filled and what is connected.

use std::collections::BTreeSet;
use std::sync::Arc;

use nova_core::{
    Align, Area, Barred, Contour, Drawing, Footprint, Hatch, Hole, Id, Ink, InkShape, Joint,
    Keepout, Land, LandKind, LandShape, Layer, NetClass, Part, Plane, Point, Project, Side, Size,
    Sizes, Text, Track, Via, Zone, is_inside,
};
use nova_layout::{Air, Blob, Fill, Filler, Island, Links, Metal, Owner, fill, letters_on};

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

fn track(from: Point, to: Point, layer: Layer, name: &str) -> Track {
    Track {
        from,
        to,
        width: 250_000,
        layer,
        net: net(name),
    }
}

fn via(at: Point, name: &str) -> Via {
    Via {
        at,
        size: 600_000,
        drill: 300_000,
        net: net(name),
        ..Via::default()
    }
}

/// A zone of a net on the front between two corners.
fn zone(name: &str, from: Point, to: Point) -> Zone {
    Zone {
        net: net(name),
        layers: BTreeSet::from([Layer::Top]),
        contour: Contour::rectangle(from, to),
        clearance: 200_000,
        width: 250_000,
        ..Zone::default()
    }
}

/// A board of 20 by 20 millimeters with a zone of GND all over it, and a
/// footprint `TWO` with a pad `1` and a through pad `2`, 3 mm right of it.
fn project() -> Project {
    let mut project = Project::default();
    project.board.outline = Some(Contour::rectangle(t(0, 0), t(200, 200)));
    project
        .board
        .zones
        .insert(id(1), zone("GND", t(-10, -10), t(210, 210)));
    let land = |number: &str, kind, at, drill| Land {
        number: number.into(),
        kind,
        shape: LandShape::Rect,
        at,
        size: Size {
            width: MM,
            height: MM,
        },
        drill,
        ..Land::default()
    };
    let hole = Size {
        width: MM / 2,
        height: MM / 2,
    };
    project.libraries.footprints.push(Footprint {
        name: "TWO".into(),
        lands: vec![
            land("1", LandKind::Smd, t(0, 0), None),
            land("2", LandKind::Thru, t(30, 0), Some(hole)),
        ],
        ..Footprint::default()
    });
    project
}

fn part(at: Point, nets: [&str; 2]) -> Part {
    let nets = ["1", "2"].into_iter().zip(nets);
    Part {
        footprint: Some("TWO".into()),
        reference: "U1".into(),
        at,
        nets: nets.map(|(land, net)| (land.into(), net.into())).collect(),
        ..Part::default()
    }
}

fn filled(project: &Project) -> (Metal, Vec<Fill>) {
    let metal = Metal::new(project);
    let fills = fill(project, &metal);
    (metal, fills)
}

/// The only fill of a board with one zone on one layer.
fn only(project: &Project) -> Vec<Island> {
    let mut fills = filled(project).1;
    assert_eq!(fills.len(), 1);
    fills.remove(0).islands.to_vec()
}

fn is_on(islands: &[Island], point: Point) -> bool {
    let is_in = |line: &Vec<Point>| is_inside(point, line);
    (islands.iter()).any(|island| island.lines().filter(|line| is_in(line)).count() % 2 == 1)
}

/// How far a blob is from the copper of islands.
fn away(islands: &[Island], blob: &Blob) -> f64 {
    if is_on(islands, blob.core[0]) {
        return 0.0;
    }
    let lines = islands.iter().flat_map(Island::lines);
    let sides = lines.flat_map(|line| line.iter().zip(line.iter().cycle().skip(1)));
    sides
        .map(|(from, to)| Blob::line(*from, *to, 0).gap(blob).width)
        .fold(f64::INFINITY, f64::min)
}

/// Whether two numbers differ by at most 0.02 mm.
fn is_about(found: f64, wanted: i64) -> bool {
    (found - wanted as f64).abs() < 20_000.0
}

fn joined(project: &Project) -> (usize, Vec<Air>) {
    let (metal, fills) = filled(project);
    let links = Links::new(&metal, &fills);
    let groups: BTreeSet<u32> = (0..metal.copper.len()).map(|at| links.group(at)).collect();
    (groups.len(), links.air(&metal))
}

#[test]
fn a_zone_stays_on_the_board_and_away_from_other_nets() {
    let mut project = project();
    let board = &mut project.board;
    board.vias.insert(id(2), via(t(50, 50), "GND"));
    board
        .tracks
        .insert(id(3), track(t(100, 20), t(100, 100), Layer::Top, "A"));
    board
        .tracks
        .insert(id(4), track(t(20, 150), t(100, 150), Layer::Bottom, "A"));
    board
        .cuts
        .insert(id(5), Contour::rectangle(t(140, 140), t(160, 160)));
    board.holes.insert(
        id(6),
        Hole {
            at: t(150, 50),
            drill: Size {
                width: 3 * MM,
                height: 3 * MM,
            },
            ..Hole::default()
        },
    );
    board.rules.limits.hole_clearance = 400_000;
    board.rules.limits.edge_clearance = 500_000;
    let islands = only(&project);
    assert_eq!((islands.len(), islands[0].holes.len()), (1, 3));
    let track = Blob::line(t(100, 20), t(100, 100), 250_000);
    assert!(is_about(away(&islands, &track), 200_000));
    assert!(is_about(
        away(&islands, &Blob::dot(t(150, 50), 1_500_000)),
        400_000
    ));
    assert!(is_about(
        away(&islands, &Blob::line(t(0, 0), t(200, 0), 0)),
        500_000
    ));
    let cut = Blob::polygon(vec![t(140, 140), t(160, 140), t(160, 160), t(140, 160)]);
    assert!(is_about(away(&islands, &cut), 500_000));
    // The one on the back is of no concern, and the via is covered.
    assert!(is_on(&islands, t(50, 150)) && is_on(&islands, t(50, 50)));

    // The class of either net can want more, and so can the zone.
    project.board.rules.classes.push(NetClass {
        name: "wide".into(),
        nets: vec!["A*".into()],
        sizes: Sizes {
            clearance: 800_000,
            ..Sizes::default()
        },
    });
    assert!(is_about(away(&only(&project), &track), 800_000));
    let zone = project.board.zones.get_mut(&id(1)).unwrap();
    zone.clearance = MM;
    assert!(is_about(away(&only(&project), &track), MM));
}

#[test]
fn copper_is_not_narrower_than_the_zone_says() {
    let mut project = project();
    let board = &mut project.board;
    board.vias.insert(id(2), via(t(20, 100), "GND"));
    board.vias.insert(id(3), via(t(180, 100), "GND"));
    // Between two walls 0.95 mm apart there is room for 0.55 mm of copper.
    let walls = [
        (t(80, -20), t(80, 94)),
        (t(80, 94), t(120, 94)),
        (t(80, 220), t(80, 106)),
        (t(80, 106), t(120, 106)),
    ];
    for (number, (from, to)) in walls.into_iter().enumerate() {
        let wall = track(from, to, Layer::Top, "A");
        board.tracks.insert(id(10 + number as u128), wall);
    }
    assert_eq!(only(&project).len(), 1);
    project.board.zones.get_mut(&id(1)).unwrap().width = 700_000;
    assert_eq!(only(&project).len(), 2);
}

#[test]
fn copper_that_is_connected_to_nothing_is_left_out() {
    let mut project = project();
    let board = &mut project.board;
    board
        .tracks
        .insert(id(2), track(t(100, -20), t(100, 220), Layer::Top, "A"));
    assert_eq!(only(&project).len(), 0);
    project.board.vias.insert(id(3), via(t(50, 50), "GND"));
    let islands = only(&project);
    assert_eq!(islands.len(), 1);
    assert!(is_on(&islands, t(20, 20)) && !is_on(&islands, t(150, 50)));
    // A zone without a net is for heat or looks.
    project.board.zones.get_mut(&id(1)).unwrap().net = None;
    assert_eq!(only(&project).len(), 2);
}

#[test]
fn lands_are_joined_as_the_zone_says() {
    let mut project = project();
    project
        .board
        .parts
        .insert(id(2), part(t(50, 50), ["GND", "GND"]));
    let islands = only(&project);
    assert!(islands[0].holes.is_empty());

    let set = |project: &mut Project, joint| {
        project.board.zones.get_mut(&id(1)).unwrap().joint = joint;
    };
    let bridges = Joint::Thermal {
        gap: 300_000,
        spoke: 400_000,
    };
    for (turn, side) in [(0, Side::Top), (30_000, Side::Top), (30_000, Side::Bottom)] {
        let placed = project.board.parts.get_mut(&id(2)).unwrap();
        (placed.turn, placed.side) = (turn, side);
        let zone = project.board.zones.get_mut(&id(1)).unwrap();
        zone.layers = BTreeSet::from([side.into()]);
        set(&mut project, bridges);
        let islands = only(&project);
        // Four openings are left around each of the two.
        assert_eq!(
            (islands.len(), islands[0].holes.len()),
            (1, 8),
            "{turn} {side:?}"
        );
        assert_eq!(joined(&project).0, 1);
        set(&mut project, Joint::Apart);
        assert_eq!(only(&project).len(), 0);
    }

    // A bridge that would come too near to another net is not made.
    set(&mut project, bridges);
    let placed = project.board.parts.get_mut(&id(2)).unwrap();
    (placed.turn, placed.side) = (0, Side::Top);
    project.board.zones.get_mut(&id(1)).unwrap().layers = BTreeSet::from([Layer::Top]);
    let above = track(t(40, 41), t(60, 41), Layer::Top, "A");
    project.board.tracks.insert(id(3), above.clone());
    let islands = only(&project);
    let copper = Blob::line(above.from, above.to, above.width);
    assert!(away(&islands, &copper) >= 199_000.0);
    assert!(is_on(&islands, t(43, 50)) && !is_on(&islands, t(50, 44)));
}

/// Lines of 0.4 mm that are 0.8 mm apart.
fn hatch(turn: u32) -> Option<Hatch> {
    let (width, gap) = (400_000, 800_000);
    Some(Hatch { width, gap, turn })
}

#[test]
fn a_zone_can_be_filled_with_lines() {
    let mut project = project();
    let board = &mut project.board;
    board.vias.insert(id(2), via(t(18, 18), "GND"));
    board.vias.insert(id(3), via(t(102, 102), "A"));
    let whole = only(&project);
    let size = |islands: &[Island]| islands.iter().map(Island::size).sum::<f64>();
    let set = |project: &mut Project, hatch| {
        project.board.zones.get_mut(&id(1)).unwrap().hatch = hatch;
    };
    for turn in [0, 30_000, 45_000] {
        set(&mut project, hatch(turn));
        let lines = only(&project);
        assert_eq!(lines.len(), 1, "{turn}");
        // Two thirds of each way are open, but not close to the edge.
        let part = size(&lines) / size(&whole);
        assert!((5.0 / 9.0..0.7).contains(&part), "{turn} {part}");
        // The via is covered, and there is a line around the other one.
        assert!(is_on(&lines, t(18, 18)));
        for (x, y) in [(4, 0), (0, 4), (-4, 0), (0, -4)] {
            let beside = t(102 + 2 * x, 102 + 2 * y);
            assert!(is_on(&lines, beside), "{turn} {beside:?}");
        }
        let blob = Blob::dot(t(102, 102), 300_000);
        assert!(is_about(away(&lines, &blob), 200_000));
    }
    set(&mut project, hatch(0));
    let lines = only(&project);
    // The columns begin at the origin of the board.
    let middle = |column: i64, row: i64| t(column * 12 + 6, row * 12 + 6);
    assert!(!is_on(&lines, middle(5, 3)) && !is_on(&lines, middle(6, 3)));
    assert!(is_on(&lines, t(6 * 12, 3 * 12 + 6)));

    // They are not narrower than the zone says, and not too many.
    let zone = project.board.zones.get_mut(&id(1)).unwrap();
    zone.width = 600_000;
    let wide = only(&project);
    assert!(size(&wide) > size(&lines) * 1.1);
    let zone = project.board.zones.get_mut(&id(1)).unwrap();
    zone.width = 1;
    let (width, gap) = (1, 1_000);
    zone.hatch = Some(Hatch {
        width,
        gap,
        turn: 0,
    });
    assert!(size(&only(&project)) >= size(&whole));
}

#[test]
fn vias_far_larger_than_a_zone_do_not_hold_it_up() {
    let mut project = project();
    let zone = project.board.zones.get_mut(&id(1)).unwrap();
    zone.contour = Contour::rectangle(t(50, 50), t(60, 60));
    zone.width = 1;
    let fine = Hatch {
        width: 5_000,
        gap: 5_000,
        turn: 45_000,
    };
    // One is over all of the openings, and many are too much to look at.
    for count in [1, 200] {
        for number in 0..count {
            let large = Via {
                size: 100_000 * MM,
                ..via(t(55, 55), "GND")
            };
            project.board.vias.insert(id(10 + number), large);
        }
        let [whole, lines] = [None, Some(fine)].map(|hatch| {
            project.board.zones.get_mut(&id(1)).unwrap().hatch = hatch;
            let islands = only(&project);
            assert_eq!(islands.len(), 1);
            islands[0].size()
        });
        assert!((lines / whole - 1.0).abs() < 0.001, "{count}");
    }
}

#[test]
fn lines_connect_what_a_whole_zone_does() {
    let mut seed = 7u64;
    let mut roll = move |from: i64, to: i64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        from + (seed >> 33) as i64 % (to - from)
    };
    for round in 0..60 {
        let mut project = project();
        let board = &mut project.board;
        for number in 0..12 {
            let at = t(roll(10, 190), roll(10, 190));
            let name = ["GND", "GND", "A"][number % 3];
            let number = number as u128;
            board.vias.insert(id(100 + number), via(at, name));
            let to = t(roll(10, 190), roll(10, 190));
            if number.is_multiple_of(4) {
                let track = track(at, to, Layer::Top, "A");
                board.tracks.insert(id(200 + number), track);
            }
            let turn = roll(0, 8) as u32 * 45_000;
            let part = Part {
                turn,
                ..part(to, ["GND", "A"])
            };
            board.parts.insert(id(300 + number), part);
        }
        let zone = board.zones.get_mut(&id(1)).unwrap();
        zone.joint = [
            Joint::Solid,
            Joint::Thermal {
                gap: 300_000,
                spoke: 400_000,
            },
        ][round % 2];
        let whole = joined(&project).0;
        let zone = project.board.zones.get_mut(&id(1)).unwrap();
        // The openings are wider than a via and the lines around it.
        zone.hatch = Some(Hatch {
            width: 250_000,
            gap: roll(5, 30) * 100_000,
            turn: roll(0, 90) as u32 * 1_000,
        });
        assert_eq!(joined(&project).0, whole, "{round}");
    }
}

#[test]
fn zones_and_areas_to_keep_out_of_are_told_apart() {
    let mut project = project();
    let board = &mut project.board;
    board.vias.insert(id(2), via(t(20, 20), "GND"));
    board.vias.insert(id(3), via(t(150, 150), "VCC"));
    let mut inner = zone("VCC", t(120, 120), t(180, 180));
    inner.rank = 1;
    board.zones.insert(id(4), inner);
    board.keepouts.insert(
        id(5),
        Keepout {
            contour: Contour::rectangle(t(20, 120), t(60, 160)),
            layers: BTreeSet::from([Layer::Top]),
            barred: BTreeSet::from([Barred::Fill]),
            ..Keepout::default()
        },
    );
    let fills = filled(&project).1;
    let of = |zone: u128| {
        &fills
            .iter()
            .find(|fill| fill.zone == id(zone))
            .unwrap()
            .islands
    };
    assert!(is_on(of(4), t(121, 150)) && !is_on(of(1), t(150, 150)));
    let edge = Blob::line(t(120, 125), t(120, 175), 0);
    let apart = away(of(1), &edge);
    assert!((199_000.0..212_000.0).contains(&apart), "{apart}");
    assert!(!is_on(of(1), t(22, 122)) && is_on(of(1), t(18, 140)));

    // Without a rank the one that comes first is filled first.
    project.board.zones.get_mut(&id(4)).unwrap().rank = 0;
    let fills = filled(&project).1;
    let of = |zone: u128| {
        &fills
            .iter()
            .find(|fill| fill.zone == id(zone))
            .unwrap()
            .islands
    };
    assert!(is_on(of(1), t(121, 150)) && !is_on(of(4), t(121, 150)));
}

#[test]
fn what_touches_on_a_layer_is_connected() {
    let mut project = project();
    project.board.zones.clear();
    let board = &mut project.board;
    board.parts.insert(id(2), part(t(50, 50), ["A", "B"]));
    board.parts.insert(id(3), part(t(50, 150), ["A", "B"]));
    let (groups, air) = joined(&project);
    assert_eq!(groups, 4);
    assert_eq!(air.len(), 2);
    assert_eq!((air[0].from, air[0].to), (t(50, 50), t(50, 150)));
    assert_eq!(air[0].from_owner, Owner::Land(id(2), 0));

    // On the back it reaches the through pads but not the others.
    for (number, x) in [(4, 50), (5, 80)] {
        let line = track(t(x, 50), t(x, 150), Layer::Bottom, ["A", "B"][number - 4]);
        project.board.tracks.insert(id(number as u128), line);
    }
    let (groups, air) = joined(&project);
    assert_eq!(groups, 4);
    let nets: Vec<u32> = air.iter().map(|air| air.net).collect();
    assert_eq!((air.len(), nets[0] == nets[1]), (2, true));
    // The nearest places are joined, here a pad and the end of the track.
    assert!(air.iter().all(|air| air.from == air.to));

    // Vias take it to the front.
    for (number, y) in [(6, 50), (7, 150)] {
        project.board.vias.insert(id(number), via(t(50, y), "A"));
    }
    assert_eq!(joined(&project), (2, Vec::new()));
    // Something of another net in between connects nothing.
    project.board.tracks.get_mut(&id(5)).unwrap().net = net("C");
    let (_, air) = joined(&project);
    assert_eq!(air.len(), 1);
}

#[test]
fn zones_connect_what_they_cover() {
    let mut project = project();
    let board = &mut project.board;
    board.parts.insert(id(2), part(t(50, 50), ["GND", "B"]));
    board.parts.insert(id(3), part(t(50, 150), ["GND", "B"]));
    assert_eq!(joined(&project).1.len(), 1);
    // Two zones of one net side by side are one.
    project
        .board
        .zones
        .insert(id(1), zone("GND", t(0, 0), t(200, 100)));
    project
        .board
        .zones
        .insert(id(4), zone("GND", t(0, 99), t(200, 200)));
    assert_eq!(joined(&project).1.len(), 1);
    project
        .board
        .zones
        .insert(id(4), zone("GND", t(0, 101), t(200, 200)));
    assert_eq!(joined(&project).1.len(), 2);
}

#[test]
fn a_hole_in_a_zone_stays_without_copper() {
    let mut project = project();
    project.board.vias.insert(id(2), via(t(20, 20), "GND"));
    let zone = project.board.zones.get_mut(&id(1)).unwrap();
    zone.contour = Contour::rectangle(t(10, 10), t(190, 190));
    zone.contour.cut_out(&Contour::circle(t(100, 100), 3 * MM));
    let islands = only(&project);
    assert_eq!((islands.len(), islands[0].holes.len()), (1, 1));
    assert!(!is_on(&islands, t(100, 100)));
    // The way to the hole and back leaves no gap.
    let size = 18.0 * 18.0 - 9.0 * std::f64::consts::PI;
    assert!((islands[0].size() / 1e12 - size).abs() < 0.1);
}

#[test]
fn a_text_takes_its_place_on_every_layer() {
    for (layer, side) in [(Layer::Top, Side::Top), (Layer::Bottom, Side::Bottom)] {
        for turn in [0, 90_000] {
            let mut project = Project::default();
            let text = Text {
                text: "Layer".into(),
                at: t(50, 50),
                align: Align::Left,
                size: MM,
                turn,
            };
            let drawing = Drawing {
                plane: Plane::Copper(layer),
                net: None,
                ink: Ink {
                    shape: InkShape::Text(text.clone()),
                    width: MM / 5,
                },
            };
            project.board.drawings.insert(id(1), drawing);
            let metal = Metal::new(&project);
            let points = letters_on(&text, side).into_iter().flatten();
            let letters = Area::around(points).unwrap();
            let [copper] = &metal.copper[..] else {
                panic!("{:?}", metal.copper);
            };
            let area = copper.blob.area();
            let ends = |area: Area| [area.from.x, area.from.y, area.to.x, area.to.y];
            for (own, wanted) in ends(area).into_iter().zip(ends(letters)) {
                assert!((own - wanted).abs() <= MM / 10 + 2, "{layer:?} {turn}");
            }
        }
    }
}

#[test]
fn a_filler_gives_what_filling_anew_does() {
    let mut project = project();
    let board = &mut project.board;
    board.vias.insert(id(2), via(t(20, 20), "GND"));
    board.vias.insert(id(3), via(t(150, 150), "VCC"));
    let mut inner = zone("VCC", t(120, 120), t(180, 180));
    inner.rank = 1;
    board.zones.insert(id(4), inner);
    let mut filler = Filler::default();
    let mut fill_again = |project: &Project| {
        let metal = Metal::new(project);
        let fills = filler.fill(project, &metal);
        assert_eq!(fills, fill(project, &metal));
        let of = |zone| fills.iter().find(|fill| fill.zone == zone).unwrap();
        [id(1), id(4)].map(|zone| Arc::clone(&of(zone).islands))
    };
    let [outer, inner] = fill_again(&project);
    // Only the zone around it is filled again.
    let corner = track(t(30, 170), t(60, 170), Layer::Top, "A");
    project.board.tracks.insert(id(5), corner);
    let [next_outer, next_inner] = fill_again(&project);
    assert!(next_outer != outer && Arc::ptr_eq(&next_inner, &inner));
    // The outer one goes around the inner one, and so changes with it.
    project.board.zones.get_mut(&id(4)).unwrap().contour =
        Contour::rectangle(t(130, 120), t(180, 180));
    let [last_outer, last_inner] = fill_again(&project);
    assert!(last_outer != next_outer && last_inner != next_inner);
    project.board.zones.clear();
    assert!(filler.fill(&project, &Metal::new(&project)).is_empty());
}

#[test]
fn a_board_without_layers_or_sizes_is_no_problem() {
    let mut project = project();
    project.board.outline = None;
    let zone = project.board.zones.get_mut(&id(1)).unwrap();
    zone.width = 0;
    zone.net = None;
    assert_eq!(only(&project).len(), 1);
    // A layer that the board does not have.
    let zone = project.board.zones.get_mut(&id(1)).unwrap();
    zone.layers = BTreeSet::from([Layer::Inner(3)]);
    assert!(filled(&project).1.is_empty());
    project.board.zones.get_mut(&id(1)).unwrap().contour = Contour::default();
    assert!(filled(&project).1.is_empty());
}
