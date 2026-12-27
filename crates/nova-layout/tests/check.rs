//! What the check of a board finds, rule by rule.

use std::collections::{BTreeMap, BTreeSet};

use nova_core::{
    Barred, Caption, Contour, Drawing, FIRST_SHEET, Footprint, Found, Hole, Id, Ink, InkShape,
    Joint, Keepout, Land, LandKind, LandShape, Layer, Level, NetClass, Part, PlacedSymbol, Plane,
    Point, Project, Side, Size, Sizes, Text, Track, Via, Zone, distance,
};
use nova_layout::{BoardEditor, BoardItem, Fault, Rule, drc, drc_exception, review_drc};

const MM: i64 = 1_000_000;

/// A point in hundredths of a millimeter.
fn at(x: i64, y: i64) -> Point {
    Point {
        x: x * MM / 100,
        y: y * MM / 100,
    }
}

fn id(number: u128) -> Id {
    Id::from_u128(number)
}

fn item(number: u128) -> BoardItem {
    BoardItem::Object(id(number))
}

fn square(size: i64) -> Size {
    Size {
        width: size,
        height: size,
    }
}

fn net(name: &str) -> Option<String> {
    (!name.is_empty()).then(|| name.to_string())
}

/// A track that is 0.2 mm wide.
fn track(from: Point, to: Point, name: &str) -> Track {
    Track {
        from,
        to,
        width: MM / 5,
        layer: Layer::Top,
        net: net(name),
    }
}

/// A via of 0.6 mm with a hole of 0.3 mm.
fn via(at: Point, name: &str) -> Via {
    Via {
        at,
        size: 3 * MM / 5,
        drill: 3 * MM / 10,
        net: net(name),
        ..Via::default()
    }
}

fn zone(from: Point, to: Point, name: &str) -> Zone {
    Zone {
        net: net(name),
        layers: BTreeSet::from([Layer::Top]),
        contour: Contour::rectangle(from, to),
        clearance: MM / 5,
        width: MM / 4,
        ..Zone::default()
    }
}

fn keepout(from: Point, to: Point, barred: Barred) -> Keepout {
    Keepout {
        contour: Contour::rectangle(from, to),
        layers: BTreeSet::from([Layer::Top]),
        barred: BTreeSet::from([barred]),
        ..Keepout::default()
    }
}

/// A part whose pads are on the nets.
fn part(reference: &str, footprint: &str, at: Point, nets: [&str; 2]) -> Part {
    let nets = (1..).zip(nets).filter(|(_, net)| !net.is_empty());
    Part {
        footprint: Some(footprint.into()),
        reference: reference.into(),
        at,
        nets: nets
            .map(|(land, net): (i32, &str)| (land.to_string(), net.to_string()))
            .collect(),
        ..Part::default()
    }
}

/// A board of 60 by 40 millimeters without a fault. `R1` is at 10, 10 with its
/// pads, which are squares of 1 mm, at 8 and 12 on the nets `A` and `B`. `J1`
/// is at 30, 10 with pads through the board at 28 and 32 on `C` and `D`. The
/// area of each goes 1 mm further than the pads.
fn design() -> Project {
    let mut project = Project::default();
    let pads = |name: &str, kind| {
        let land = |number: &str, x| Land {
            number: number.into(),
            kind,
            at: at(x, 0),
            drill: (kind == LandKind::Thru).then_some(square(MM / 2)),
            ..Land::default()
        };
        Footprint {
            name: name.into(),
            lands: vec![land("1", -200), land("2", 200)],
            keepout: Some(Contour::rectangle(at(-350, -150), at(350, 150))),
            ..Footprint::default()
        }
    };
    let footprints = [pads("CHIP", LandKind::Smd), pads("PINS", LandKind::Thru)];
    project.libraries.footprints.extend(footprints);
    let board = &mut project.board;
    board.outline = Some(Contour::rectangle(at(0, 0), at(6000, 4000)));
    let parts = [
        (id(1), part("R1", "CHIP", at(1000, 1000), ["A", "B"])),
        (id(2), part("J1", "PINS", at(3000, 1000), ["C", "D"])),
    ];
    board.parts.extend(parts);
    project
}

fn found(project: &Project, rule: Rule) -> Vec<Fault> {
    let mut faults = drc(project);
    faults.retain(|fault| fault.rule == rule);
    faults
}

/// What the faults of a rule say.
fn told(project: &Project, rule: Rule) -> Vec<String> {
    let faults = found(project, rule).into_iter();
    faults.map(|fault| fault.message).collect()
}

#[test]
fn a_sound_board_has_no_faults() {
    assert_eq!(drc(&design()), []);
}

#[test]
fn copper_of_other_nets_stays_away() {
    let mut project = design();
    // The pad ends at 12.5.
    let near = track(at(1270, 500), at(1270, 1500), "A");
    project.board.tracks.insert(id(9), near);
    let faults = found(&project, Rule::Clearance);
    let [fault] = &faults[..] else {
        panic!("{faults:?}");
    };
    assert_eq!(
        fault.message,
        "Too near: R1.2 (B) and track (A), 0.1mm of 0.2mm"
    );
    assert_eq!(fault.items, [item(1), item(9)]);
    assert_eq!(fault.layer, Some(Layer::Top));
    let place = fault.at.unwrap();
    assert_eq!(place.x, 12_550_000);
    assert!((9_500_000..=10_500_000).contains(&place.y));
    assert_eq!(fault.level(), Level::Error);

    // Far enough, on another layer, or of the same net.
    for change in [
        |track: &mut Track| (track.from.x, track.to.x) = (12_800_000, 12_800_000),
        |track: &mut Track| track.layer = Layer::Bottom,
        |track: &mut Track| track.net = net("B"),
    ] {
        let mut project = project.clone();
        change(project.board.tracks.get_mut(&id(9)).unwrap());
        assert_eq!(told(&project, Rule::Clearance), [""; 0]);
    }
}

