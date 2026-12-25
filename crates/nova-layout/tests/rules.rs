//! Rules that are only for some of the copper: what the check finds with
//! them, and how zones keep to them.

use std::collections::BTreeSet;

use nova_core::{
    Contour, CustomRule, Footprint, Hole, Id, Keepout, Kind, Land, Layer, NetClass, Part, Point,
    Project, Quantity, Size, Sizes, Span, Track, Via, Which, Zone,
};
use nova_layout::{Fault, Rule, drc};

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

fn via(at: Point, net: &str) -> Via {
    Via {
        at,
        size: 3 * MM / 5,
        drill: 3 * MM / 10,
        net: Some(net.into()),
        ..Via::default()
    }
}

/// A board of 60 by 40 millimeters. `A` and `B` are tracks from left to right
/// at 10 and 10.6, which leaves 0.4 mm between them. `U1` is at 40, 20 with a
/// pad of 1 mm on `A`.
fn design() -> Project {
    let mut project = Project::default();
    let land = Land {
        number: "1".into(),
        ..Land::default()
    };
    project.libraries.footprints.push(Footprint {
        name: "PAD".into(),
        lands: vec![land],
        ..Footprint::default()
    });
    let board = &mut project.board;
    board.outline = Some(Contour::rectangle(at(0, 0), at(6000, 4000)));
    let (a, b) = (
        track(at(1000, 1000), at(3000, 1000), "A"),
        track(at(1000, 1060), at(3000, 1060), "B"),
    );
    board.tracks.extend([(id(1), a), (id(2), b)]);
    let part = Part {
        footprint: Some("PAD".into()),
        reference: "U1".into(),
        at: at(4000, 2000),
        nets: [("1".to_string(), "A".to_string())].into(),
        ..Part::default()
    };
    board.parts.insert(id(3), part);
    project
}

fn nets(names: &[&str]) -> Which {
    Which {
        nets: names.iter().map(|name| name.to_string()).collect(),
        ..Which::default()
    }
}

fn areas(name: &str) -> Which {
    Which {
        areas: vec![name.into()],
        ..Which::default()
    }
}

fn kinds(kind: Kind) -> Which {
    Which {
        kinds: [kind].into(),
        ..Which::default()
    }
}

fn rule(name: &str, one: Which, quantity: Quantity, span: Span) -> CustomRule {
    let mut rule = CustomRule {
        name: name.into(),
        one,
        ..CustomRule::default()
    };
    rule.set(quantity, span);
    rule
}

/// In hundredths of a millimeter.
fn least(length: i64) -> Span {
    Span::from(length * MM / 100)
}

fn area(name: &str, from: Point, to: Point) -> Keepout {
    Keepout {
        name: name.into(),
        contour: Contour::rectangle(from, to),
        layers: BTreeSet::from([Layer::Top]),
        ..Keepout::default()
    }
}

fn found(project: &Project, rule: Rule) -> Vec<Fault> {
    let faults = drc(project).into_iter();
    faults.filter(|fault| fault.rule == rule).collect()
}

fn told(project: &Project, rule: Rule) -> Vec<String> {
    let faults = found(project, rule).into_iter();
    faults.map(|fault| fault.message).collect()
}

const NOTHING: [&str; 0] = [];

#[test]
fn a_rule_is_for_the_nets_it_names() {
    let mut project = design();
    assert_eq!(told(&project, Rule::Clearance), NOTHING);
    let mut wide = rule("mains", nets(&["B"]), Quantity::Clearance, least(100));
    project.board.rules.custom = vec![wide.clone()];
    let expected = ["Too near: track (A) and track (B), 0.4mm of 1mm (rule mains)"];
    assert_eq!(told(&project, Rule::Clearance), expected);

    // Only what it measures to counts, whichever of the two comes first.
    wide.other = nets(&["GND"]);
    project.board.rules.custom = vec![wide.clone()];
    assert_eq!(told(&project, Rule::Clearance), NOTHING);
    wide.other = nets(&["!GND"]);
    project.board.rules.custom = vec![wide.clone()];
    assert_eq!(told(&project, Rule::Clearance), expected);

    // It says nothing about another layer.
    wide.layers = [Layer::Bottom].into();
    project.board.rules.custom = vec![wide];
    assert_eq!(told(&project, Rule::Clearance), NOTHING);
}

