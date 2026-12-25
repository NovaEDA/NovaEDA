//! What the rules say about what is selected.

use nova_core::{
    Contour, CustomRule, Id, Layer, NetClass, Point, Project, Quantity, Sizes, Span, Track, Via,
};
use nova_layout::{BoardItem, By, Explained, Filler, Scene};

const MM: i64 = 1_000_000;

fn at(x: i64, y: i64) -> Point {
    Point {
        x: x * MM / 10,
        y: y * MM / 10,
    }
}

fn id(number: u128) -> Id {
    Id::from_u128(number)
}

fn item(number: u128) -> BoardItem {
    BoardItem::Object(id(number))
}

/// A track on `A`, a via on `B` that is 2 mm away from it, measured from
/// copper to copper, and a rule for the clearance and the width of `A`.
fn design() -> Project {
    let mut project = Project::default();
    let board = &mut project.board;
    board.outline = Some(Contour::rectangle(at(0, 0), at(600, 400)));
    let track = Track {
        from: at(100, 100),
        to: at(300, 100),
        width: MM / 5,
        layer: Layer::Top,
        net: Some("A".into()),
    };
    board.tracks.insert(id(1), track);
    let via = Via {
        at: at(200, 124),
        size: 3 * MM / 5,
        drill: 3 * MM / 10,
        net: Some("B".into()),
        ..Via::default()
    };
    board.vias.insert(id(2), via);
    board.rules.classes.push(NetClass {
        name: "slow".into(),
        nets: vec!["B".into()],
        sizes: Sizes {
            clearance: MM,
            ..Sizes::default()
        },
    });
    let mut rule = CustomRule {
        name: "mains".into(),
        ..CustomRule::default()
    };
    rule.one.nets.push("A".into());
    rule.set(Quantity::Clearance, Span::from(3 * MM));
    let width = Span {
        least: Some(MM / 10),
        usual: None,
        most: Some(MM / 2),
    };
    rule.set(Quantity::Width, width);
    board.rules.custom.push(rule);
    project
}

fn explained(project: &Project, one: u128, other: Option<u128>) -> Vec<Explained> {
    let scene = Scene::new(project, &mut Filler::default());
    scene.explain(project, item(one), other.map(item))
}

fn of(all: &[Explained], quantity: Quantity) -> &Explained {
    let mut all = all.iter();
    all.find(|one| one.quantity == quantity).unwrap()
}

#[test]
fn it_is_said_which_rule_counts_for_something() {
    let project = design();
    let track = explained(&project, 1, None);
    let quantities: Vec<_> = track.iter().map(|one| one.quantity).collect();
    let expected = [
        Quantity::Clearance,
        Quantity::Width,
        Quantity::EdgeClearance,
    ];
    assert_eq!(quantities, expected);
    let width = of(&track, Quantity::Width);
    assert_eq!(
        (width.demand.least, width.demand.most),
        (MM / 10, Some(MM / 2))
    );
    assert_eq!(
        (width.is, &width.by),
        (Some(MM / 5), &By::Rule("mains".into()))
    );
    let edge = of(&track, Quantity::EdgeClearance);
    assert_eq!((edge.demand.least, &edge.by), (3 * MM / 10, &By::Limits));
    assert_eq!(edge.is, None);

    let via = explained(&project, 2, None);
    let quantities: Vec<_> = via.iter().map(|one| one.quantity).collect();
    let expected = [
        Quantity::Clearance,
        Quantity::Via,
        Quantity::Drill,
        Quantity::Ring,
        Quantity::HoleGap,
        Quantity::HoleClearance,
        Quantity::EdgeClearance,
    ];
    assert_eq!(quantities, expected);
    let clearance = of(&via, Quantity::Clearance);
    assert_eq!(
        (clearance.demand.least, &clearance.by),
        (MM, &By::Class("slow".into()))
    );
    assert_eq!(of(&via, Quantity::Ring).is, Some(3 * MM / 20));
    assert_eq!(of(&via, Quantity::Drill).is, Some(3 * MM / 10));
}

#[test]
fn it_is_said_which_rule_counts_between_two_things() {
    let mut project = design();
    for (one, two) in [(1, 2), (2, 1)] {
        let both = explained(&project, one, Some(two));
        let quantities: Vec<_> = both.iter().map(|one| one.quantity).collect();
        assert_eq!(quantities, [Quantity::Clearance, Quantity::HoleClearance]);
        let clearance = of(&both, Quantity::Clearance);
        assert_eq!(
            (clearance.demand.least, clearance.is),
            (3 * MM, Some(2 * MM))
        );
        assert_eq!(clearance.by, By::Rule("mains".into()));
        let hole = of(&both, Quantity::HoleClearance);
        assert_eq!((hole.is, &hole.by), (Some(43 * MM / 20), &By::Limits));
    }
    // Copper of one net does not stay away from its like.
    project.board.vias.get_mut(&id(2)).unwrap().net = Some("A".into());
    assert_eq!(explained(&project, 1, Some(2)), []);
    // Nor what is on other layers.
    let track = project.board.tracks.get_mut(&id(1)).unwrap();
    track.layer = Layer::Bottom;
    let mut other = track.clone();
    (other.net, other.layer) = (Some("C".into()), Layer::Top);
    project.board.tracks.insert(id(3), other);
    assert_eq!(explained(&project, 1, Some(3)), []);
}

#[test]
fn what_has_no_name_has_a_number() {
    let mut project = design();
    project.board.rules.custom[0].name.clear();
    let track = explained(&project, 1, None);
    assert_eq!(of(&track, Quantity::Width).by, By::Rule("1".into()));
    project.board.rules.custom.clear();
    let track = explained(&project, 1, None);
    assert_eq!(of(&track, Quantity::Clearance).by, By::Defaults);
    assert_eq!(of(&track, Quantity::Width).by, By::Limits);
    let outline = Scene::new(&project, &mut Filler::default());
    assert_eq!(outline.explain(&project, BoardItem::Outline, None), []);
}