#[test]
fn a_class_can_ask_for_more_clearance() {
    let mut project = design();
    let away = track(at(1300, 500), at(1300, 1500), "A");
    project.board.tracks.insert(id(9), away);
    assert_eq!(told(&project, Rule::Clearance), [""; 0]);
    project.board.rules.classes.push(NetClass {
        name: "mains".into(),
        nets: vec!["B".into()],
        sizes: Sizes {
            clearance: MM,
            ..Sizes::default()
        },
    });
    assert_eq!(
        told(&project, Rule::Clearance),
        ["Too near: R1.2 (B) and track (A), 0.4mm of 1mm"]
    );
}

#[test]
fn copper_of_other_nets_does_not_touch() {
    let mut project = design();
    let across = track(at(800, 1000), at(1200, 1000), "A");
    project.board.tracks.insert(id(9), across);
    assert_eq!(
        told(&project, Rule::Short),
        ["Touching: R1.2 (B) and track (A)"]
    );
    // That is said once.
    assert_eq!(told(&project, Rule::Clearance), [""; 0]);
    // Copper without a net connects as well.
    project.board.tracks.get_mut(&id(9)).unwrap().net = None;
    assert_eq!(told(&project, Rule::Short).len(), 2);
}

#[test]
fn pads_without_a_net_do_not_touch_either() {
    let mut project = design();
    let lands = &mut project.libraries.footprints[0].lands;
    lands[1].at = at(-120, 0);
    project.board.parts.get_mut(&id(1)).unwrap().nets.clear();
    assert_eq!(told(&project, Rule::Short), ["Touching: R1.1 and R1.2"]);
    // Those of one pin are made of several pieces.
    project.libraries.footprints[0].lands[1].number = "1".into();
    assert_eq!(told(&project, Rule::Short), [""; 0]);
}

#[test]
fn a_drawing_in_copper_is_one_thing() {
    let mut project = design();
    let mut drawing = Drawing {
        plane: Plane::Copper(Layer::Top),
        net: None,
        ink: Ink {
            width: MM / 5,
            shape: InkShape::Polygon {
                contour: Contour::rectangle(at(1170, 970), at(1600, 1030)),
                filled: false,
            },
        },
    };
    project.board.drawings.insert(id(9), drawing.clone());
    assert_eq!(
        told(&project, Rule::Short),
        ["Touching: R1.2 (B) and copper drawing"]
    );
    drawing.net = net("B");
    project.board.drawings.insert(id(9), drawing);
    assert_eq!(told(&project, Rule::Short), [""; 0]);
}

#[test]
fn holes_stay_away_from_copper() {
    let mut project = design();
    // The hole of J1.1 ends at 28.25.
    let hole = Hole {
        at: at(1500, 1000),
        drill: square(MM),
        turn: 0,
    };
    project.board.holes.insert(id(8), hole);
    let near = track(at(1570, 500), at(1570, 1500), "A");
    project.board.tracks.insert(id(9), near);
    let faults = found(&project, Rule::HoleClearance);
    let messages: Vec<&str> = faults.iter().map(|fault| &fault.message[..]).collect();
    assert_eq!(messages, ["Too near: track (A) and hole, 0.1mm of 0.2mm"]);
    assert_eq!(faults[0].items, [item(9), item(8)]);
    // Copper that is too near itself is not said twice.
    let pad = track(at(2885, 500), at(2885, 1500), "A");
    project.board.tracks.insert(id(9), pad);
    assert_eq!(told(&project, Rule::Clearance).len(), 0);
    let pad = track(at(2830, 500), at(2830, 1500), "A");
    project.board.tracks.insert(id(9), pad);
    assert_eq!(told(&project, Rule::Short).len(), 1);
    assert_eq!(told(&project, Rule::HoleClearance), [""; 0]);
}

#[test]
fn holes_stay_away_from_each_other() {
    let mut project = design();
    project.board.vias.insert(id(8), via(at(2000, 2000), "A"));
    project.board.vias.insert(id(9), via(at(2040, 2000), "A"));
    assert_eq!(
        told(&project, Rule::HoleGap),
        ["Too near: the hole of via (A) and the hole of via (A), 0.1mm of 0.25mm"]
    );
    for (x, expected) in [
        (
            2020,
            "Overlapping: the hole of via (A) and the hole of via (A)",
        ),
        (
            2000,
            "In the same place: the hole of via (A) and the hole of via (A)",
        ),
    ] {
        project.board.vias.get_mut(&id(9)).unwrap().at = at(x, 2000);
        assert_eq!(told(&project, Rule::HoleGap), [expected]);
    }
    // They can be above each other if no layer has both.
    project.board.layers = 4;
    let [upper, lower] = [8, 9].map(id);
    project.board.vias.get_mut(&upper).unwrap().to = Layer::Inner(1);
    project.board.vias.get_mut(&lower).unwrap().from = Layer::Inner(2);
    assert_eq!(told(&project, Rule::HoleGap), [""; 0]);
}