#[test]
fn a_rule_counts_instead_of_a_class_and_the_limits() {
    let mut project = design();
    let rules = &mut project.board.rules;
    rules.limits.clearance = MM / 2;
    rules.classes.push(NetClass {
        name: "power".into(),
        nets: vec!["B".into()],
        sizes: Sizes {
            clearance: 2 * MM,
            ..Sizes::default()
        },
    });
    let expected = ["Too near: track (A) and track (B), 0.4mm of 2mm"];
    assert_eq!(told(&project, Rule::Clearance), expected);
    let power = Which {
        classes: vec!["power".into()],
        ..Which::default()
    };
    let near = rule("near", power, Quantity::Clearance, least(40));
    let far = rule("far", nets(&["B"]), Quantity::Clearance, least(300));
    project.board.rules.custom = vec![near.clone(), far.clone()];
    assert_eq!(told(&project, Rule::Clearance), NOTHING);
    // The first one that says something counts.
    project.board.rules.custom = vec![far, near];
    let expected = ["Too near: track (A) and track (B), 0.4mm of 3mm (rule far)"];
    assert_eq!(told(&project, Rule::Clearance), expected);
}

#[test]
fn a_rule_is_for_what_is_in_an_area() {
    let mut project = design();
    project.board.rules.defaults.clearance = MM;
    let other = [
        (id(4), track(at(1000, 3000), at(3000, 3000), "A")),
        (id(5), track(at(1000, 3060), at(3000, 3060), "B")),
    ];
    project.board.tracks.extend(other);
    assert_eq!(found(&project, Rule::Clearance).len(), 2);
    let near = rule("fine", areas("BGA"), Quantity::Clearance, least(30));
    project.board.rules.custom = vec![near];
    let place = area("BGA", at(2900, 500), at(3500, 1500));
    project.board.keepouts.insert(id(6), place);
    let faults = found(&project, Rule::Clearance);
    assert_eq!(faults.len(), 1);
    assert_eq!(faults[0].at.unwrap().y, 3030 * MM / 100);
    // The area is only on its layers.
    let place = project.board.keepouts.get_mut(&id(6)).unwrap();
    place.layers = [Layer::Bottom].into();
    assert_eq!(found(&project, Rule::Clearance).len(), 2);
}

#[test]
fn a_rule_is_for_the_pads_of_a_part() {
    let mut project = design();
    let beside = track(at(4090, 1500), at(4090, 2500), "B");
    project.board.tracks.insert(id(4), beside);
    let parts = Which {
        parts: vec!["U?".into()],
        ..Which::default()
    };
    assert_eq!(told(&project, Rule::Clearance), NOTHING);
    let mut wide = rule("chip", parts, Quantity::Clearance, least(50));
    wide.other = kinds(Kind::Track);
    project.board.rules.custom = vec![wide.clone()];
    let expected = ["Too near: track (B) and U1.1 (A), 0.3mm of 0.5mm (rule chip)"];
    let turned = ["Too near: U1.1 (A) and track (B), 0.3mm of 0.5mm (rule chip)"];
    let told_now = told(&project, Rule::Clearance);
    assert!(told_now == expected || told_now == turned, "{told_now:?}");
    wide.other = kinds(Kind::Via);
    project.board.rules.custom = vec![wide];
    assert_eq!(told(&project, Rule::Clearance), NOTHING);
}

