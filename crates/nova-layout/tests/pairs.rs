//! Nets that carry a signal together, and how long nets are.

use nova_core::{
    Contour, CustomRule, Footprint, Id, Land, Layer, Part, Point, Project, Quantity, Sizes, Span,
    Track, Via, Which,
};
use nova_layout::{Rule, drc, net_lengths};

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

fn track(from: Point, to: Point, net: &str) -> Track {
    Track {
        from,
        to,
        width: MM / 5,
        layer: Layer::Top,
        net: Some(net.into()),
    }
}

/// A board of 60 by 40 millimeters with these tracks, numbered from 100 on.
fn board(tracks: impl IntoIterator<Item = Track>) -> Project {
    let mut project = Project::default();
    let board = &mut project.board;
    board.outline = Some(Contour::rectangle(at(0, 0), at(6000, 4000)));
    board.tracks = (100..).map(id).zip(tracks).collect();
    project
}

/// `D+` and `D-` go from left to right, 0.1 mm apart but for a detour of `D-`.
fn pair() -> Project {
    board([
        track(at(1000, 1000), at(3000, 1000), "D+"),
        track(at(1000, 1030), at(2000, 1030), "D-"),
        track(at(2000, 1030), at(2000, 1330), "D-"),
        track(at(2000, 1330), at(3000, 1330), "D-"),
    ])
}

fn rule(which: Which, quantity: Quantity, span: Span) -> CustomRule {
    let mut rule = CustomRule {
        name: "own".into(),
        one: which,
        ..CustomRule::default()
    };
    rule.set(quantity, span);
    rule
}

fn pairs(name: &str) -> Which {
    Which {
        pairs: vec![name.into()],
        ..Which::default()
    }
}

fn nets(name: &str) -> Which {
    Which {
        nets: vec![name.into()],
        ..Which::default()
    }
}

/// In hundredths of a millimeter.
fn most(length: i64) -> Span {
    Span {
        most: Some(length * MM / 100),
        ..Span::default()
    }
}

fn told(project: &Project, rule: Rule) -> Vec<String> {
    let faults = drc(project).into_iter();
    let faults = faults.filter(|fault| fault.rule == rule);
    faults.map(|fault| fault.message).collect()
}

/// What is told with this rule on the board.
fn with(mut project: Project, own: CustomRule, rule: Rule) -> Vec<String> {
    project.board.rules.custom.insert(0, own);
    told(&project, rule)
}

#[test]
fn the_nets_of_a_pair_can_be_nearer_to_each_other() {
    let mut project = pair();
    project.board.rules.limits.clearance = MM / 20;
    assert_eq!(told(&project, Rule::Clearance).len(), 2);
    project.board.rules.defaults = Sizes {
        pair_gap: Some(MM / 10),
        ..Sizes::default()
    };
    assert_eq!(told(&project, Rule::Clearance), [""; 0]);
    // To others it is as before.
    for track in project.board.tracks.values_mut() {
        if track.net.as_deref() == Some("D-") {
            track.net = Some("E-".into());
        }
    }
    assert_eq!(told(&project, Rule::Clearance).len(), 2);

    // The gap that a rule wants counts instead.
    let mut own = rule(pairs("D"), Quantity::PairGap, Span::from(MM / 10));
    assert_eq!(with(pair(), own.clone(), Rule::Clearance), [""; 0]);
    own.one = pairs("E");
    assert_eq!(with(pair(), own, Rule::Clearance).len(), 2);
}

#[test]
fn a_rule_is_only_for_nets_that_are_a_pair() {
    let mut project = pair();
    let width = rule(pairs("*"), Quantity::Width, Span::from(MM / 2));
    assert_eq!(with(project.clone(), width.clone(), Rule::Width).len(), 4);
    // There is no `D+` any more.
    project.board.tracks.remove(&id(100));
    assert_eq!(with(project, width, Rule::Width), [""; 0]);
}

#[test]
fn the_gap_of_a_pair_is_kept_where_it_is_side_by_side() {
    let own = |least: i64, most: i64| {
        let span = Span {
            least: Some(least * MM / 100),
            usual: None,
            most: Some(most * MM / 100),
        };
        rule(pairs("*"), Quantity::PairGap, span)
    };
    let gap = |least, most| with(pair(), own(least, most), Rule::PairGap);
    assert_eq!(gap(5, 15), [""; 0]);
    assert_eq!(
        gap(5, 8),
        ["Too far apart: the pair D, 0.1mm where 0.08mm is the most (rule own)"]
    );
    // All copper has to be farther apart, which is told then.
    assert_eq!(gap(12, 15), [""; 0]);
    assert_eq!(with(pair(), own(12, 15), Rule::Clearance).len(), 2);
    let mut project = pair();
    project.board.rules.limits.clearance = MM / 20;
    project.board.rules.defaults.clearance = MM / 20;
    assert_eq!(with(project.clone(), own(12, 15), Rule::Clearance), [""; 0]);
    assert_eq!(
        with(project, own(12, 15), Rule::PairGap),
        ["Too near: the pair D, 0.1mm of 0.12mm (rule own)"]
    );
    // What may be apart for a while is not too far apart.
    let mut project = pair();
    let uncoupled = rule(pairs("*"), Quantity::Uncoupled, most(10_000));
    project.board.rules.custom.push(uncoupled);
    assert_eq!(with(project, own(5, 8), Rule::PairGap), [""; 0]);
}