#[test]
fn copper_stays_away_from_the_edge() {
    let mut project = design();
    let near = track(at(500, 30), at(1500, 30), "A");
    project.board.tracks.insert(id(9), near);
    assert_eq!(
        told(&project, Rule::EdgeClearance),
        ["Too near: track (A) and the edge, 0.2mm of 0.3mm"]
    );
    project.board.tracks.get_mut(&id(9)).unwrap().from.y = -MM;
    assert_eq!(
        told(&project, Rule::EdgeClearance),
        ["On the edge: track (A)"]
    );
    // A cutout has an edge too, and holes stay away from it.
    project.board.tracks.clear();
    let cut = Contour::rectangle(at(3300, 500), at(3500, 1500));
    project.board.cuts.insert(id(7), cut);
    let hole = Hole {
        at: at(3600, 1000),
        drill: square(8 * MM / 5),
        turn: 0,
    };
    project.board.holes.insert(id(8), hole);
    assert_eq!(
        told(&project, Rule::EdgeClearance),
        ["Too near: hole and the edge, 0.2mm of 0.3mm"]
    );
}

#[test]
fn all_is_on_the_board() {
    let mut project = design();
    project.board.parts.get_mut(&id(1)).unwrap().at = at(8000, 1000);
    project.board.vias.insert(id(8), via(at(-2000, 1000), "A"));
    let faults = found(&project, Rule::Outside);
    let messages: Vec<&str> = faults.iter().map(|fault| &fault.message[..]).collect();
    // A part is one thing.
    assert_eq!(
        messages,
        ["Outside of the board: R1", "Outside of the board: via (A)"]
    );
    assert_eq!(faults[0].items, [item(1)]);

    // The inside of a cutout is not on the board.
    let mut project = design();
    let cut = Contour::rectangle(at(500, 500), at(1500, 1500));
    project.board.cuts.insert(id(7), cut);
    assert_eq!(told(&project, Rule::Outside), ["Outside of the board: R1"]);
    // A cut beside the board makes another one, on which things can be.
    let cut = Contour::rectangle(at(7000, 0), at(9000, 3000));
    project.board.cuts.insert(id(7), cut);
    project.board.parts.get_mut(&id(1)).unwrap().at = at(8000, 1000);
    assert_eq!(told(&project, Rule::Outside), [""; 0]);
    assert_eq!(told(&project, Rule::Outline), [""; 0]);
}

#[test]
fn a_part_without_a_footprint_can_be_outside() {
    let mut project = design();
    let part = Part {
        reference: "X1".into(),
        at: at(9000, 0),
        ..Part::default()
    };
    project.board.parts.insert(id(5), part);
    assert_eq!(told(&project, Rule::Outside), ["Outside of the board: X1"]);
}

#[test]
fn the_board_has_an_outline() {
    let mut project = design();
    project.board.outline = None;
    assert_eq!(told(&project, Rule::Outline), ["The board has no outline"]);
    // What is outside cannot be told then.
    assert_eq!(told(&project, Rule::Outside), [""; 0]);
    // Nothing at all is no board yet.
    assert_eq!(drc(&Project::default()), []);
}

#[test]
fn an_outline_does_not_cross_itself() {
    let mut project = design();
    let bow = [at(0, 0), at(6000, 4000), at(6000, 0), at(0, 4000)];
    project.board.outline = Some(Contour::polygon(bow));
    assert_eq!(
        told(&project, Rule::Outline),
        ["The outline crosses itself"]
    );
    let place = found(&project, Rule::Outline)[0].at;
    assert_eq!(place, Some(at(3000, 2000)));

    let mut project = design();
    let flat = [at(0, 0), at(6000, 0)];
    project.board.outline = Some(Contour::polygon(flat));
    assert_eq!(
        told(&project, Rule::Outline),
        ["The outline is around nothing"]
    );
}

#[test]
fn cutouts_do_not_cross() {
    let mut project = design();
    let mut cut = |number, from, to| {
        let contour = Contour::rectangle(from, to);
        project.board.cuts.insert(id(number), contour);
    };
    cut(5, at(-100, 2000), at(500, 2500));
    cut(6, at(2000, 2000), at(2500, 2500));
    cut(7, at(2400, 2400), at(3000, 3000));
    cut(8, at(7000, 0), at(8000, 500));
    assert_eq!(
        told(&project, Rule::Outline),
        ["A cutout crosses the outline", "Two cutouts cross",]
    );
}

#[test]
fn copper_is_wide_enough() {
    let mut project = design();
    let mut thin = track(at(500, 3000), at(1500, 3000), "A");
    thin.width = MM / 10;
    project.board.tracks.insert(id(9), thin);
    let mut narrow = zone(at(2000, 2000), at(3000, 3000), "C");
    narrow.width = MM / 20;
    project.board.zones.insert(id(8), narrow);
    assert_eq!(
        told(&project, Rule::Width),
        [
            "Too narrow: track (A), 0.1mm of 0.15mm",
            "Too narrow: zone (C), 0.05mm of 0.15mm",
        ]
    );
}