#[test]
fn a_rule_is_for_one_pad_of_a_part() {
    let mut project = design();
    let footprint = &mut project.libraries.footprints[0];
    let mut second = footprint.lands[0].clone();
    (second.number, second.at) = ("2".into(), at(0, 150));
    footprint.lands.push(second);
    let ring = |parts: &str| {
        let which = Which {
            parts: vec![parts.into()],
            ..Which::default()
        };
        rule("near", which, Quantity::Clearance, least(100))
    };
    let near = |project: &Project| told(project, Rule::Clearance);
    project.board.rules.custom = vec![ring("U1.2")];
    let of_two = "Too near: U1.1 (A) and U1.2, 0.5mm of 1mm (rule near)";
    assert_eq!(near(&project), [of_two]);
    assert_eq!(told(&project, Rule::UnknownName), [""; 0]);
    // The other pad has to stay away from no more than before.
    project.board.rules.custom = vec![ring("U1.3")];
    assert_eq!(near(&project), [""; 0]);
    let message = "The rule near is about the part U1.3, which is not there";
    assert_eq!(told(&project, Rule::UnknownName), [message]);
}

#[test]
fn a_rule_says_how_wide_tracks_are() {
    let mut project = design();
    let span = |least, most| Span {
        least: Some(least * MM / 100),
        usual: None,
        most: Some(most * MM / 100),
    };
    let width = |span| rule("", nets(&["A"]), Quantity::Width, span);
    project.board.rules.custom = vec![width(span(30, 40))];
    assert_eq!(
        told(&project, Rule::Width),
        ["Too narrow: track (A), 0.2mm of 0.3mm (rule 1)"]
    );
    project.board.rules.custom = vec![width(span(5, 10))];
    assert_eq!(
        told(&project, Rule::Width),
        ["Too wide: track (A), 0.2mm where 0.1mm is the most (rule 1)"]
    );
    // A rule can go below the limits.
    project.board.tracks.get_mut(&id(1)).unwrap().width = 7 * MM / 100;
    assert_eq!(told(&project, Rule::Width), NOTHING);
}

#[test]
fn a_rule_says_how_large_vias_and_holes_are() {
    let mut project = design();
    let board = &mut project.board;
    board.vias.insert(id(4), via(at(2000, 3000), "A"));
    let hole = Hole {
        at: at(3000, 3000),
        turn: 0,
        drill: Size {
            width: 4 * MM,
            height: 4 * MM,
        },
    };
    board.holes.insert(id(5), hole);
    let most = |length| Span {
        most: Some(length * MM / 100),
        ..Span::default()
    };
    board.rules.custom = vec![
        rule("small", nets(&["A"]), Quantity::Via, most(50)),
        rule("deep", kinds(Kind::Via), Quantity::Drill, least(35)),
        rule("tool", kinds(Kind::Hole), Quantity::Drill, most(300)),
        rule("ring", Which::default(), Quantity::Ring, least(20)),
    ];
    assert_eq!(
        told(&project, Rule::ViaSize),
        ["Too large: via (A), 0.6mm where 0.5mm is the most (rule small)"]
    );
    assert_eq!(
        told(&project, Rule::Drill),
        [
            "Too small: the hole of via (A), 0.3mm of 0.35mm (rule deep)",
            "Too large: hole, 4mm where 3mm is the most (rule tool)",
        ]
    );
    assert_eq!(
        told(&project, Rule::Ring),
        ["Too narrow: the copper around the hole of via (A), 0.15mm of 0.2mm (rule ring)"]
    );
}

