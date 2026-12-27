//! Tracks that get wider where they come out of pads and vias.

mod common;

use common::{Bench, MM, id, mm, random, track, via};
use nova_core::{
    Barred, Contour, Joint, Keepout, Layer, Object, Point, Quantity, Rules, Size, Teardrops, Track,
    Zone,
};
use nova_layout::fab::{Fabrication, Form, Role, Sheet};
use nova_layout::{BoardItem, Copper, Film, Owner, drc};

/// Makes teardrops everywhere, half as long and as wide as what they are at.
fn everywhere(rules: &mut Rules) {
    rules.making.teardrops = Teardrops {
        pads: true,
        vias: true,
        length: 50,
        width: 100,
    };
}

fn dropped(objects: Vec<Object>) -> Bench {
    let mut bench = Bench::around(objects);
    bench.rule(everywhere);
    bench
}

fn drops(bench: &Bench) -> &[Copper] {
    &bench.editor.scene().metal.drops
}

/// Hundredths of a millimeter.
fn at(x: i64, y: i64) -> Point {
    Point {
        x: x * MM / 100,
        y: y * MM / 100,
    }
}

/// Whether a teardrop is at a point.
fn is_at(bench: &Bench, point: Point) -> bool {
    drops(bench)
        .iter()
        .any(|drop| drop.blob.distance(point) <= 0.0)
}

/// From the pad `1` of `R1`, which is at 8, 10 and 1 mm wide, down to 8, 20.
fn down(net: &str) -> Object {
    track(net, mm(8, 10), mm(8, 20))
}

#[test]
fn tracks_get_wider_where_they_come_out_of_a_pad() {
    let mut bench = Bench::around(vec![down("A")]);
    assert!(drops(&bench).is_empty());
    bench.rule(everywhere);
    let [drop] = drops(&bench) else {
        panic!("{:?}", drops(&bench));
    };
    assert_eq!(drop.owner, Owner::Track(id(100)));
    let area = drop.blob.area();
    // As wide as the pad in its middle, and as the track half a millimeter
    // below its edge.
    assert_eq!((area.from, area.to), (at(750, 1000), at(850, 1100)));
    assert!(is_at(&bench, at(800 + 20, 1060)) && is_at(&bench, at(800 - 20, 1060)));
    assert!(!is_at(&bench, at(800 + 20, 1090)));
    // Gone again at once.
    bench.rule(|rules| rules.making.teardrops.pads = false);
    assert!(drops(&bench).is_empty());
}

#[test]
fn vias_have_them_on_their_layers() {
    let mut bench = dropped(vec![
        via("A", mm(20, 30)),
        track("A", mm(20, 30), mm(30, 30)),
        Object::Track(Track {
            from: mm(20, 35),
            to: mm(20, 30),
            width: MM / 4,
            layer: Layer::Bottom,
            net: Some("A".into()),
        }),
    ]);
    assert_eq!(drops(&bench).len(), 2);
    assert!(is_at(&bench, at(2060, 3020)) && is_at(&bench, at(2020, 3060)));
    bench.rule(|rules| rules.making.teardrops.vias = false);
    assert!(drops(&bench).is_empty());
}

#[test]
fn a_track_that_is_nearly_as_wide_has_none() {
    let wide = |width| {
        let mut object = down("A");
        if let Object::Track(track) = &mut object {
            track.width = width;
        }
        dropped(vec![object])
    };
    assert_eq!(drops(&wide(MM * 95 / 100)), []);
    assert_eq!(drops(&wide(MM * 80 / 100)).len(), 1);
    // Nor has one of another net, or one that does not come out.
    assert_eq!(drops(&dropped(vec![down("B")])), []);
    let inside = track("A", mm(8, 10), at(820, 1020));
    assert_eq!(drops(&dropped(vec![inside])), []);
}

#[test]
fn a_short_track_has_a_small_one() {
    let bench = dropped(vec![track("A", mm(8, 10), at(800, 1070))]);
    let area = drops(&bench)[0].blob.area();
    assert_eq!(area.to.y, 1070 * MM / 100);
    let wide = area.to.x - area.from.x;
    assert!(MM / 4 < wide && wide < MM, "{wide}");
}

#[test]
fn a_track_at_the_side_of_a_pad_stays_on_it() {
    let bench = dropped(vec![track("A", at(840, 1000), at(840, 2000))]);
    let area = drops(&bench)[0].blob.area();
    // On its right there is no more of the pad than the track itself.
    assert!(area.to.x <= 853 * MM / 100, "{area:?}");
    assert!(area.from.x < 800 * MM / 100);
}

#[test]
fn they_are_left_out_without_room() {
    let beside = |x: i64, y: i64| {
        let other = track("X", at(x, y), at(x, 1500));
        dropped(vec![down("A"), other])
    };
    assert_eq!(drops(&beside(950, 1070)).len(), 1);
    let small = beside(852, 1083);
    let wide = drops(&small)[0].blob.area();
    assert!(wide.to.x - wide.from.x < MM * 9 / 10, "{wide:?}");
    small.check();
    assert_eq!(drops(&beside(846, 1070)), []);
    // Neither where no tracks may be.
    let keepout = Object::Keepout(Keepout {
        name: String::new(),
        contour: Contour::rectangle(at(818, 1055), at(1000, 1200)),
        layers: [Layer::Top].into(),
        barred: [Barred::Tracks].into(),
    });
    assert_eq!(drops(&dropped(vec![down("A"), keepout])), []);
}

fn zone(net: &str, joint: Joint) -> Object {
    Object::Zone(Zone {
        net: Some(net.into()),
        layers: [Layer::Top].into(),
        contour: Contour::rectangle(mm(2, 2), mm(40, 38)),
        clearance: MM / 5,
        width: MM / 5,
        joint,
        rank: 0,
        hatch: None,
    })
}