#[test]
fn vias_and_holes_are_large_enough() {
    let mut project = design();
    let small = Via {
        size: 2 * MM / 5,
        drill: MM / 10,
        ..via(at(2000, 2000), "A")
    };
    project.board.vias.insert(id(9), small);
    assert_eq!(
        told(&project, Rule::ViaSize),
        ["Too small: via (A), 0.4mm of 0.45mm"]
    );
    assert_eq!(
        told(&project, Rule::Drill),
        ["Too small: the hole of via (A), 0.1mm of 0.2mm"]
    );
    assert_eq!(told(&project, Rule::Ring), [""; 0]);
    // The narrow side of a slot counts.
    let slot = Hole {
        at: at(4000, 3000),
        drill: Size {
            width: MM,
            height: MM / 10,
        },
        turn: 0,
    };
    project.board.vias.clear();
    project.board.holes.insert(id(9), slot);
    assert_eq!(
        told(&project, Rule::Drill),
        ["Too small: hole, 0.1mm of 0.2mm"]
    );
}

#[test]
fn there_is_copper_around_holes() {
    let mut project = design();
    let thin = Via {
        drill: MM / 2,
        ..via(at(2000, 2000), "A")
    };
    project.board.vias.insert(id(9), thin);
    assert_eq!(
        told(&project, Rule::Ring),
        ["Too narrow: the copper around the hole of via (A), 0.05mm of 0.1mm"]
    );
    project.board.vias.clear();
    // A slot in a pad with round ends, and in one of a shape of its own.
    for (shape, width, expected) in [
        (LandShape::Oval, 180, "0.1mm"),
        (LandShape::Oval, 184, "0.08mm"),
        (LandShape::Rect, 184, "0.08mm"),
        (LandShape::Polygon, 184, "0.08mm"),
        (LandShape::Polygon, 240, "0mm"),
    ] {
        let land = &mut project.libraries.footprints[1].lands[0];
        (land.shape, land.turn) = (shape, 90_000);
        land.size = Size {
            width: 2 * MM,
            height: MM,
        };
        if shape == LandShape::Polygon {
            land.outline = Contour::rectangle(at(-100, -50), at(100, 50));
        }
        land.drill = Some(Size {
            width: width * MM / 100,
            height: MM / 2,
        });
        let messages = told(&project, Rule::Ring);
        if expected == "0.1mm" {
            assert_eq!(messages, [""; 0]);
            continue;
        }
        let around = "Too narrow: the copper around the hole of J1.1 (C)";
        assert_eq!(messages, [format!("{around}, {expected} of 0.1mm")]);
    }
}

#[test]
fn keepouts_keep_out_what_they_say() {
    let mut project = design();
    let board = &mut project.board;
    board
        .tracks
        .insert(id(7), track(at(2000, 2000), at(3000, 2000), "A"));
    board.vias.insert(id(8), via(at(2500, 2000), "A"));
    let mut area = |barred| {
        // It goes over R1 as well.
        let area = keepout(at(500, 500), at(2600, 2500), barred);
        project.board.keepouts.insert(id(9), area);
        told(&project, Rule::Keepout)
    };
    assert_eq!(area(Barred::Tracks), ["In a keepout: track (A)"]);
    assert_eq!(area(Barred::Vias), ["In a keepout: via (A)"]);
    assert_eq!(
        area(Barred::Lands),
        ["In a keepout: R1.1 (A)", "In a keepout: R1.2 (B)"]
    );
    assert_eq!(area(Barred::Parts), ["In a keepout: R1"]);
    assert_eq!(area(Barred::Fill), [""; 0]);

    // Those on another layer, and what only touches the area.
    let mut below = keepout(at(500, 500), at(2600, 2500), Barred::Parts);
    below.layers = BTreeSet::from([Layer::Bottom]);
    project.board.keepouts.insert(id(9), below);
    assert_eq!(told(&project, Rule::Keepout), [""; 0]);
    let beside = keepout(at(1250, 500), at(1300, 2500), Barred::Lands);
    project.board.keepouts.insert(id(9), beside);
    assert_eq!(told(&project, Rule::Keepout), [""; 0]);
}

#[test]
fn parts_do_not_take_the_place_of_others() {
    let mut project = design();
    // Side by side is fine.
    let beside = part("R2", "CHIP", at(1700, 1000), ["E", "F"]);
    project.board.parts.insert(id(3), beside);
    assert_eq!(told(&project, Rule::Courtyard), [""; 0]);
    let parts = &mut project.board.parts;
    parts.get_mut(&id(3)).unwrap().at = at(1000, 1250);
    let faults = found(&project, Rule::Courtyard);
    assert_eq!(faults[0].message, "Overlapping: R1 and R2");
    assert_eq!(faults[0].items, [item(1), item(3)]);
    // The middle of what both take.
    assert_eq!(faults[0].at, Some(at(1000, 1125)));
    let parts = &mut project.board.parts;
    parts.get_mut(&id(3)).unwrap().side = Side::Bottom;
    assert_eq!(told(&project, Rule::Courtyard), [""; 0]);
}

#[test]
fn pins_do_not_come_out_below_a_part() {
    let mut project = design();
    let below = Part {
        side: Side::Bottom,
        ..part("R2", "CHIP", at(3200, 1100), ["", ""])
    };
    project.board.parts.insert(id(3), below);
    assert_eq!(
        told(&project, Rule::PinBelow),
        ["In the place of R2: the hole of J1.2 (D)"]
    );
    assert_eq!(told(&project, Rule::Courtyard), [""; 0]);
}

#[test]
fn what_belongs_together_is_connected() {
    let mut project = design();
    let other = part("R2", "CHIP", at(1000, 2000), ["A", ""]);
    project.board.parts.insert(id(3), other);
    let faults = found(&project, Rule::Open);
    assert_eq!(faults[0].message, "Not connected: R1.1 (A) and R2.1 (A)");
    assert_eq!(faults[0].items, [item(1), item(3)]);
    assert_eq!(faults[0].at, Some(at(800, 1500)));
    let joined = track(at(800, 1000), at(800, 2000), "A");
    project.board.tracks.insert(id(9), joined);
    assert_eq!(drc(&project), []);
}

