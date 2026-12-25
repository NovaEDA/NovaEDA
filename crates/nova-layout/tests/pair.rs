//! Leading two nets side by side.

mod common;

use common::{Bench, MM, id, is_led, is_neat, length, mm, random, track, wall};
use nova_core::{
    CustomRule, Footprint, Land, LandKind, Layer, Object, Part, Point, Quantity, Size, Span, Which,
};
use nova_layout::{BoardTool, RouteMode, Rule, drc};

/// A point in tenths of a millimeter.
fn at(x: i64, y: i64) -> Point {
    Point {
        x: x * MM / 10,
        y: y * MM / 10,
    }
}

/// A board with the plugs `J1` at 10, 20 and `J2` at 50, 20 besides what else
/// is there. Their pads are 1 mm apart: `D+` above `D-`, or below it at `J2`
/// if that is turned.
fn plugs(is_turned: bool, others: Vec<Object>) -> Bench {
    let mut bench = Bench::around(others);
    let mut project = bench.project.clone();
    let land = |number: &str, at| Land {
        number: number.into(),
        kind: LandKind::Smd,
        at,
        size: Size {
            width: MM,
            height: MM / 2,
        },
        ..Land::default()
    };
    project.libraries.footprints.push(Footprint {
        name: "PLUG".into(),
        lands: vec![land("1", at(0, -5)), land("2", at(0, 5))],
        ..Footprint::default()
    });
    project.board.parts.clear();
    for (number, place, turn) in [(1, mm(10, 20), 0), (2, mm(50, 20), 180_000)] {
        let turn = if is_turned { turn } else { 0 };
        let nets = [("1", "D+"), ("2", "D-")];
        let part = Part {
            footprint: Some("PLUG".into()),
            reference: format!("J{number}"),
            at: place,
            turn,
            nets: (nets.map(|(land, net)| (land.to_string(), net.to_string()))).into(),
            ..Part::default()
        };
        project.board.parts.insert(id(number), part);
    }
    let sizes = &mut project.board.rules.defaults;
    (sizes.pair_width, sizes.pair_gap) = (Some(MM / 5), Some(MM / 5));
    bench = Bench::of_project(project);
    bench.editor.set_mode(RouteMode::Around);
    bench.editor.set_tool(BoardTool::Pair(None));
    bench
}

/// The rules that a pair has to keep to, with how long it may be apart.
fn strict(bench: &mut Bench, uncoupled: i64) {
    let mut rule = CustomRule {
        name: "pair".into(),
        one: Which {
            pairs: vec!["D".into()],
            ..Which::default()
        },
        ..CustomRule::default()
    };
    let most = |length| Span {
        most: Some(length),
        ..Span::default()
    };
    rule.set(Quantity::PairGap, most(MM / 5 + 1_000));
    rule.set(Quantity::Uncoupled, most(uncoupled));
    bench.rule(|rules| rules.custom.push(rule));
}

/// What of the pair is against a rule, but for loose ends.
fn faults(bench: &Bench) -> Vec<String> {
    let faults = drc(&bench.project).into_iter();
    let faults = faults.filter(|fault| {
        matches!(
            fault.rule,
            Rule::Clearance | Rule::Short | Rule::PairGap | Rule::Uncoupled | Rule::HoleGap
        )
    });
    faults.map(|fault| fault.message).collect()
}

/// Fails unless the pads of both plugs are connected as they should be.
fn is_done(bench: &Bench, is_turned: bool) {
    let [above, below] = [195, 205];
    let end = if is_turned {
        [below, above]
    } else {
        [above, below]
    };
    for (net, from, to) in [("D+", above, end[0]), ("D-", below, end[1])] {
        assert_eq!(bench.open(net), 0, "{net}");
        assert!(is_led(bench, net, at(100, from), at(500, to)), "{net}");
        assert!(bench.of(net).into_iter().all(is_neat), "{net}");
    }
    bench.check();
    assert_eq!(faults(bench), [""; 0]);
}

#[test]
fn a_pair_is_led_from_plug_to_plug() {
    let mut bench = plugs(false, Vec::new());
    strict(&mut bench, 2 * MM);
    assert_eq!(bench.click(at(100, 195)), Ok(None));
    assert!(bench.editor.is_routing());
    let step = bench.click(at(500, 205)).unwrap();
    assert_eq!(step.as_deref(), Some("Route pair D"));
    assert!(!bench.editor.is_routing());
    is_done(&bench, false);
    let [one, two] = ["D+", "D-"].map(|net| length(&bench.of(net)));
    assert!((one - two).abs() < 0.01, "{one} and {two}");
    assert!(one < 41.0, "{one}");
    let widths = bench.tracks().iter().map(|track| track.width).max();
    assert_eq!(widths, Some(MM / 5));
}

#[test]
fn a_pair_goes_through_the_places_that_are_clicked() {
    let mut bench = plugs(false, Vec::new());
    strict(&mut bench, 3 * MM);
    for (x, y) in [(100, 205), (200, 100), (350, 100), (350, 250)] {
        assert_eq!(bench.click(at(x, y)), Ok(None));
    }
    assert!(bench.click(at(500, 195)).unwrap().is_some());
    is_done(&bench, false);
    // The middle between them is where it was clicked.
    let on = |net: &str| {
        let tracks = bench.of(net).into_iter();
        let mut across = tracks.filter(|track| track.from.x < 27 * MM && track.to.x > 27 * MM);
        across.next().map(|track| track.from.y)
    };
    assert_eq!(
        on("D+").zip(on("D-")).map(|(one, two)| one + two),
        Some(20 * MM)
    );
}