#[test]
fn zones_stay_away_from_them() {
    let near = at(825, 1080);
    let gap = |bench: &Bench| {
        let fills = &bench.editor.scene().fills;
        let fill = &fills[0];
        // How far to the right there is copper of the zone.
        let mut steps = 0..200;
        let is_there = |step: &i64| {
            fill.has(Point {
                x: near.x + step * 10_000,
                y: near.y,
            })
        };
        steps.find(is_there).expect("the zone is there") * 10_000
    };
    let mut bench = Bench::around(vec![down("A"), zone("B", Joint::Solid)]);
    let before = gap(&bench);
    bench.rule(everywhere);
    assert!(gap(&bench) > before + MM / 20);
    let drop = &drops(&bench)[0];
    let fill = &bench.editor.scene().fills[0];
    for island in &*fill.islands {
        for point in island.outline.iter().chain(island.holes.iter().flatten()) {
            assert!(drop.blob.distance(*point) > (MM / 5) as f64 - 10_000.0);
        }
    }
}

#[test]
fn they_are_shown_and_made() {
    let bench = dropped(vec![down("A")]);
    let scene = bench.editor.scene();
    let marks: Vec<_> = scene.marks_of(BoardItem::Object(id(100))).collect();
    assert_eq!(marks.len(), 2);
    assert!(
        marks
            .iter()
            .all(|mark| mark.mark.film == Film::Copper(Layer::Top))
    );
    let made = Fabrication::new(&bench.project);
    let mut pictures = made.pictures.iter();
    let top = pictures.find(|picture| picture.sheet == Sheet::Copper(Layer::Top));
    let pieces = &top.unwrap().pieces;
    let is_drop = |form: &Form| matches!(form, Form::Area(island) if island.outline.len() == 4);
    let drop = pieces.iter().find(|piece| is_drop(&piece.form)).unwrap();
    assert_eq!(drop.role, Role::Track);
    assert_eq!(drop.owner, Some(Owner::Track(id(100))));
    assert!(drop.net.is_some());
}

#[test]
fn whatever_there_is_they_are_never_too_near() {
    let mut seed = 5;
    let mut made = 0;
    for _ in 0..20 {
        let mut objects = Vec::new();
        for number in 0..40 {
            let net = ["A", "B", "C", "X"][number % 4];
            let mut point = || {
                let x = 100 + random(&mut seed, 5800);
                at(x, 100 + random(&mut seed, 3800))
            };
            let (from, to) = (point(), point());
            // Some begin at pads.
            let from = match number % 8 {
                0 => mm(8, 10),
                1 => mm(12, 10),
                2 => mm(10, 14),
                4 => mm(28, 20),
                5 => mm(32, 20),
                _ => from,
            };
            objects.push(via(net, to));
            objects.push(track(net, from, to));
        }
        let bench = dropped(objects);
        let metal = &bench.editor.scene().metal;
        let drops = &metal.drops;
        made += drops.len();
        let is_near = |one: &Copper, two: &Copper| {
            let is_apart = one.net == two.net || one.layers.common(two.layers).is_empty();
            !is_apart && one.blob.gap(&two.blob).width < (MM / 5) as f64 - 500.0
        };
        for (number, drop) in drops.iter().enumerate() {
            let others = metal.copper.iter().chain(&drops[number + 1..]);
            for other in others {
                assert!(!is_near(drop, other), "{drop:?} and {other:?}");
            }
        }
    }
    assert!(made > 20, "{made}");
}

#[test]
fn a_check_finds_nothing_wrong_with_them() {
    let objects = || {
        vec![
            down("A"),
            via("A", mm(8, 20)),
            track("B", mm(12, 10), mm(28, 10)),
            track("C", mm(10, 14), mm(30, 24)),
            zone("B", Joint::Solid),
        ]
    };
    let faults = |bench: &Bench| -> Vec<String> {
        let faults = drc(&bench.project).into_iter();
        faults.map(|fault| fault.message).collect()
    };
    assert_eq!(
        faults(&dropped(objects())),
        faults(&Bench::around(objects()))
    );
}

#[test]
fn rules_for_some_copper_count_for_them() {
    let mut bench = dropped(vec![down("A"), track("X", at(950, 1070), at(950, 1500))]);
    assert_eq!(drops(&bench).len(), 1);
    bench.rule(|rules| {
        let mut rule = nova_core::CustomRule {
            name: "far".into(),
            one: nova_core::Which {
                nets: vec!["X".into()],
                ..nova_core::Which::default()
            },
            ..nova_core::CustomRule::default()
        };
        let far = nova_core::Span {
            least: Some(MM * 12 / 10),
            ..nova_core::Span::default()
        };
        rule.set(Quantity::Clearance, far);
        rules.custom.push(rule);
    });
    assert_eq!(drops(&bench), []);
}

#[test]
fn pads_with_a_long_side_have_narrow_ones() {
    let mut bench = Bench::new();
    let mut project = bench.project.clone();
    project.libraries.footprints[0].lands[0].size = Size {
        width: MM,
        height: 3 * MM,
    };
    bench.project = project;
    let mut bench = Bench::of_project(bench.project);
    bench.take(nova_layout::Step {
        name: String::new(),
        commands: vec![nova_core::Command::Add(
            id(100),
            track("A", mm(8, 10), mm(2, 10)),
        )],
    });
    bench.rule(everywhere);
    // It comes out of the long side, and is as wide as the short one.
    let area = drops(&bench)[0].blob.area();
    assert_eq!((area.from, area.to), (at(700, 950), at(800, 1050)));
}