#[test]
fn tracks_go_somewhere() {
    let mut project = design();
    let out = track(at(800, 1000), at(800, 2000), "A");
    project.board.tracks.insert(id(8), out);
    let faults = found(&project, Rule::LooseEnd);
    assert_eq!(faults[0].message, "Goes nowhere: an end of track (A)");
    assert_eq!(faults[0].at, Some(at(800, 2000)));
    assert_eq!(faults[0].level(), Level::Warning);
    // One that is met in the middle ends there.
    let across = track(at(500, 2000), at(1100, 2000), "A");
    project.board.tracks.insert(id(9), across);
    let places = found(&project, Rule::LooseEnd);
    let places: Vec<_> = places.iter().filter_map(|fault| fault.at).collect();
    assert_eq!(places, [at(500, 2000), at(1100, 2000)]);
    // A zone takes both ends.
    let mut around = zone(at(300, 1800), at(1300, 2200), "A");
    project.board.zones.insert(id(7), around.clone());
    assert_eq!(told(&project, Rule::LooseEnd), [""; 0]);
    around.layers = BTreeSet::from([Layer::Bottom]);
    project.board.zones.insert(id(7), around);
    assert_eq!(told(&project, Rule::LooseEnd).len(), 2);

    let mut project = design();
    let alone = track(at(500, 2000), at(1100, 2000), "A");
    project.board.tracks.insert(id(9), alone);
    assert_eq!(
        told(&project, Rule::LooseEnd),
        ["Connected to nothing: track (A)"]
    );
}

#[test]
fn vias_connect_layers() {
    let mut project = design();
    project.board.vias.insert(id(7), via(at(800, 2000), "A"));
    let out = track(at(800, 1000), at(800, 2000), "A");
    project.board.tracks.insert(id(8), out);
    let expected = "Leads to no other layer: via (A)";
    assert_eq!(told(&project, Rule::LooseVia), [expected]);
    let below = Track {
        layer: Layer::Bottom,
        ..track(at(800, 2000), at(2000, 2000), "A")
    };
    project.board.tracks.insert(id(9), below);
    assert_eq!(told(&project, Rule::LooseVia), [""; 0]);
    // So does the copper of a zone.
    let mut below = zone(at(500, 1700), at(1100, 2300), "A");
    below.layers = BTreeSet::from([Layer::Bottom]);
    project.board.tracks.remove(&id(9));
    project.board.zones.insert(id(9), below);
    assert_eq!(told(&project, Rule::LooseVia), [""; 0]);
}

#[test]
fn zones_have_copper() {
    let mut project = design();
    let lost = zone(at(2000, 2000), at(3000, 3000), "A");
    project.board.zones.insert(id(9), lost);
    assert_eq!(
        told(&project, Rule::EmptyZone),
        ["Without copper: zone (A)"]
    );
    // Copper on one of the layers is enough.
    let some = Zone {
        layers: BTreeSet::from([Layer::Top, Layer::Bottom]),
        ..zone(at(500, 500), at(1500, 1500), "A")
    };
    project.board.zones.insert(id(9), some);
    assert_eq!(told(&project, Rule::EmptyZone), [""; 0]);
}

#[test]
fn the_order_of_zones_is_said() {
    let mut project = design();
    let board = &mut project.board;
    let mut left = zone(at(500, 500), at(1500, 1500), "A");
    let right = zone(at(1400, 500), at(2500, 1500), "B");
    board.zones.insert(id(8), left.clone());
    board.zones.insert(id(9), right);
    let expected = "Of the same rank: zone (A) and zone (B)";
    assert_eq!(told(&project, Rule::ZoneRank), [expected]);
    left.rank = 1;
    project.board.zones.insert(id(8), left.clone());
    assert_eq!(told(&project, Rule::ZoneRank), [""; 0]);
    // One that ends where the other begins is not over it.
    left.rank = 0;
    left.contour = Contour::rectangle(at(500, 500), at(1400, 1500));
    project.board.zones.insert(id(8), left);
    assert_eq!(told(&project, Rule::ZoneRank), [""; 0]);
}

#[test]
fn a_pad_has_more_than_one_spoke() {
    let mut project = design();
    // R1.1 goes from 7.5 to 8.5. Only the spoke to the left has room.
    let spokes = Zone {
        joint: Joint::Thermal {
            gap: MM / 4,
            spoke: MM / 4,
        },
        ..zone(at(300, 920), at(840, 1080), "A")
    };
    project.board.zones.insert(id(9), spokes);
    let expected = "Only one spoke: R1.1 (A)";
    assert_eq!(told(&project, Rule::Spokes), [expected]);
    // A track is as good as a spoke.
    let out = track(at(800, 1000), at(800, 2000), "A");
    project.board.tracks.insert(id(8), out);
    assert_eq!(told(&project, Rule::Spokes), [""; 0]);
    project.board.tracks.clear();
    let zone = project.board.zones.get_mut(&id(9)).unwrap();
    zone.contour = Contour::rectangle(at(300, 500), at(1100, 1500));
    assert_eq!(told(&project, Rule::Spokes), [""; 0]);
}