#[test]
fn a_rule_says_how_far_holes_and_the_edge_are() {
    let mut project = design();
    let board = &mut project.board;
    board.vias.insert(id(4), via(at(2000, 3000), "A"));
    board.vias.insert(id(5), via(at(2100, 3000), "A"));
    board
        .tracks
        .insert(id(6), track(at(1950, 2930), at(2050, 2930), "B"));
    board
        .tracks
        .insert(id(7), track(at(1000, 100), at(2000, 100), "C"));
    assert_eq!(
        drc(&project)
            .iter()
            .filter(|fault| {
                matches!(
                    fault.rule,
                    Rule::HoleGap | Rule::HoleClearance | Rule::EdgeClearance
                )
            })
            .count(),
        0
    );
    let vias = kinds(Kind::Via);
    project.board.rules.custom = vec![
        rule("apart", vias.clone(), Quantity::HoleGap, least(80)),
        rule("drill", vias, Quantity::HoleClearance, least(60)),
        rule("rim", nets(&["C"]), Quantity::EdgeClearance, least(200)),
    ];
    assert_eq!(
        told(&project, Rule::HoleGap),
        ["Too near: the hole of via (A) and the hole of via (A), 0.7mm of 0.8mm (rule apart)"]
    );
    assert_eq!(
        told(&project, Rule::HoleClearance),
        ["Too near: track (B) and the hole of via (A), 0.45mm of 0.6mm (rule drill)"]
    );
    assert_eq!(
        told(&project, Rule::EdgeClearance),
        ["Too near: track (C) and the edge, 0.9mm of 2mm (rule rim)"]
    );
}

#[test]
fn zones_keep_to_the_rules() {
    let mut project = design();
    let zone = Zone {
        net: Some("GND".into()),
        layers: [Layer::Top].into(),
        contour: Contour::rectangle(at(200, 200), at(5800, 3800)),
        clearance: MM / 5,
        width: MM / 4,
        ..Zone::default()
    };
    // Something of its net, so that there is copper.
    project.board.vias.insert(id(5), via(at(5000, 3000), "GND"));
    project.board.zones.insert(id(4), zone);
    let gap = |project: &Project| {
        let metal = nova_layout::Metal::new(project);
        let fills = nova_layout::fill(project, &metal);
        // Above the track of `A`, away from its ends.
        let above = (1..300).find(|away| fills[0].has(at(2000, 990 - away)));
        above.unwrap()
    };
    assert!((20..=21).contains(&gap(&project)), "{}", gap(&project));
    let wide = rule("far", nets(&["A"]), Quantity::Clearance, least(100));
    project.board.rules.custom = vec![wide.clone()];
    assert!((100..=101).contains(&gap(&project)), "{}", gap(&project));
    assert_eq!(told(&project, Rule::Clearance).len(), 1);

    // An area counts for a zone only if all of it is in there.
    let mut rim = rule("rim", areas("left"), Quantity::EdgeClearance, least(500));
    rim.one.kinds = [Kind::Zone].into();
    project.board.rules.custom = vec![rim];
    let left = area("left", at(0, 0), at(3000, 4000));
    project.board.keepouts.insert(id(6), left);
    let has_rim = |project: &Project| {
        let metal = nova_layout::Metal::new(project);
        nova_layout::fill(project, &metal)[0].has(at(400, 2000))
    };
    assert!(has_rim(&project));
    let all = area("left", at(0, 0), at(6000, 4000));
    project.board.keepouts.insert(id(6), all);
    assert!(!has_rim(&project));
    assert_eq!(told(&project, Rule::EdgeClearance), NOTHING);
}

#[test]
fn a_rule_about_nothing_is_told() {
    let mut project = design();
    let mut strange = rule("strange", Which::default(), Quantity::Width, least(1));
    strange.one = Which {
        nets: vec!["A".into(), "USB*".into()],
        classes: vec!["!*".into(), "!power".into()],
        parts: vec!["U1".into(), "U2".into()],
        ..Which::default()
    };
    strange.other = areas("BGA");
    project.board.rules.custom = vec![strange];
    assert_eq!(
        told(&project, Rule::UnknownName),
        [
            "The rule strange is about the net USB*, which is not there",
            "The rule strange is about the class power, which is not there",
            "The rule strange is about the part U2, which is not there",
            "The rule strange is about the area BGA, which is not there",
        ]
    );
}