#[test]
fn a_pair_ends_where_it_is_clicked_twice() {
    let mut bench = plugs(false, Vec::new());
    bench.click(at(100, 195)).unwrap();
    bench.click(at(200, 200)).unwrap();
    let step = bench.click(at(200, 200)).unwrap();
    assert_eq!(step.as_deref(), Some("Route pair D"));
    assert!(bench.tracks().iter().any(|track| track.to.x == 20 * MM));
    // It can go on from there.
    assert_eq!(bench.click(at(200, 198)), Ok(None));
    assert!(bench.click(at(500, 205)).unwrap().is_some());
    is_done(&bench, false);
}

#[test]
fn pads_that_are_the_other_way_around_are_reached() {
    let mut bench = plugs(true, Vec::new());
    bench.click(at(100, 195)).unwrap();
    assert!(bench.click(at(500, 205)).unwrap().is_some());
    is_done(&bench, true);
}

#[test]
fn only_nets_of_a_pair_are_led_so() {
    let mut bench = plugs(false, vec![track("GND", mm(20, 5), mm(30, 5))]);
    let message = "There is no pair of nets here, such as D+ and D-";
    assert_eq!(bench.click(mm(20, 5)), Err(message.to_string()));
    assert_eq!(bench.click(mm(40, 30)), Err(message.to_string()));
    assert!(!bench.editor.is_routing());
}

#[test]
fn a_pair_goes_around_what_is_in_its_way() {
    let mut bench = plugs(false, vec![wall(mm(30, 12), mm(30, 25))]);
    strict(&mut bench, 3 * MM);
    bench.click(at(100, 195)).unwrap();
    bench.editor.set_mode(RouteMode::Stop);
    assert!(bench.click(at(500, 205)).is_err());
    bench.editor.set_mode(RouteMode::Around);
    assert!(bench.click(at(500, 205)).unwrap().is_some());
    is_done(&bench, false);
    let long = length(&bench.of("D+"));
    assert!(long < 47.0, "{long}");
}

#[test]
fn a_pair_pushes_others_aside() {
    let mut bench = plugs(false, vec![track("E", mm(20, 1), mm(20, 39))]);
    bench.editor.set_mode(RouteMode::Push);
    bench.click(at(100, 195)).unwrap();
    bench.click(at(200, 200)).unwrap();
    bench.click(at(200, 200)).unwrap();
    bench.check();
    assert!(bench.of("E").len() > 1);
    assert_eq!(bench.of("D+").len(), bench.of("D-").len());
}

#[test]
fn a_pair_goes_to_another_layer_with_two_vias() {
    let fence = wall(mm(30, 1), mm(30, 39));
    let mut bench = plugs(false, vec![fence]);
    bench.click(at(100, 195)).unwrap();
    assert!(bench.click(at(500, 205)).is_err());
    let editor = &mut bench.editor;
    let project = &bench.project;
    editor
        .go_to_layer(project, at(250, 200), 0, Layer::Bottom)
        .unwrap();
    assert_eq!(editor.layer(), Layer::Bottom);
    editor
        .go_to_layer(project, at(350, 200), 0, Layer::Top)
        .unwrap();
    assert!(editor.preview(project, at(500, 195), 0).clash.is_none());
    assert!(bench.click(at(500, 195)).unwrap().is_some());
    is_done(&bench, false);
    let vias: Vec<_> = bench.project.board.vias.values().collect();
    assert_eq!(vias.len(), 4);
    let on = |layer| bench.of("D-").iter().any(|track| track.layer == layer);
    assert!(on(Layer::Top) && on(Layer::Bottom));
}

#[test]
fn a_step_back_takes_back_one_place() {
    let mut bench = plugs(false, Vec::new());
    bench.click(at(100, 195)).unwrap();
    bench.click(at(200, 100)).unwrap();
    let editor = &mut bench.editor;
    let project = &bench.project;
    let before = editor.preview(project, at(300, 100), 0);
    editor
        .go_to_layer(project, at(300, 100), 0, Layer::Bottom)
        .unwrap();
    assert!(editor.step_back());
    assert_eq!(editor.layer(), Layer::Top);
    assert_eq!(editor.preview(project, at(300, 100), 0), before);
    assert!(editor.step_back());
    assert!(editor.step_back());
    assert!(!editor.is_routing());
    // The tool stays in hand until it is put away.
    assert_eq!(*editor.tool(), BoardTool::Pair(None));
}

#[test]
fn pairs_keep_to_the_rules_wherever_they_go() {
    let mut seed = 7;
    let mut led = 0;
    for _ in 0..60 {
        let mut others = Vec::new();
        for _ in 0..14 {
            let from = mm(15 + random(&mut seed, 30), 3 + random(&mut seed, 34));
            let way = [mm(0, 4), mm(4, 0), mm(3, 3), mm(3, -3)][random(&mut seed, 4) as usize];
            let to = Point {
                x: from.x + way.x,
                y: (from.y + way.y).clamp(2 * MM, 38 * MM),
            };
            if (from.y - 20 * MM).abs() > MM || (16 * MM..44 * MM).contains(&from.x) {
                others.push(track("E", from, to));
            }
        }
        let mut bench = plugs(random(&mut seed, 2) == 0, others);
        let is_turned = bench.project.board.parts[&id(2)].turn != 0;
        bench.click(at(100, 195)).unwrap();
        if bench
            .click(at(500, 200 + if is_turned { 5 } else { -5 }))
            .is_ok()
        {
            is_done(&bench, is_turned);
            led += 1;
        }
    }
    // Most of the boards have room somewhere.
    assert!(led >= 54, "{led} of 60");
}