#[test]
fn there_is_mask_between_pads() {
    let mut project = design();
    project.board.rules.limits.mask = MM / 5;
    project.libraries.footprints[0].lands[1].at = at(-70, 0);
    // 0.3 mm between them, and each opening goes 0.2 mm further.
    assert_eq!(
        told(&project, Rule::MaskBridge),
        ["No mask between: R1.1 (A) and R1.2 (B)"]
    );
    project.board.rules.limits.mask = MM / 10;
    assert_eq!(told(&project, Rule::MaskBridge), [""; 0]);
}

#[test]
fn nothing_is_printed_on_pads() {
    let mut project = design();
    let line = |from, to| Ink {
        width: MM / 5,
        shape: InkShape::Line { from, to },
    };
    project.libraries.footprints[0].ink = vec![line(at(-300, 0), at(300, 0))];
    let parts = &mut project.board.parts;
    parts.get_mut(&id(1)).unwrap().caption = Some(Caption {
        at: at(200, 0),
        size: MM,
        turn: 0,
    });
    let drawing = Drawing {
        plane: Plane::Ink(Side::Bottom),
        net: None,
        ink: line(at(2800, 1000), at(2800, 2000)),
    };
    project.board.drawings.insert(id(9), drawing);
    let faults = found(&project, Rule::Print);
    let messages: Vec<&str> = faults.iter().map(|fault| &fault.message[..]).collect();
    assert_eq!(
        messages,
        [
            "On pads: the reference of R1, on R1.2 (B)",
            "On pads: the print of R1, on R1.1 (A) and R1.2 (B)",
            "On pads: a drawing, on J1.1 (C)",
        ]
    );
    assert_eq!(faults[0].items, [BoardItem::Caption(id(1)), item(1)]);
    assert_eq!(faults[0].level(), Level::Warning);
}

#[test]
fn nothing_is_printed_over_the_edge() {
    let mut project = design();
    let drawing = Drawing {
        plane: Plane::Ink(Side::Top),
        net: None,
        ink: Ink {
            width: 0,
            shape: InkShape::Text(Text {
                text: "NOVA".into(),
                at: at(5900, 2000),
                size: 2 * MM,
                ..Text::default()
            }),
        },
    };
    project.board.drawings.insert(id(9), drawing);
    assert_eq!(
        told(&project, Rule::Print),
        ["Over the edge: the text \"NOVA\""]
    );
}

#[test]
fn the_rules_keep_to_the_limits() {
    let mut project = design();
    let rules = &mut project.board.rules;
    rules.defaults.width = MM / 10;
    rules.classes.push(NetClass {
        name: "fine".into(),
        nets: vec!["A".into()],
        sizes: Sizes {
            clearance: MM / 10,
            via: MM / 2,
            drill: 2 * MM / 5,
            ..Sizes::default()
        },
    });
    assert_eq!(
        told(&project, Rule::Limits),
        [
            "Below the limits: the width of tracks, 0.1mm of 0.15mm",
            "Below the limits: the clearance of the class fine, 0.1mm of 0.15mm",
            "Below the limits: the copper around the vias of the class fine, 0.05mm of 0.1mm",
        ]
    );
}

#[test]
fn the_board_is_as_the_schematic_says() {
    let mut project = design();
    let symbol = |reference: &str, footprint: &str| PlacedSymbol {
        sheet: FIRST_SHEET,
        lib: None,
        unit: None,
        reference: reference.into(),
        value: String::new(),
        footprint: net(footprint),
        fields: Default::default(),
        at: Point::default(),
        turn: 0,
        flip: false,
        build: Default::default(),
        spice: Default::default(),
        swaps: Default::default(),
    };
    let symbols = [
        (id(21), symbol("R1", "PINS")),
        (id(22), symbol("R9", "CHIP")),
        (id(23), symbol("R10", "")),
    ];
    project.schematic.symbols.extend(symbols);
    let parts = &mut project.board.parts;
    parts.get_mut(&id(1)).unwrap().symbol = Some(id(21));
    parts.get_mut(&id(2)).unwrap().symbol = Some(id(99));
    let faults = found(&project, Rule::Schematic);
    let messages: Vec<&str> = faults.iter().map(|fault| &fault.message[..]).collect();
    assert_eq!(
        messages,
        [
            "Not as in the schematic: Change the footprint of R1 from CHIP to PINS",
            "Not as in the schematic: Add R9 (CHIP)",
            "Not as in the schematic: Remove J1",
            "R10: it has no footprint",
        ]
    );
    assert_eq!(faults[0].items, [item(1)]);
    assert_eq!(faults[2].items, [item(2)]);
    assert_eq!(faults[1].items, []);
}

#[test]
fn mistakes_in_the_design_are_found_too() {
    let mut project = design();
    let double = part("R1", "LOST", at(1000, 3000), ["", ""]);
    project.board.parts.insert(id(3), double);
    let deep = Track {
        layer: Layer::Inner(3),
        ..track(at(2000, 2000), at(2000, 2000), "")
    };
    project.board.tracks.insert(id(9), deep);
    let faults = drc(&project);
    let messages: Vec<&str> = (faults.iter())
        .filter(|fault| matches!(fault.rule, Rule::Design(_)))
        .map(|fault| &fault.message[..])
        .collect();
    assert_eq!(
        messages,
        [
            "reference R1 is used by 2 parts",
            "R1: no footprint \"LOST\" in the libraries",
            "a track has no length",
            "the board has no layer inner3, which a track is on",
        ]
    );
}