#[test]
fn a_pair_is_side_by_side_for_most_of_its_way() {
    let uncoupled = |length| {
        let own = rule(pairs("*"), Quantity::Uncoupled, most(length));
        with(pair(), own, Rule::Uncoupled)
    };
    // `D-` is 13 mm on its own, and `D+` 10 mm.
    assert_eq!(
        uncoupled(1000),
        ["Not side by side: the pair D on 13mm where 10mm is the most (rule own)"]
    );
    assert_eq!(uncoupled(1300), [""; 0]);
}

/// Two pads on each net, at the ends of its tracks, so that all of it is
/// connected.
fn with_pads(mut project: Project, ends: &[(&str, Point, Point)]) -> Project {
    project.libraries.footprints.push(Footprint {
        name: "PAD".into(),
        lands: vec![Land {
            number: "1".into(),
            size: nova_core::Size {
                width: MM / 5,
                height: MM / 5,
            },
            ..Land::default()
        }],
        ..Footprint::default()
    });
    for (net, from, to) in ends {
        for at in [from, to] {
            let number = project.board.parts.len() as u128 + 1;
            let part = Part {
                footprint: Some("PAD".into()),
                reference: format!("U{number}"),
                at: *at,
                nets: [("1".to_string(), net.to_string())].into(),
                ..Part::default()
            };
            project.board.parts.insert(id(number), part);
        }
    }
    project
}

fn connected() -> Project {
    let ends = [
        ("D+", at(1000, 1000), at(3000, 1000)),
        ("D-", at(1000, 1030), at(3000, 1330)),
    ];
    with_pads(pair(), &ends)
}

#[test]
fn nets_are_as_long_as_their_tracks_and_vias() {
    let mut project = connected();
    let lengths = net_lengths(&project);
    assert_eq!(
        (lengths["D+"].total(), lengths["D-"].total()),
        (20 * MM, 23 * MM)
    );
    // From the front to the back it is as far as the board is thick.
    let via = Via {
        at: at(2000, 1000),
        size: MM / 2,
        drill: MM / 4,
        net: Some("D+".into()),
        ..Via::default()
    };
    project.board.vias.insert(id(50), via);
    assert_eq!(net_lengths(&project)["D+"].total(), 20 * MM);
    project.board.tracks.remove(&id(100));
    let mut back = track(at(2000, 1000), at(3000, 1000), "D+");
    back.layer = Layer::Bottom;
    let front = track(at(1000, 1000), at(2000, 1000), "D+");
    project
        .board
        .tracks
        .extend([(id(200), front), (id(201), back.clone())]);
    let length = net_lengths(&project)["D+"];
    assert_eq!((length.tracks, length.vias), (20 * MM, 1_600_000));
    // To the second of four layers it is a third of that.
    project.board.layers = 4;
    back.layer = Layer::Inner(1);
    project.board.tracks.insert(id(201), back);
    assert_eq!(net_lengths(&project)["D+"].vias, 533_333);
}

#[test]
fn a_net_is_as_long_as_a_rule_wants() {
    let length = |net, least: i64, most: i64| {
        let span = Span {
            least: Some(least * MM),
            usual: None,
            most: Some(most * MM),
        };
        with(
            connected(),
            rule(nets(net), Quantity::Length, span),
            Rule::Length,
        )
    };
    assert_eq!(length("D?", 20, 23), [""; 0]);
    assert_eq!(
        length("D+", 21, 23),
        ["Too short: the net D+, 20mm of 21mm (rule own)"]
    );
    assert_eq!(
        length("D?", 20, 22),
        ["Too long: the net D-, 23mm where 22mm is the most (rule own)"]
    );
    // While it is not connected it is only known that it is too long.
    let span = Span::from(30 * MM);
    let own = rule(nets("D+"), Quantity::Length, span);
    let mut open = connected();
    open.board.tracks.remove(&id(100));
    open.board
        .tracks
        .insert(id(100), track(at(1000, 1000), at(2000, 1000), "D+"));
    assert_eq!(with(open, own, Rule::Length), [""; 0]);
}

#[test]
fn the_nets_of_a_pair_are_as_long_as_each_other() {
    let skew = |length| {
        let own = rule(pairs("*"), Quantity::Skew, most(length));
        with(connected(), own, Rule::Skew)
    };
    assert_eq!(skew(300), [""; 0]);
    assert_eq!(
        skew(200),
        ["The net D- is longer than D+: by 3mm where 2mm is the most (rule own)"]
    );
}

#[test]
fn nets_of_one_rule_are_about_as_long() {
    let tracks = [
        track(at(1000, 500), at(3000, 500), "Q0"),
        track(at(1000, 1500), at(2500, 1500), "Q1"),
        track(at(1000, 2500), at(2900, 2500), "Q2"),
        track(at(1000, 3500), at(1500, 3500), "R"),
    ];
    let ends: Vec<(&str, Point, Point)> = tracks
        .iter()
        .map(|track| (track.net.as_deref().unwrap(), track.from, track.to))
        .collect();
    let project = with_pads(board(tracks.clone()), &ends);
    let spread = |length| {
        let own = rule(nets("Q*"), Quantity::Spread, most(length));
        with(project.clone(), own, Rule::Spread)
    };
    assert_eq!(spread(500), [""; 0]);
    assert_eq!(
        spread(200),
        ["The net Q1 is shorter than Q0: by 5mm where 2mm is the most (rule own)"]
    );
}