#[test]
fn errors_come_first() {
    let mut project = design();
    let out = track(at(800, 1000), at(1200, 1000), "A");
    project.board.tracks.insert(id(8), out);
    let out = track(at(800, 1000), at(800, 2000), "A");
    project.board.tracks.insert(id(9), out);
    let faults = drc(&project);
    let levels: Vec<Level> = faults.iter().map(Fault::level).collect();
    assert_eq!(levels, [Level::Error, Level::Warning]);
    // Every rule has a name of its own.
    let names: BTreeMap<&str, Rule> = Rule::all().map(|rule| (rule.name(), rule)).collect();
    assert_eq!(names.len(), Rule::all().count());
}

/// Numbers that look random and are the same every time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, most: i64) -> i64 {
        self.0 = (self.0)
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as i64) % most
    }
}

/// A line with round ends: its ends and how wide it is.
type Stroke = (Point, Point, i64);

/// What has to be looked at, with how bad it is.
fn open(project: &Project) -> Vec<(Level, Rule)> {
    let open = review_drc(project).open;
    open.iter()
        .map(|(level, fault)| (*level, fault.rule))
        .collect()
}

#[test]
fn what_the_board_says_is_fine_is_not_open() {
    let mut project = design();
    let tracks = &mut project.board.tracks;
    tracks.insert(id(10), track(at(800, 1000), at(800, 1500), "A"));
    assert_eq!(open(&project), [(Level::Warning, Rule::LooseEnd)]);
    let fault = &found(&project, Rule::LooseEnd)[0];
    let exception = drc_exception(&project.board, fault, "An antenna");
    project.board.exceptions.insert(id(100), exception);
    let review = review_drc(&project);
    assert_eq!((review.open, review.unused), (vec![], vec![]));
    assert_eq!(review.accepted, [(id(100), fault.clone())]);

    // Another one just like it is not.
    let tracks = &mut project.board.tracks;
    tracks.insert(id(11), track(at(1200, 1000), at(1200, 1500), "B"));
    assert_eq!(open(&project), [(Level::Warning, Rule::LooseEnd)]);
    // Without the track the exception is for nothing.
    project.board.tracks.clear();
    let unused = review_drc(&project).unused;
    assert_eq!(unused.len(), 1);
    assert!(
        unused[0].1.starts_with("Goes nowhere: an end of"),
        "{unused:?}"
    );
}

#[test]
fn what_gets_worse_has_to_be_looked_at_again() {
    let mut project = design();
    // The pads of R1 are 1 mm large, and their edge is at 7.5.
    let beside = |x| track(at(x, 900), at(x, 1100), "D");
    project.board.tracks.insert(id(10), beside(725));
    let fault = &found(&project, Rule::Clearance)[0];
    let exception = drc_exception(&project.board, fault, "");
    assert!(exception.says.contains("{1}.1"), "{}", exception.says);
    project.board.exceptions.insert(id(100), exception);
    let is_open = |project: &Project| {
        open(project)
            .iter()
            .any(|(_, rule)| *rule == Rule::Clearance)
    };
    assert!(!is_open(&project));
    // The part can be called otherwise, but the gap has to stay.
    let parts = project.board.parts.values_mut();
    parts.for_each(|part| part.reference += "0");
    assert!(!is_open(&project));
    project.board.tracks.insert(id(10), beside(730));
    assert!(is_open(&project));
}

#[test]
fn a_board_says_how_bad_something_is() {
    let mut project = design();
    let tracks = &mut project.board.tracks;
    tracks.insert(id(10), track(at(800, 1000), at(800, 1500), "A"));
    let mut set = |level| {
        let levels = &mut project.board.rules.levels;
        levels.insert(Rule::LooseEnd.name().into(), level);
        open(&project)
    };
    assert_eq!(set(Some(Level::Error)), [(Level::Error, Rule::LooseEnd)]);
    assert_eq!(set(None), []);
    // The check itself still finds it.
    assert_eq!(drc(&project).len(), 1);
}

#[test]
fn a_board_is_not_drawn_again_for_an_exception() {
    let mut project = design();
    let mut editor = BoardEditor::new(&project, 0);
    let place = |editor: &BoardEditor| std::ptr::from_ref(&editor.scene().marks()[0]);
    let before = place(&editor);
    project.board.exceptions.insert(id(100), Default::default());
    project.board.rules.levels.insert("print".into(), None);
    editor.follow(&project, 1);
    assert_eq!((place(&editor), editor.revision()), (before, 1));
}

/// How far two of them are apart, by another way than the program goes.
fn apart(a: Stroke, b: Stroke) -> f64 {
    let far = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
    let on = |line: Stroke, part: f64| {
        let along = |from: i64, to: i64| from as f64 + (to - from) as f64 * part;
        (along(line.0.x, line.1.x), along(line.0.y, line.1.y))
    };
    // The distance to a line, and that between two, goes down and then up.
    let least = |far: &dyn Fn(f64) -> f64| {
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..36 {
            let (first, second) = ((2.0 * low + high) / 3.0, (low + 2.0 * high) / 3.0);
            match far(first) < far(second) {
                true => high = second,
                false => low = first,
            }
        }
        far(low)
    };
    let between = least(&|first| least(&|second| far(on(a, first), on(b, second))));
    between - (a.2 + b.2) as f64 / 2.0
}

#[test]
fn nothing_that_is_too_near_is_missed() {
    let mut dice = Dice(11);
    let mut count = 0;
    for _ in 0..30 {
        let mut project = design();
        project.board.parts.clear();
        project.board.layers = 4;
        let layers = [Layer::Top, Layer::Inner(1), Layer::Inner(2), Layer::Bottom];
        let mut place = || at(dice.roll(1200) + 100, dice.roll(900) + 100);
        let places: Vec<_> = (0..45).map(|_| (place(), place())).collect();
        // The form, the layers and the net of each, and the hole.
        let mut all: BTreeMap<Id, (Stroke, usize, usize, &str, i64)> = BTreeMap::new();
        for (number, (from, to)) in (0..).zip(places) {
            let near = |from: i64, to: i64| from + (to - from) / 6;
            let to = Point {
                x: near(from.x, to.x),
                y: near(from.y, to.y),
            };
            let name = ["A", "B", "C"][dice.roll(3) as usize];
            let first = dice.roll(4) as usize;
            if number % 3 == 0 {
                let last = 3.min(first + 1 + dice.roll(3) as usize);
                let first = first.min(last - 1);
                let via = Via {
                    from: layers[first],
                    to: layers[last],
                    ..via(from, name)
                };
                let form = ((from, from, via.size), first, last, name, via.drill);
                all.insert(id(number), form);
                project.board.vias.insert(id(number), via);
            } else {
                let track = Track {
                    layer: layers[first],
                    ..track(from, to, name)
                };
                let form = ((from, to, track.width), first, first, name, 0);
                all.insert(id(number), form);
                project.board.tracks.insert(id(number), track);
            }
        }
        let mut expected: BTreeMap<&str, BTreeSet<Vec<BoardItem>>> = BTreeMap::new();
        for (one, (form, first, last, name, drill)) in &all {
            for (two, (other, from, to, net, hole)) in all.range(one..).skip(1) {
                // No track is longer than this.
                let is_far = distance(form.0, other.0) > 6.0 * MM as f64;
                if first > to || from > last || is_far {
                    continue;
                }
                let mut pair = [*one, *two].map(BoardItem::Object).to_vec();
                pair.sort();
                let mut expect = |rule: Rule| {
                    let pairs = expected.entry(rule.name()).or_default();
                    pairs.insert(pair.clone());
                };
                let gap = apart(*form, *other);
                if name != net && gap < 200_000.0 {
                    expect(if gap <= 0.0 {
                        Rule::Short
                    } else {
                        Rule::Clearance
                    });
                } else if name != net
                    && [(form, other, hole), (other, form, drill)].iter().any(
                        |(copper, around, hole)| {
                            **hole > 0 && apart(**copper, (around.0, around.1, **hole)) < 200_000.0
                        },
                    )
                {
                    expect(Rule::HoleClearance);
                }
                if *drill > 0
                    && *hole > 0
                    && apart((form.0, form.1, *drill), (other.0, other.1, *hole)) < 250_000.0
                {
                    expect(Rule::HoleGap);
                }
            }
        }
        let faults = drc(&project);
        for rule in [
            Rule::Short,
            Rule::Clearance,
            Rule::HoleClearance,
            Rule::HoleGap,
        ] {
            let of_rule = faults.iter().filter(|fault| fault.rule == rule);
            let found: BTreeSet<Vec<BoardItem>> = of_rule
                .map(|fault| {
                    let mut items = fault.items.clone();
                    items.sort();
                    items
                })
                .collect();
            count += found.len();
            assert_eq!(found, expected.remove(rule.name()).unwrap_or_default());
        }
    }
    assert!(count > 150, "{count}");
}

#[test]
fn zones_keep_every_rule_by_themselves() {
    // Zones go around whatever is there, so nothing but what was put too near
    // itself can be found.
    let mut dice = Dice(5);
    for _ in 0..12 {
        let mut project = design();
        let board = &mut project.board;
        board.rules.limits.edge_clearance = MM / 2;
        let cut = Contour::circle(at(4500, 2500), 3 * MM);
        board.cuts.insert(id(500), cut);
        let mut roll = |from, most| from + dice.roll(most);
        for number in 100..112 {
            let from = at(roll(200, 5000), roll(1500, 2200));
            let to = at(roll(200, 5000), roll(1500, 2200));
            let name = ["A", "B", "C", ""][roll(0, 4) as usize];
            board.tracks.insert(id(number), track(from, to, name));
            let place = at(roll(200, 5000), roll(1500, 2200));
            board.vias.insert(id(number + 50), via(place, name));
        }
        let bare = drc(&project);
        let board = &mut project.board;
        for number in 0..4 {
            let from = at(roll(-200, 3000), roll(-200, 2000));
            let to = at(from.x * 100 / MM + 2500, from.y * 100 / MM + 2200);
            let zone = Zone {
                layers: BTreeSet::from([Layer::Top, Layer::Bottom]),
                joint: Joint::Thermal {
                    gap: MM / 4,
                    spoke: MM / 4,
                },
                rank: roll(0, 3) as u32,
                ..zone(from, to, ["A", "B", "C", "D"][number as usize])
            };
            board.zones.insert(id(300 + number), zone);
        }
        let of_metal = |faults: Vec<Fault>| -> Vec<String> {
            let rules = [
                Rule::Short,
                Rule::Clearance,
                Rule::HoleClearance,
                Rule::EdgeClearance,
            ];
            let faults = faults.into_iter();
            let faults = faults.filter(|fault| rules.contains(&fault.rule));
            faults.map(|fault| fault.message).collect()
        };
        let found = drc(&project);
        assert_eq!(of_metal(found), of_metal(bare));
    }
}
